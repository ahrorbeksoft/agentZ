//! The agent's pipes under the ACP SDK. Lines pass through unchanged, and what is still
//! unanswered either way is noted, so the connection can be paused between messages and
//! handed to another server in the middle of a turn: the requests the agent waits on are
//! received again by the new connection, and the answer to the prompt in flight is taken out
//! for the thread, since the new SDK connection never sent it. With an agent on ACP v2, the
//! lines are translated to and from the SDK's v1 as they pass ([`Translator`]).

use std::collections::{HashMap, HashSet, VecDeque};
#[cfg(unix)]
use std::os::fd::{AsFd as _, OwnedFd};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

#[cfg(unix)]
use anyhow::Context as _;
use anyhow::Result;
use futures::channel::{mpsc, oneshot};
use futures::future::BoxFuture;
use futures::{FutureExt as _, StreamExt as _};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _, ReadBuf};
#[cfg(unix)]
use tokio::net::unix::pipe;
use tokio::task::JoinHandle;

use crate::acp_v2::{PROMPT_TAKEN_NOTIFICATION, Translator};

/// The session of the message that marks where a pause took effect. No agent sends it; it
/// goes through the SDK after every line the agent sent before the pause.
pub(crate) const PAUSE_MARKER_SESSION: &str = "agentz/paused";
/// Marks where a taken answer arrived, so the thread ends the turn after what came before it.
pub(crate) const ANSWER_MARKER_SESSION: &str = "agentz/answered";

/// A line no agent wrote, which the SDK passes on as a session update for `session`.
pub(crate) fn marker_line(session: &str) -> String {
    serde_json::json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": {
            "sessionId": session,
            "update": {
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": ""},
            },
        },
    })
    .to_string()
}

/// The notification that the agent took in the oldest prompt sent into the turn of `session`
/// ([`PROMPT_TAKEN_NOTIFICATION`]).
fn prompt_taken_line(session: &str) -> String {
    serde_json::json!({
        "jsonrpc": "2.0",
        "method": PROMPT_TAKEN_NOTIFICATION,
        "params": {"sessionId": session},
    })
    .to_string()
}

/// Lines for the SDK to read, from the agent's stdout.
pub(crate) type IncomingLines = mpsc::UnboundedSender<std::io::Result<String>>;
/// Lines the SDK writes, for the agent's stdin.
pub(crate) type OutgoingLines = mpsc::UnboundedReceiver<String>;

/// What's unanswered on the connection, by request id (as JSON text).
#[derive(Default)]
struct WireState {
    /// Requests sent to the agent: their method.
    sent: HashMap<String, String>,
    /// Requests from the agent, oldest first, with their lines.
    received: Vec<(String, String)>,
    /// Requests another connection sent, whose answers are taken out rather than passed to
    /// the SDK.
    taken: HashSet<String>,
    /// Those answers, until the thread asks for them.
    answers: VecDeque<Value>,
    /// Prompts sent to the agent and not yet answered, oldest first: their id and session.
    prompts: Vec<(String, String)>,
    /// The agent carries a running turn on under the next prompt sent into it, on ACP v1
    /// ([`Wire::steer_with_prompts`]).
    steers_with_prompts: bool,
}

/// What a line from the agent was.
#[derive(Default)]
struct Received {
    /// Its answer was taken out, rather than going to the SDK.
    taken: bool,
    /// It answered a prompt the agent left for the next prompt of the session, which it took
    /// in.
    steered_session: Option<String>,
}

impl WireState {
    fn note_sent(&mut self, line: &str) {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let Some(id) = message.get("id").map(Value::to_string) else {
            return;
        };
        match message.get("method").and_then(Value::as_str) {
            Some(method) => {
                if method == "session/prompt"
                    && let Some(session) = message
                        .get("params")
                        .and_then(|params| params.get("sessionId"))
                        .and_then(Value::as_str)
                {
                    self.prompts.push((id.clone(), session.to_string()));
                }
                self.sent.insert(id, method.to_string());
            }
            None => self.received.retain(|(received, _)| *received != id),
        }
    }

