//! A connection to `agentz-server`, for the app and other clients. Requests are sent as soon as
//! they're made and answered through futures. Events arrive in order on [`Events`], which also
//! delivers the answers, so keep polling it: an answer comes only after the events the server
//! sent before it were taken, which means a client that applies events as it takes them is up
//! to date when it hears back.

pub mod bare;
pub mod bonjour;
pub mod network;
pub mod routes;
pub mod ssh;
pub mod tailscale;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentz_protocol::{
    ClientHello, ClientKind, ClientMessage, ErrorResponse, Event, PROTOCOL_VERSION, Request,
    Response, ServerMessage, ServerWelcome, ThreadId, read_message, write_message,
};
use anyhow::{Context as _, Result, anyhow, bail};
use collections::HashMap;
use futures::channel::{mpsc, oneshot};
use futures::{FutureExt as _, StreamExt as _};
use parking_lot::Mutex;
use tokio::io::{AsyncRead, AsyncWrite};

/// How long a server has to answer hello, as herdr bounds its handshakes. One on this machine
/// is already listening; one over SSH may first be started, which loads the login shell's
/// environment.
pub const LOCAL_WELCOME_TIMEOUT: Duration = Duration::from_secs(5);
pub const REMOTE_WELCOME_TIMEOUT: Duration = Duration::from_secs(60);

enum Incoming {
    Event(Event),
    Response {
        id: u64,
        result: Result<Response, ErrorResponse>,
    },
}

/// The server speaks another protocol version, so the only thing a client can do there is
/// update it, over [`bare`] (round topic 9 A in `design/updates/`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtocolMismatch {
    pub server_protocol: u32,
    pub server_version: String,
}

impl ProtocolMismatch {
    /// Whether the server is the older one, so updating it lets this client connect.
    pub fn server_is_older(&self) -> bool {
        self.server_protocol < PROTOCOL_VERSION
    }
}

impl std::fmt::Display for ProtocolMismatch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "the server runs agentZ {} (protocol version {}), this client protocol version \
             {PROTOCOL_VERSION}",
            self.server_version, self.server_protocol
        )
    }
}

impl std::error::Error for ProtocolMismatch {}

/// Ends when the connection does.
pub struct Events {
    incoming: mpsc::UnboundedReceiver<Incoming>,
    pending: PendingResponses,
}

impl Events {
    pub async fn next(&mut self) -> Option<Event> {
        loop {
            match self.incoming.next().await {
                Some(Incoming::Event(event)) => return Some(event),
                Some(Incoming::Response { id, result }) => {
                    let responder = self
                        .pending
                        .lock()
                        .as_mut()
                        .and_then(|pending| pending.remove(&id));
                    if let Some(responder) = responder {
                        responder.send(result).ok();
                    }
                }
                None => {
                    // Dropping the responders fails the requests still waiting.
                    self.pending.lock().take();
                    return None;
                }
            }
        }
    }
}

type PendingResponses =
    Arc<Mutex<Option<HashMap<u64, oneshot::Sender<Result<Response, ErrorResponse>>>>>>;

/// Cloning shares the connection.
#[derive(Clone)]
pub struct Connection {
    welcome: Arc<ServerWelcome>,
    outgoing: mpsc::UnboundedSender<ClientMessage>,
    /// `None` once the connection has closed.
    pending: PendingResponses,
    next_id: Arc<AtomicU64>,
    /// The reading and writing tasks, which hold the stream.
    tasks: Arc<[tokio::task::AbortHandle]>,
}