    /// Notes a line from the agent.
    fn note_received(&mut self, line: &str) -> Received {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return Received::default();
        };
        let Some(id) = message.get("id").map(Value::to_string) else {
            return Received::default();
        };
        if message.get("method").is_some() {
            self.received.push((id, line.to_string()));
            return Received::default();
        }
        self.sent.remove(&id);
        let steered_session = self.prompt_answered(&id, &message);
        if !self.taken.remove(&id) {
            return Received {
                taken: false,
                steered_session,
            };
        }
        self.answers.push_back(message);
        Received {
            taken: true,
            steered_session,
        }
    }

    /// The session whose next prompt the agent took in by answering the prompt `id`: one that
    /// steers with prompts answers a running prompt when the next one comes, and carries the
    /// turn on under it. A prompt it stopped carries nothing on.
    fn prompt_answered(&mut self, id: &str, answer: &Value) -> Option<String> {
        let index = self.prompts.iter().position(|(prompt, _)| prompt == id)?;
        let (_, session) = self.prompts.remove(index);
        let carried_on = answer
            .get("result")
            .and_then(|result| result.get("stopReason"))
            .and_then(Value::as_str)
            .is_some_and(|reason| reason != "cancelled");
        let next_waits = self.prompts[index..]
            .iter()
            .any(|(_, waiting)| *waiting == session);
        (self.steers_with_prompts && carried_on && next_waits).then_some(session)
    }
}

/// A pipe the agent writes to. Unix's is a file descriptor so a handoff can pass it on;
/// Windows has no fd handoff, so the child process's pipe stays in this server.
pub(crate) enum InputPipe {
    #[cfg(unix)]
    Unix(pipe::Receiver),
    #[cfg(windows)]
    Windows(Box<dyn AsyncRead + Send + Unpin>),
}

/// A pipe the agent reads from.
pub(crate) enum OutputPipe {
    #[cfg(unix)]
    Unix(pipe::Sender),
    #[cfg(windows)]
    Windows(Box<dyn AsyncWrite + Send + Unpin>),
}

impl InputPipe {
    #[cfg(unix)]
    pub(crate) fn from_fd(fd: OwnedFd) -> std::io::Result<Self> {
        pipe::Receiver::from_owned_fd(fd).map(Self::Unix)
    }

    #[cfg(windows)]
    pub(crate) fn from_stdio(pipe: impl AsyncRead + Send + Unpin + 'static) -> Self {
        Self::Windows(Box::new(pipe))
    }
}

impl OutputPipe {
    #[cfg(unix)]
    pub(crate) fn from_fd(fd: OwnedFd) -> std::io::Result<Self> {
        pipe::Sender::from_owned_fd(fd).map(Self::Unix)
    }

    #[cfg(windows)]
    pub(crate) fn from_stdio(pipe: impl AsyncWrite + Send + Unpin + 'static) -> Self {
        Self::Windows(Box::new(pipe))
    }
}

impl AsyncRead for InputPipe {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match &mut *self {
            #[cfg(unix)]
            Self::Unix(pipe) => Pin::new(pipe).poll_read(context, buffer),
            #[cfg(windows)]
            Self::Windows(pipe) => Pin::new(pipe).poll_read(context, buffer),
        }
    }
}

impl AsyncWrite for OutputPipe {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match &mut *self {
            #[cfg(unix)]
            Self::Unix(pipe) => Pin::new(pipe).poll_write(context, bytes),
            #[cfg(windows)]
            Self::Windows(pipe) => Pin::new(pipe).poll_write(context, bytes),
        }
    }

    fn poll_flush(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        match &mut *self {
            #[cfg(unix)]
            Self::Unix(pipe) => Pin::new(pipe).poll_flush(context),
            #[cfg(windows)]
            Self::Windows(pipe) => Pin::new(pipe).poll_flush(context),
        }
    }

    fn poll_shutdown(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        match &mut *self {
            #[cfg(unix)]
            Self::Unix(pipe) => Pin::new(pipe).poll_shutdown(context),
            #[cfg(windows)]
            Self::Windows(pipe) => Pin::new(pipe).poll_shutdown(context),
        }
    }
}

/// The agent's stdout or stderr, with what was read past the last full line.
pub(crate) struct LineReader {
    pipe: InputPipe,
    rest: Vec<u8>,
}

/// The agent's stdin, with the SDK's lines not yet written to it.
pub(crate) struct LineWriter {
    pipe: OutputPipe,
    lines: OutgoingLines,
    queued: VecDeque<String>,
}

/// The wire's ends while it doesn't run.
pub(crate) struct Parked {
    stdin: LineWriter,
    stdout: LineReader,
    stderr: LineReader,
    incoming: IncomingLines,
    on_stderr: Arc<dyn Fn(String) + Send + Sync>,
    on_exit: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Parked {
    /// The SDK channel lines are read into, to send it a line no agent wrote.
    pub(crate) fn incoming(&self) -> IncomingLines {
        self.incoming.clone()
    }
}

/// What [`Wire::hand_off`] gives another server: the pipes, and the state to go with them.
#[cfg(unix)]
pub struct WireHandoff {
    pub stdin: OwnedFd,
    pub stdout: OwnedFd,
    pub stderr: OwnedFd,
    pub stdout_rest: Vec<u8>,
    pub stderr_rest: Vec<u8>,
    /// The prompt the agent works on, by its JSON-RPC id.
    pub prompt_id: Option<Value>,
    /// The requests the agent waits on an answer to, as they arrived.
    pub unanswered: Vec<String>,
    pub translator: Translator,
}

struct Running {
    stops: Vec<oneshot::Sender<()>>,
    stdin: JoinHandle<LineWriter>,
    stdout: JoinHandle<LineReader>,
    stderr: JoinHandle<LineReader>,
    incoming: IncomingLines,
    on_stderr: Arc<dyn Fn(String) + Send + Sync>,
    on_exit: Option<Arc<dyn Fn() + Send + Sync>>,
}

pub(crate) struct Wire {
    state: Arc<Mutex<WireState>>,
    translator: Arc<Mutex<Translator>>,
    running: Option<Running>,
    parked: Option<Parked>,
}

impl Wire {
    /// A wire between the agent's pipes and the SDK, paused until [`Self::resume`]. `on_exit`
    /// reports the agent's end when nothing else does: an adopted agent isn't this process's
    /// child.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        runtime: &tokio::runtime::Handle,
        stdin: OutputPipe,
        stdout: InputPipe,
        stderr: InputPipe,
        rests: (Vec<u8>, Vec<u8>),
        incoming: IncomingLines,
        outgoing: OutgoingLines,
        on_stderr: Arc<dyn Fn(String) + Send + Sync>,
        on_exit: Option<Arc<dyn Fn() + Send + Sync>>,
        translator: Translator,
    ) -> Result<Self> {
        // Pipes are made in the runtime's context, which registers them with its reactor.
        let _guard = runtime.enter();
        let parked = Parked {
            stdin: LineWriter {
                pipe: stdin,
                lines: outgoing,
                queued: VecDeque::new(),
            },
            stdout: LineReader {
                pipe: stdout,
                rest: rests.0,
            },
            stderr: LineReader {
                pipe: stderr,
                rest: rests.1,
            },
            incoming,
            on_stderr,
            on_exit,
        };
        Ok(Self {
            state: Arc::default(),
            translator: Arc::new(Mutex::new(translator)),
            running: None,
            parked: Some(parked),
        })
    }

    /// Takes out the answer to a prompt sent before this connection was made. A marker
    /// (see [`ANSWER_MARKER_SESSION`]) follows it through the SDK; then it's
    /// [`Self::taken_answer`].
    #[cfg(unix)]
    pub(crate) fn take_answer(&self, id: &Value, session: &str) {
        let mut state = lock(&self.state);
        let id = id.to_string();
        state.sent.insert(id.clone(), "session/prompt".to_string());
        // Keep the adopted prompt in `prompts` so steering into a turn that was handed off
        // mid-turn still recognizes its answer as taking in the next prompt.
        state.prompts.push((id.clone(), session.to_string()));
        state.taken.insert(id);
    }

    /// The agent carries a running turn on under the next prompt sent into it, on ACP v1, as
    /// `agy acp` does from 1.5.0. Its answer to the running prompt then says the next was
    /// taken in ([`PROMPT_TAKEN_NOTIFICATION`]), in order with what the agent sends under it.
    pub(crate) fn steer_with_prompts(&self) {
        lock(&self.state).steers_with_prompts = true;
    }

    pub(crate) fn taken_answer(&self) -> Option<Value> {
        lock(&self.state).answers.pop_front()
    }