impl Connection {
    /// Says hello over the stream and, if the server accepts within `welcome_timeout`, starts
    /// reading and writing on the runtime.
    pub async fn new(
        runtime: &tokio::runtime::Handle,
        stream: impl AsyncRead + AsyncWrite + Send + 'static,
        client_kind: ClientKind,
        client_version: String,
        welcome_timeout: Duration,
    ) -> Result<(Self, Events)> {
        let (mut reader, mut writer) = tokio::io::split(stream);
        let hello = ClientHello {
            protocol_version: PROTOCOL_VERSION,
            client_version,
            client_kind,
            bare: false,
            machine: hostname(),
        };
        let welcome = runtime
            .spawn(async move {
                let handshake = async {
                    write_message(&mut writer, &hello).await?;
                    let welcome: ServerWelcome = read_message(&mut reader)
                        .await?
                        .context("the server closed the connection")?;
                    anyhow::Ok(welcome)
                };
                // The whole answer, not each read: a server that sends part of it and stalls
                // would otherwise hold the connection forever.
                let welcome = tokio::time::timeout(welcome_timeout, handshake)
                    .await
                    .map_err(|_| {
                        anyhow!(
                            "agentz-server didn't answer within {} seconds",
                            welcome_timeout.as_secs()
                        )
                    })??;
                anyhow::Ok((welcome, reader, writer))
            })
            .await
            .context("the connection task ended")?;
        let (welcome, mut reader, mut writer) = welcome?;
        if welcome.protocol_version != PROTOCOL_VERSION {
            return Err(ProtocolMismatch {
                server_protocol: welcome.protocol_version,
                server_version: welcome.server_version,
            }
            .into());
        }
        if let Some(error) = &welcome.error {
            bail!("the server refused the connection: {error}");
        }

        let (outgoing, mut outgoing_messages) = mpsc::unbounded::<ClientMessage>();
        let (incoming, incoming_receiver) = mpsc::unbounded();
        let pending: PendingResponses = Arc::new(Mutex::new(Some(HashMap::default())));
        let writing = runtime.spawn(async move {
            while let Some(message) = outgoing_messages.next().await {
                if let Err(error) = write_message(&mut writer, &message).await {
                    log::warn!("failed to write to the server: {error:#}");
                    break;
                }
            }
        });
        let reading = runtime.spawn(async move {
            loop {
                let message = match read_message::<ServerMessage>(&mut reader).await {
                    Ok(Some(ServerMessage::Response { id, result })) => {
                        Incoming::Response { id, result }
                    }
                    Ok(Some(ServerMessage::Event(event))) => Incoming::Event(event),
                    Ok(None) => break,
                    Err(error) => {
                        log::warn!("failed to read from the server: {error:#}");
                        break;
                    }
                };
                if incoming.unbounded_send(message).is_err() {
                    break;
                }
            }
        });

        let events = Events {
            incoming: incoming_receiver,
            pending: pending.clone(),
        };
        let connection = Self {
            welcome: Arc::new(welcome),
            outgoing,
            pending,
            next_id: Arc::new(AtomicU64::new(1)),
            tasks: Arc::new([writing.abort_handle(), reading.abort_handle()]),
        };
        Ok((connection, events))
    }

    pub fn welcome(&self) -> &ServerWelcome {
        &self.welcome
    }

    /// Drops the connection now, as when it went quiet: the events end, waiting requests fail
    /// and the stream closes (over SSH, ssh is stopped). The server and its agents keep
    /// running.
    pub fn close(&self) {
        for task in self.tasks.iter() {
            task.abort();
        }
    }

    pub fn is_closed(&self) -> bool {
        self.pending.lock().is_none()
    }