    /// Passes requests the agent sent an earlier connection to the SDK, which answers them.
    #[cfg(unix)]
    pub(crate) fn receive_again(&self, lines: Vec<String>) {
        let Some(incoming) = self
            .running
            .as_ref()
            .map(|running| running.incoming.clone())
            .or_else(|| self.parked.as_ref().map(|parked| parked.incoming.clone()))
        else {
            return;
        };
        let mut state = lock(&self.state);
        for line in lines {
            if !state.note_received(&line).taken {
                incoming.unbounded_send(Ok(line)).ok();
            }
        }
    }

    /// Whether the agent answered `initialize` with ACP v2.
    pub(crate) fn is_v2(&self) -> bool {
        lock(&self.translator).is_v2()
    }

    pub(crate) fn is_paused(&self) -> bool {
        self.parked.is_some()
    }

    /// Whether the connection could be handed over as it is: no request is in flight but at
    /// most the prompt being worked on.
    pub(crate) fn prompt_in_flight(&self) -> Result<Option<Value>, &'static str> {
        let state = lock(&self.state);
        let mut prompt = None;
        for (id, method) in &state.sent {
            if method != "session/prompt" || prompt.is_some() {
                return Err("a request to the agent is in flight");
            }
            prompt = Some(id.clone());
        }
        Ok(prompt.and_then(|id| serde_json::from_str(&id).ok()))
    }

    /// Stops passing lines between messages. Resolves once every task has stopped; pass the
    /// result to [`Self::park`].
    pub(crate) fn pause(&mut self) -> BoxFuture<'static, Option<Parked>> {
        let Some(running) = self.running.take() else {
            return futures::future::ready(None).boxed();
        };
        for stop in running.stops {
            stop.send(()).ok();
        }
        async move {
            let stdin = running.stdin.await.ok()?;
            let stdout = running.stdout.await.ok()?;
            let stderr = running.stderr.await.ok()?;
            Some(Parked {
                stdin,
                stdout,
                stderr,
                incoming: running.incoming,
                on_stderr: running.on_stderr,
                on_exit: running.on_exit,
            })
        }
        .boxed()
    }

    pub(crate) fn park(&mut self, parked: Parked) {
        self.parked = Some(parked);
    }

    pub(crate) fn resume(&mut self, runtime: &tokio::runtime::Handle) {
        let Some(parked) = self.parked.take() else {
            return;
        };
        let (stop_stdin, stdin_stopped) = oneshot::channel();
        let (stop_stdout, stdout_stopped) = oneshot::channel();
        let (stop_stderr, stderr_stopped) = oneshot::channel();
        let stdin = runtime.spawn(write_lines(
            parked.stdin,
            self.state.clone(),
            self.translator.clone(),
            parked.incoming.clone(),
            stdin_stopped,
        ));
        let stdout = runtime.spawn(read_agent_lines(
            parked.stdout,
            self.state.clone(),
            self.translator.clone(),
            parked.incoming.clone(),
            parked.on_exit.clone(),
            stdout_stopped,
        ));
        let on_stderr = parked.on_stderr.clone();
        let stderr = runtime.spawn(async move {
            let mut stderr = parked.stderr;
            let mut stopped = stderr_stopped;
            read_lines(&mut stderr, &mut stopped, |line| on_stderr(line)).await;
            stderr
        });
        self.running = Some(Running {
            stops: vec![stop_stdin, stop_stdout, stop_stderr],
            stdin,
            stdout,
            stderr,
            incoming: parked.incoming,
            on_stderr: parked.on_stderr,
            on_exit: parked.on_exit,
        });
    }

    /// Copies what a paused connection is handed over with. Fails when the SDK wrote anything
    /// since it paused but the progress of a call the agent waits on, or a request other than
    /// the prompt is in flight: then the connection should resume here.
    #[cfg(unix)]
    pub(crate) fn hand_off(&mut self) -> Result<WireHandoff> {
        let parked = self
            .parked
            .as_mut()
            .context("the connection isn't paused")?;
        while let Ok(line) = parked.stdin.lines.try_recv() {
            // The new connection receives the call again, and says so itself.
            if !is_progress(&line) {
                parked.stdin.queued.push_back(line);
            }
        }
        anyhow::ensure!(
            parked.stdin.queued.is_empty(),
            "the agent was sent something while pausing"
        );
        let prompt_id = self.prompt_in_flight().map_err(anyhow::Error::msg)?;
        let parked = self
            .parked
            .as_ref()
            .context("the connection isn't paused")?;
        let unanswered = lock(&self.state)
            .received
            .iter()
            .map(|(_, line)| line.clone())
            .collect();
        let OutputPipe::Unix(stdin) = &parked.stdin.pipe;
        let InputPipe::Unix(stdout) = &parked.stdout.pipe;
        let InputPipe::Unix(stderr) = &parked.stderr.pipe;
        Ok(WireHandoff {
            stdin: stdin.as_fd().try_clone_to_owned()?,
            stdout: stdout.as_fd().try_clone_to_owned()?,
            stderr: stderr.as_fd().try_clone_to_owned()?,
            stdout_rest: parked.stdout.rest.clone(),
            stderr_rest: parked.stderr.rest.clone(),
            prompt_id,
            unanswered,
            translator: lock(&self.translator).clone(),
        })
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        if let Some(running) = self.running.take() {
            running.stdin.abort();
            running.stdout.abort();
            running.stderr.abort();
        }
    }
}

/// Whether the line tells the agent that a call it made to an MCP server on the connection is
/// still at work.
#[cfg(unix)]
fn is_progress(line: &str) -> bool {
    serde_json::from_str::<Value>(line).is_ok_and(|message| {
        message.get("id").is_none()
            && message["method"] == "mcp/message"
            && message["params"]["method"] == "notifications/progress"
    })
}

fn lock<State>(state: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    // The state stays consistent line by line, so a panic elsewhere can't leave it half done.
    state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Passes a line for the SDK on, unless its answer is taken out for the thread.
fn pass_to_sdk(state: &Mutex<WireState>, incoming: &IncomingLines, line: String) {
    let received = lock(state).note_received(&line);
    let line = if received.taken {
        marker_line(ANSWER_MARKER_SESSION)
    } else {
        line
    };
    incoming.unbounded_send(Ok(line)).ok();
    if let Some(session) = received.steered_session {
        incoming
            .unbounded_send(Ok(prompt_taken_line(&session)))
            .ok();
    }
}

/// Writes the SDK's lines to the agent, one whole line at a time, until stopped.
async fn write_lines(
    mut writer: LineWriter,
    state: Arc<Mutex<WireState>>,
    translator: Arc<Mutex<Translator>>,
    incoming: IncomingLines,
    mut stopped: oneshot::Receiver<()>,
) -> LineWriter {
    loop {
        let line = match writer.queued.pop_front() {
            Some(line) => line,
            None => {
                tokio::select! {
                    biased;
                    _ = &mut stopped => return writer,
                    line = writer.lines.next() => match line {
                        Some(line) => line,
                        // The SDK is gone.
                        None => return writer,
                    },
                }
            }
        };
        lock(&state).note_sent(&line);
        let translated = lock(&translator).outgoing(line);
        for line in translated.to_sdk {
            pass_to_sdk(&state, &incoming, line);
        }
        let mut bytes = Vec::new();
        for line in translated.to_agent {
            bytes.extend_from_slice(line.as_bytes());
            bytes.push(b'\n');
        }
        if let Err(error) = writer.pipe.write_all(&bytes).await {
            log::warn!("failed to write to the agent: {error}");
            return writer;
        }
    }
}

/// Passes the agent's lines to the SDK, taking out answers meant for the thread.
async fn read_agent_lines(
    mut reader: LineReader,
    state: Arc<Mutex<WireState>>,
    translator: Arc<Mutex<Translator>>,
    incoming: IncomingLines,
    on_exit: Option<Arc<dyn Fn() + Send + Sync>>,
    mut stopped: oneshot::Receiver<()>,
) -> LineReader {
    let closed = read_lines(&mut reader, &mut stopped, |line| {
        let lines = lock(&translator).incoming(line);
        for line in lines {
            pass_to_sdk(&state, &incoming, line);
        }
    })
    .await;
    if closed && let Some(on_exit) = on_exit {
        on_exit();
    }
    reader
}

/// Reads lines until stopped or the pipe closes, which it returns. A partial line stays in
/// the reader, so stopping loses nothing.
async fn read_lines(
    reader: &mut LineReader,
    stopped: &mut oneshot::Receiver<()>,
    mut on_line: impl FnMut(String),
) -> bool {
    let mut chunk = vec![0u8; 64 * 1024];
    // Up to here `rest` has no line's end: an image an agent reads is one line of megabytes,
    // which isn't looked through again as each chunk of it comes.
    let mut searched = 0;
    loop {
        let mut taken = 0;
        while let Some(found) = memchr::memchr(b'\n', &reader.rest[searched..]) {
            let end = searched + found;
            let line = String::from_utf8_lossy(&reader.rest[taken..end]);
            on_line(line.trim_end_matches('\r').to_string());
            taken = end + 1;
            searched = taken;
        }
        reader.rest.drain(..taken);
        searched = reader.rest.len();
        tokio::select! {
            biased;
            _ = &mut *stopped => return false,
            // Reading is cancel safe: bytes are only taken when the read completes.
            read = reader.pipe.read(&mut chunk) => match read {
                Ok(0) => return true,
                Ok(count) => reader.rest.extend_from_slice(&chunk[..count]),
                Err(error) => {
                    log::warn!("failed to read from the agent: {error}");
                    return true;
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prompt(id: u64, session: &str) -> String {
        serde_json::json!({"jsonrpc": "2.0", "id": id, "method": "session/prompt",
            "params": {"sessionId": session, "prompt": []}})
        .to_string()
    }

    fn answer(id: u64, stop_reason: &str) -> String {
        serde_json::json!({"jsonrpc": "2.0", "id": id, "result": {"stopReason": stop_reason}})
            .to_string()
    }

    /// An agent that steers with prompts took in the next prompt of the session when it
    /// answers the running one, unless it stopped.
    #[test]
    fn notes_the_next_prompt_taken_in() {
        let mut state = WireState {
            steers_with_prompts: true,
            ..WireState::default()
        };
        state.note_sent(&prompt(1, "s"));
        state.note_sent(&prompt(2, "other"));
        state.note_sent(&prompt(3, "s"));
        state.note_sent(&prompt(4, "s"));
        assert_eq!(
            state.note_received(&answer(1, "end_turn")).steered_session,
            Some("s".to_string())
        );
        assert_eq!(
            state.note_received(&answer(2, "end_turn")).steered_session,
            None
        );
        assert_eq!(
            state.note_received(&answer(3, "cancelled")).steered_session,
            None
        );
        assert_eq!(
            state.note_received(&answer(4, "end_turn")).steered_session,
            None
        );
        assert!(state.prompts.is_empty());
    }

    /// Lines come whole however the pipe cuts them, one of megabytes too, and a stop keeps the
    /// part of a line read for whoever reads on.
    #[cfg(unix)]
    #[tokio::test]
    async fn lines_come_whole_however_the_pipe_cuts_them() {
        let (mut sender, receiver) = pipe::pipe().expect("a pipe");
        let mut reader = LineReader {
            pipe: InputPipe::Unix(receiver),
            rest: Vec::new(),
        };
        let long = "x".repeat(3 * 1024 * 1024);
        let sent = format!("one\r\n{long}\ntwo\n\nthe ha");
        let writing = tokio::spawn(async move {
            sender.write_all(sent.as_bytes()).await.expect("written");
            sender
        });
        let (stop, mut stopped) = oneshot::channel();
        let mut stop = Some(stop);
        let mut lines = Vec::new();
        let closed = read_lines(&mut reader, &mut stopped, |line| {
            lines.push(line);
            if lines.len() == 4
                && let Some(stop) = stop.take()
            {
                stop.send(()).ok();
            }
        })
        .await;
        assert!(!closed);
        assert!(lines == ["one", &long, "two", ""]);

        let mut sender = writing.await.expect("the writer");
        sender.write_all(b"lf\nend").await.expect("written");
        drop(sender);
        let (_stop, mut stopped) = oneshot::channel();
        lines.clear();
        assert!(read_lines(&mut reader, &mut stopped, |line| lines.push(line)).await);
        assert_eq!(lines, ["the half"]);
        assert_eq!(reader.rest, b"end");
    }

    /// Another agent queues a prompt sent into a running turn, or refuses it.
    #[test]
    fn notes_no_prompt_taken_in_by_other_agents() {
        let mut state = WireState::default();
        state.note_sent(&prompt(1, "s"));
        state.note_sent(&prompt(2, "s"));
        assert_eq!(
            state.note_received(&answer(1, "end_turn")).steered_session,
            None
        );
    }
}