    /// Sends the request now. The future only waits for the answer, so dropping it doesn't
    /// take the request back.
    pub fn request(
        &self,
        request: Request,
    ) -> impl Future<Output = Result<Response>> + Send + 'static {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (responder, response) = oneshot::channel();
        let sent = match self.pending.lock().as_mut() {
            Some(pending) => {
                pending.insert(id, responder);
                self.outgoing
                    .unbounded_send(ClientMessage::Request { id, request })
                    .is_ok()
            }
            None => false,
        };
        async move {
            if !sent {
                bail!("not connected to the server");
            }
            match response.await {
                Ok(Ok(response)) => Ok(response),
                Ok(Err(error)) => Err(anyhow!(error.message)),
                Err(_) => Err(anyhow!("the connection to the server closed")),
            }
        }
        .boxed()
    }

    /// Opens a subchat beside `thread_id` ([`Request::ForkSubchat`], t3code's side chat): a
    /// thread linked to it as its parent ([`projects::Thread::subchat`]), so it opens full
    /// screen under it, with the same lineage as a subthread. `prompt` is sent at once; `draft`
    /// is left in its composer. Answers with the subchat.
    pub fn fork_subchat(
        &self,
        thread_id: ThreadId,
        prompt: Option<String>,
        draft: Option<String>,
    ) -> impl Future<Output = Result<ThreadId>> + Send + 'static {
        let response = self.request(Request::ForkSubchat {
            thread_id,
            prompt,
            draft,
        });
        async move {
            match response.await? {
                Response::ThreadCreated(subchat) => Ok(subchat),
                response => Err(anyhow!("unexpected answer to a subchat: {response:?}")),
            }
        }
    }

    /// The local branches in the thread's checkout ([`Request::ListBranches`]): which is
    /// checked out, what its changes are compared with, and all of them.
    pub fn list_branches(
        &self,
        thread_id: ThreadId,
    ) -> impl Future<Output = Result<Branches>> + Send + 'static {
        let response = self.request(Request::ListBranches { thread_id });
        async move {
            match response.await? {
                Response::Branches {
                    current,
                    base_ref,
                    branches,
                } => Ok(Branches {
                    current,
                    base_ref,
                    branches,
                }),
                response => Err(anyhow!(
                    "unexpected answer to listing branches: {response:?}"
                )),
            }
        }
    }

    /// Checks out `branch` in the thread's checkout, or with `create` makes it first
    /// ([`Request::SwitchBranch`]).
    pub fn switch_branch(
        &self,
        thread_id: ThreadId,
        branch: String,
        create: bool,
    ) -> impl Future<Output = Result<()>> + Send + 'static {
        let response = self.request(Request::SwitchBranch {
            thread_id,
            branch,
            create,
        });
        async move {
            match response.await? {
                Response::Ok => Ok(()),
                response => Err(anyhow!(
                    "unexpected answer to switching branch: {response:?}"
                )),
            }
        }
    }

    /// Commits all of the thread's checkout's changes, and with `push` pushes them
    /// ([`Request::GitCommit`]). Answers with the commit.
    pub fn git_commit(
        &self,
        thread_id: ThreadId,
        message: String,
        push: bool,
    ) -> impl Future<Output = Result<GitCommitted>> + Send + 'static {
        let response = self.request(Request::GitCommit {
            thread_id,
            message,
            push,
        });
        async move {
            match response.await? {
                Response::GitCommitted { sha, pushed } => Ok(GitCommitted { sha, pushed }),
                response => Err(anyhow!("unexpected answer to a commit: {response:?}")),
            }
        }
    }
}

/// [`Connection::list_branches`]'s answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Branches {
    /// `None` when HEAD is detached.
    pub current: Option<String>,
    /// What [`agentz_protocol::diff::DiffScope::AgainstBase`] compares with, such as
    /// `origin/main`.
    pub base_ref: Option<String>,
    /// The local branches, the most recently committed to first.
    pub branches: Vec<String>,
}

/// [`Connection::git_commit`]'s answer.
#[derive(Clone, Debug, PartialEq)]
pub struct GitCommitted {
    pub sha: String,
    pub pushed: bool,
}

/// This machine's name, which the client gives the server in its hello.
pub fn hostname() -> Option<String> {
    #[cfg(unix)]
    {
        let mut buffer = [0u8; 256];
        // SAFETY: the buffer is as long as the length given.
        if unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) } != 0 {
            return None;
        }
        let length = buffer.iter().position(|byte| *byte == 0)?;
        let name = String::from_utf8_lossy(&buffer[..length]).into_owned();
        return Some(name).filter(|name| !name.is_empty());
    }
    #[cfg(windows)]
    {
        std::env::var("COMPUTERNAME")
            .ok()
            .filter(|name| !name.is_empty())
    }
}

#[doc(hidden)]
pub trait ByteStream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> ByteStream for T {}

#[doc(hidden)]
pub type BoxedByteStream = Box<dyn ByteStream>;

/// Opens the server's local IPC endpoint as a byte stream.
#[doc(hidden)]
pub async fn connect_local_stream(socket: &Path) -> std::io::Result<BoxedByteStream> {
    #[cfg(unix)]
    {
        return tokio::net::UnixStream::connect(socket)
            .await
            .map(|stream| Box::new(stream) as BoxedByteStream);
    }
    #[cfg(windows)]
    {
        use interprocess::ConnectWaitMode;
        use interprocess::os::windows::named_pipe::{pipe_mode, tokio::DuplexPipeStream};

        return DuplexPipeStream::<pipe_mode::Bytes>::connect_by_path_with_wait_mode(
            socket,
            ConnectWaitMode::Timeout(Duration::from_secs(1)),
        )
        .await
        .map(|stream| Box::new(stream) as BoxedByteStream);
    }
}

/// Connects to the server listening on `socket`.
pub async fn connect_local(
    runtime: &tokio::runtime::Handle,
    socket: &Path,
    client_kind: ClientKind,
    client_version: String,
) -> Result<(Connection, Events)> {
    let path = socket.to_path_buf();
    let stream = runtime
        .spawn(async move { connect_local_stream(&path).await })
        .await
        .context("the connection task ended")?
        .with_context(|| format!("connecting to {}", socket.display()))?;
    Connection::new(
        runtime,
        stream,
        client_kind,
        client_version,
        LOCAL_WELCOME_TIMEOUT,
    )
    .await
}

/// Runs `agentz-server start`, which returns once a server is listening.
pub async fn start_local_server(runtime: &tokio::runtime::Handle, binary: &Path) -> Result<()> {
    let mut command = tokio::process::Command::new(binary);
    command.arg("start").stdin(std::process::Stdio::null());
    let output = runtime
        .spawn(async move { child_process::output(&mut command).await })
        .await
        .context("the start task ended")?
        .with_context(|| format!("running {} start", binary.display()))?;
    if !output.status.success() {
        bail!(
            "{} start failed ({}): {}",
            binary.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::time::Duration;

    use agentz_protocol::ConnectionId;
    use agentz_protocol::agents::AgentId;
    use agentz_protocol::thread::{Entry, ThreadView};

    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(10);

    fn start_server(
        data_dir: &Path,
        custom_agents: BTreeMap<AgentId, agentz_server::CustomAgent>,
    ) -> agentz_server::ServerHandle {
        // agentZ runs agents only on accounts it keeps.
        let agents = data_dir.join("agents");
        std::fs::create_dir_all(&agents).expect("agents folder");
        std::fs::write(
            agents.join("accounts.json"),
            r#"{"mock": {"accounts": [{"id": 1}], "last_id": 1}}"#,
        )
        .expect("the mock's account");
        agentz_server::start(
            tokio::runtime::Handle::current(),
            agentz_server::ServerConfig {
                data_dir: data_dir.to_path_buf(),
                version: "0.0.0-test".into(),
                http_client: Arc::new(http_client::BlockedHttpClient),
                releases_url: "http://127.0.0.1:9".into(),
                shell_environment_ready: futures::future::ready(()).boxed().shared(),
                custom_agents,
                agent_control: None,
                hands_pages_to_clients: false,
                terminal_shell: None,
                agent_cli_home: None,
                title_generation_path: None,
                keep_awake: Vec::new(),
                listener: None,
                handed_over: None,
            },
        )
        .expect("server starts")
    }

    async fn connect(server: &agentz_server::ServerHandle) -> (Connection, Events) {
        let (client_stream, server_stream) = tokio::io::duplex(1 << 16);
        server.serve(server_stream);
        Connection::new(
            &tokio::runtime::Handle::current(),
            client_stream,
            ClientKind::App,
            "0.0.0-test".into(),
            TIMEOUT,
        )
        .await
        .expect("connects")
    }

    /// herdr's handshake deadline: a server that says nothing, sends part of its answer, or
    /// trickles it in a byte at a time is given up on once the deadline passes.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_server_that_doesnt_answer_hello_is_given_up_on() {
        use tokio::io::AsyncWriteExt as _;

        let deadline = Duration::from_millis(200);
        for (prefix, trickles) in [
            (vec![], false),
            (vec![100, 0], false),
            (vec![100, 0, 0, 0, b'{'], false),
            (vec![100, 0, 0, 0], true),
        ] {
            let (client_stream, mut server_stream) = tokio::io::duplex(1 << 16);
            let server = tokio::spawn(async move {
                server_stream.write_all(&prefix).await.ok();
                for _ in 0..if trickles { 50 } else { 0 } {
                    tokio::time::sleep(Duration::from_millis(40)).await;
                    if server_stream.write_all(b" ").await.is_err() {
                        return;
                    }
                }
                // Keeps the stream open past the deadline.
                tokio::time::sleep(Duration::from_secs(2)).await;
            });
            let started = std::time::Instant::now();
            let result = Connection::new(
                &tokio::runtime::Handle::current(),
                client_stream,
                ClientKind::App,
                "0.0.0-test".into(),
                deadline,
            )
            .await;
            let elapsed = started.elapsed();
            let Err(error) = result else {
                panic!("connected to a server that never answered");
            };
            assert!(
                format!("{error:#}").contains("didn't answer within"),
                "{error:#}"
            );
            assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
            server.abort();
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn closing_a_connection_ends_its_events_and_requests() {
        let data_dir = tempfile::tempdir().expect("temp dir");
        let server = start_server(data_dir.path(), BTreeMap::new());
        let (connection, mut events) = connect(&server).await;
        connection.close();
        assert!(
            tokio::time::timeout(TIMEOUT, events.next())
                .await
                .expect("in time")
                .is_none()
        );
        assert!(connection.is_closed());
        assert!(connection.request(Request::SubscribeSession).await.is_err());
    }

    /// `None` without python3 to run the mock agent.
    fn mock_agent() -> Option<agentz_server::CustomAgent> {
        let path = std::env::var_os("PATH")?;
        let Some(python) = std::env::split_paths(&path)
            .map(|dir| dir.join("python3"))
            .find(|candidate| candidate.is_file())
        else {
            eprintln!("skipping: python3 not found");
            return None;
        };
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../agent_thread/test_support/mock_agent.py");
        Some(agentz_server::CustomAgent {
            name: "Mock".into(),
            command: registry::AgentCommand {
                path: python,
                args: vec![script.to_string_lossy().into_owned()],
                env: Default::default(),
                env_remove: Vec::new(),
            },
            info: None,
            accounts: Some(agentz_server::AgentDescription {
                home_variables: BTreeMap::from([("MOCK_HOME".into(), String::new())]),
                ..agentz_server::AgentDescription::default()
            }),
        })
    }

    fn agent_text(view: &ThreadView) -> String {
        view.entries()
            .iter()
            .filter_map(|entry| match entry {
                Entry::AgentMessage(text) => Some(text.to_string()),
                _ => None,
            })
            .collect()
    }

    fn apply(view: &mut ThreadView, connection: ConnectionId, events: Vec<Event>) {
        for event in events {
            if let Event::Thread {
                connection: updated,
                update,
            } = event
                && updated == connection
            {
                view.apply(update);
            }
        }
    }

    /// Applies the thread's updates until `done` holds.
    async fn follow(
        events: &mut Events,
        view: &mut ThreadView,
        connection: ConnectionId,
        done: impl Fn(&ThreadView) -> bool,
    ) {
        tokio::time::timeout(TIMEOUT, async {
            while !done(view) {
                let event = events.next().await.expect("the connection stays open");
                apply(view, connection, vec![event]);
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timed out; thread {view:#?}"));
    }

    /// Waits for the answer, keeping the events that come first.
    async fn request(
        connection: &Connection,
        events: &mut Events,
        received: &mut Vec<Event>,
        request: Request,
    ) -> Result<Response> {
        let response = connection.request(request);
        futures::pin_mut!(response);
        loop {
            futures::select_biased! {
                response = response.as_mut().fuse() => return response,
                event = events.next().fuse() => match event {
                    Some(event) => received.push(event),
                    None => return response.await,
                },
            }
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn requests_and_events() {
        let data_dir = tempfile::tempdir().expect("temp dir");
        let project_dir = tempfile::tempdir().expect("temp dir");
        let server = start_server(data_dir.path(), BTreeMap::new());
        let (connection, mut events) = connect(&server).await;
        assert_eq!(connection.welcome().pid, std::process::id());
        let mut received = Vec::new();

        let session = request(
            &connection,
            &mut events,
            &mut received,
            Request::SubscribeSession,
        )
        .await;
        assert!(matches!(session, Ok(Response::Session(_))));
        let added = request(
            &connection,
            &mut events,
            &mut received,
            Request::AddProject {
                path: project_dir.path().to_path_buf(),
            },
        )
        .await;
        assert!(matches!(added, Ok(Response::ProjectAdded(_))));
        // The change came before the answer.
        assert!(
            received.iter().any(
                |event| matches!(event, Event::Projects(update) if update.changed.projects.len() == 1)
            ),
            "{received:?}"
        );
        let refused = request(
            &connection,
            &mut events,
            &mut received,
            Request::DeleteThread(projects::ThreadId(99)),
        )
        .await;
        assert!(refused.is_err());

        request(&connection, &mut events, &mut received, Request::Shutdown)
            .await
            .expect("shuts down");
        assert!(events.next().await.is_none());
        assert!(connection.request(Request::SubscribeSession).await.is_err());
        assert!(connection.is_closed());
    }

    /// What the app goes through when it restarts mid-turn: the turn keeps going, and the new
    /// connection's copy of the thread catches up without losing or repeating any text.
    #[tokio::test(flavor = "multi_thread")]
    async fn reattaches_to_a_turn_in_progress() {
        let Some(mock_agent) = mock_agent() else {
            return;
        };
        let data_dir = tempfile::tempdir().expect("temp dir");
        let project_dir = tempfile::tempdir().expect("temp dir");
        let server = start_server(
            data_dir.path(),
            BTreeMap::from_iter([(AgentId::new("mock"), mock_agent)]),
        );

        let (connection, mut events) = connect(&server).await;
        let mut received = Vec::new();
        let Ok(Response::ProjectAdded(project_id)) = request(
            &connection,
            &mut events,
            &mut received,
            Request::AddProject {
                path: project_dir.path().to_path_buf(),
            },
        )
        .await
        else {
            panic!("expected a project");
        };
        let Ok(Response::ThreadCreated(thread_id)) = request(
            &connection,
            &mut events,
            &mut received,
            Request::CreateThread {
                project_id,
                agent_id: AgentId::new("mock"),
                workspace: Default::default(),
                account: Default::default(),
                config_options: Vec::new(),
            },
        )
        .await
        else {
            panic!("expected a thread");
        };
        let thread = ConnectionId::Thread(thread_id);
        let Ok(Response::Thread(mut view)) = request(
            &connection,
            &mut events,
            &mut received,
            Request::SubscribeThread(thread),
        )
        .await
        else {
            panic!("expected the thread's snapshot");
        };
        received.clear();
        request(
            &connection,
            &mut events,
            &mut received,
            Request::Prompt {
                connection: thread,
                prompt: agentz_protocol::PromptPart::text("slow"),
            },
        )
        .await
        .expect("prompts");
        apply(&mut view, thread, std::mem::take(&mut received));
        follow(&mut events, &mut view, thread, |view| {
            !agent_text(view).is_empty()
        })
        .await;
        drop((connection, events));

        let (connection, mut events) = connect(&server).await;
        let Ok(Response::Thread(mut view)) = request(
            &connection,
            &mut events,
            &mut received,
            Request::SubscribeThread(thread),
        )
        .await
        else {
            panic!("expected the thread's snapshot");
        };
        assert!(view.is_working());
        let partial = agent_text(&view);
        assert!(
            !partial.is_empty() && partial != "One two three four five",
            "{partial:?}"
        );
        apply(&mut view, thread, std::mem::take(&mut received));
        follow(&mut events, &mut view, thread, |view| !view.is_working()).await;
        assert_eq!(agent_text(&view), "One two three four five");
    }
}
