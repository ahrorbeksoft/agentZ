//! Steering Claude Agent without waiting for the command it runs. Claude Code takes a message
//! sent into a turn only once the tool call it waits on returns. Claude Code 2.1.337 moved a
//! running command to the background for it ("so that a message that arrived while it was
//! running can reach you"), and 2.1.341 no longer does, so a steer or a task's result waited
//! minutes behind a build. Claude Code still backgrounds its foreground work on request
//! (Ctrl-B, the Agent SDK's `backgroundTasks`, the `background_tasks` control request), but
//! Claude Agent's ACP adapter never asks. It runs the CLI that `CLAUDE_CODE_EXECUTABLE`
//! names, so agentZ names itself: `agentz-server` with [`REAL_CLI_VARIABLE`] set passes every
//! line between the adapter and the real CLI unchanged, and when a user message reaches a turn
//! whose foreground work runs, it asks the CLI to move that work to the background. The work
//! goes on, and the turn takes the message in at once. Claude Code reports a command as
//! foreground work only some seconds after it starts it, so a message that comes before then
//! waits on the step it came in, the assistant message being written or whose tool calls run,
//! and that step's commands are moved once they're reported, those it starts later too. Claude
//! Code starts the next call of a batch (an assistant message's tool calls) as soon as one moves
//! to the background, so work that a later call in its batch waits on, such as a read of the
//! file a command writes, stays in the foreground until that call no longer waits.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};

use agentz_protocol::agents::AgentCommand;
use anyhow::{Context as _, Result};
use serde_json::{Value, json};

pub(crate) mod permissions;

use permissions::RemovalCheck;

/// Set on Claude Agent's process to the Claude Code it would run: `agentz-server` started with
/// it runs as the steering proxy in front of that CLI.
pub const REAL_CLI_VARIABLE: &str = "AGENTZ_CLAUDE_CLI";

/// The variable by which Claude Agent's adapter runs another Claude Code.
pub const EXECUTABLE_VARIABLE: &str = "CLAUDE_CODE_EXECUTABLE";

/// Marks the control requests the proxy sends, whose answers the adapter never asked for.
const REQUEST_PREFIX: &str = "agentz-background-";

/// Makes Claude Agent run its Claude Code through this binary's proxy: the CLI beside the
/// adapter, as it ships, or the one the account's environment names.
pub(crate) fn steer_through_proxy(command: &mut AgentCommand) {
    let real_cli = match command.env.get(EXECUTABLE_VARIABLE) {
        Some(named) => PathBuf::from(named),
        None => match command.path.parent() {
            Some(folder) => folder.join("claude"),
            None => return,
        },
    };
    if !real_cli.is_file() {
        log::warn!(
            "Claude Agent's Claude Code isn't at {}; it steers without the proxy",
            real_cli.display()
        );
        return;
    }
    let proxy = match std::env::current_exe() {
        Ok(proxy) => proxy,
        Err(error) => {
            log::error!("finding agentz-server for Claude Agent's steering: {error}");
            return;
        }
    };
    command.env.insert(
        REAL_CLI_VARIABLE.to_string(),
        real_cli.to_string_lossy().into_owned(),
    );
    command.env.insert(
        EXECUTABLE_VARIABLE.to_string(),
        proxy.to_string_lossy().into_owned(),
    );
}

/// Runs the real CLI with this process's arguments, between this process's stdin and stdout,
/// and exits with its exit code.
pub fn run(real_cli: OsString) -> Result<()> {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    let code = proxy(&real_cli, &arguments, std::io::stdin(), std::io::stdout())?;
    std::process::exit(code);
}

/// Runs `real_cli` with `arguments`, passing `input` to it and its output to `output`, and
/// returns its exit code.
pub fn proxy(
    real_cli: &OsString,
    arguments: &[OsString],
    input: impl Read + Send + 'static,
    output: impl Write + Send + 'static,
) -> Result<i32> {
    // The proxy is a process of its own with nothing else to do, so it blocks on the CLI.
    #[allow(
        clippy::disallowed_methods,
        reason = "a synchronous process of its own"
    )]
    let mut child = Command::new(real_cli)
        .args(arguments)
        // Nothing the CLI runs should take itself for the proxy.
        .env_remove(REAL_CLI_VARIABLE)
        .env_remove(EXECUTABLE_VARIABLE)
        .env_remove(agent_thread::REMOVAL_CHECK_VARIABLE)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .with_context(|| format!("starting {}", real_cli.to_string_lossy()))?;
    let to_cli: ToCli = Arc::new(Mutex::new(Some(
        child.stdin.take().context("the CLI's stdin")?,
    )));
    let child_output = child.stdout.take().context("the CLI's stdout")?;
    let state = Arc::new(Mutex::new(State::default()));

    let output_thread = std::thread::spawn({
        let state = state.clone();
        let to_cli = to_cli.clone();
        move || pass_output(child_output, output, &state, &to_cli)
    });
    // It ends with the adapter's input, or the CLI's.
    std::thread::spawn(move || pass_input(input, &to_cli, &state));

    if let Err(error) = output_thread
        .join()
        .map_err(|_| anyhow::anyhow!("panicked"))
    {
        log::error!("passing the CLI's output: {error}");
    }
    let status = child.wait().context("waiting for the CLI")?;
    Ok(status.code().unwrap_or(1))
}

/// The CLI's input, written by both threads: the adapter's lines, and the proxy's requests
/// once the CLI reports work a message waits on. The input thread closes it as the adapter's
/// input ends.
type ToCli = Arc<Mutex<Option<ChildStdin>>>;

/// What the proxy knows of the CLI's turn: its foreground work, the tool calls in progress,
/// the message waiting to be taken in, and the requests it sent.
#[derive(Default)]
struct State {
    /// The tasks running in the foreground (Claude Code's `task_started` with
    /// `is_backgrounded: false`): commands and subagents the turn waits on, each with the tool
    /// call that started it.
    foreground: HashMap<String, Option<String>>,
    /// The main conversation's tool calls that haven't returned, in the order they came.
    running_tools: Vec<RunningTool>,
    /// Whether a turn runs, so a user message comes into it rather than starting one.
    turn_runs: bool,
    /// The user message that came into the turn and isn't taken in yet: the foreground work
    /// its step reports goes to the background at once.
    waiting_message: Option<WaitingMessage>,
    requests_sent: u64,
}

/// A user message Claude Code takes in once the step it came in ends.
struct WaitingMessage {
    /// The assistant message whose tool calls it waits on. Unknown while none of it has come,
    /// as when the message arrives while Claude is still writing it.
    step: Option<String>,
}

/// A tool call of the main conversation that hasn't returned.
struct RunningTool {
    id: String,
    /// The assistant message whose batch it's in.
    batch: Option<String>,
}

impl State {
    /// Whether a later call in a foreground task's batch hasn't started: Claude Code would run
    /// it as soon as the task moved to the background, before what it waits on is done. One
    /// that's foreground work itself runs beside the task and waits on nothing.
    fn batch_waits_on_foreground(&self) -> bool {
        let started: HashSet<&String> = self.foreground.values().flatten().collect();
        self.foreground.values().flatten().any(|tool_id| {
            let Some(position) = self
                .running_tools
                .iter()
                .position(|tool| &tool.id == tool_id)
            else {
                return false;
            };
            let batch = &self.running_tools[position].batch;
            batch.is_some()
                && self.running_tools[position + 1..]
                    .iter()
                    .any(|later| &later.batch == batch && !started.contains(&later.id))
        })
    }

    /// The request to background the foreground work a waiting message needs moved, once
    /// nothing in its batch waits on it.
    fn request_for_waiting_message(&mut self) -> Option<String> {
        if self.waiting_message.is_none()
            || self.foreground.is_empty()
            || self.batch_waits_on_foreground()
        {
            return None;
        }
        Some(background_request(self))
    }

    /// Follows the step a waiting message came in, as a block of the assistant message `step`
    /// comes: the one Claude was writing then, or a later one, whose request took the message
    /// in.
    fn note_step(&mut self, step: Option<&str>) {
        self.turn_runs = true;
        let Some(waiting) = &mut self.waiting_message else {
            return;
        };
        match &waiting.step {
            None => waiting.step = step.map(String::from),
            Some(waits_on) if Some(waits_on.as_str()) != step => self.waiting_message = None,
            Some(_) => {}
        }
    }
}

/// The adapter's lines, to the CLI. A user message that finds foreground work running is
/// followed by the request to move it to the background; one that comes before its step's
/// commands are reported, or even started, has them moved as they are (see [`note_work`]).
fn pass_input(input: impl Read, to_cli: &ToCli, state: &Mutex<State>) {
    let mut input = BufReader::new(input);
    let mut line = Vec::new();
    loop {
        line.clear();
        match input.read_until(b'\n', &mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) => {
                log::error!("reading the adapter's input: {error}");
                break;
            }
        }
        let background = if is_user_message(&line) {
            state
                .lock()
                .ok()
                .and_then(|mut state| message_arrived(&mut state))
        } else {
            None
        };
        if let Err(error) = write_to_cli(to_cli, &line, background.as_deref()) {
            log::error!("writing to the CLI: {error}");
            break;
        }
    }
    // Dropping the CLI's input closes it, which ends the CLI.
    if let Ok(mut to_cli) = to_cli.lock() {
        to_cli.take();
    }
}

fn write_to_cli(to_cli: &ToCli, line: &[u8], request: Option<&str>) -> std::io::Result<()> {
    let mut to_cli = to_cli
        .lock()
        .map_err(|_| std::io::Error::other("the CLI's input lock is poisoned"))?;
    let Some(to_cli) = to_cli.as_mut() else {
        return Ok(());
    };
    to_cli.write_all(line)?;
    if let Some(request) = request {
        to_cli.write_all(request.as_bytes())?;
    }
    to_cli.flush()
}

/// A user message for the CLI: the request to background the foreground work, if any runs
/// and nothing later in its batch waits on it. The message waits on its step until it's taken
/// in, whose commands Claude Code may not have reported yet, or not even started: one that
/// comes while Claude writes would otherwise sit behind the command it writes next. A message
/// that starts a turn waits on nothing.
fn message_arrived(state: &mut State) -> Option<String> {
    if !std::mem::replace(&mut state.turn_runs, true) {
        return None;
    }
    state.waiting_message = Some(WaitingMessage {
        step: state
            .running_tools
            .last()
            .and_then(|tool| tool.batch.clone()),
    });
    state.request_for_waiting_message()
}

/// The request that moves every foreground task to the background (Ctrl-B).
fn background_request(state: &mut State) -> String {
    state.requests_sent += 1;
    let request = json!({
        "type": "control_request",
        "request_id": format!("{REQUEST_PREFIX}{}", state.requests_sent),
        "request": {"subtype": "background_tasks"},
    });
    format!("{request}\n")
}

/// The CLI's lines, to the adapter, noting its foreground work. The answers to the proxy's own
/// requests stay here.
fn pass_output(
    child_output: impl Read,
    mut output: impl Write,
    state: &Mutex<State>,
    to_cli: &ToCli,
) {
    let mut child_output = BufReader::new(child_output);
    let mut removals = RemovalCheck::from_environment();
    let mut line = Vec::new();
    loop {
        line.clear();
        match child_output.read_until(b'\n', &mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) => {
                log::error!("reading the CLI's output: {error}");
                break;
            }
        }
        if let Ok(message) = serde_json::from_slice::<Value>(&line) {
            if is_own_answer(&message) {
                continue;
            }
            if let Some(refusal) = removals.refusal(&message) {
                if let Err(error) = write_to_cli(to_cli, b"", Some(&refusal)) {
                    log::error!("writing to the CLI: {error}");
                }
                continue;
            }
            let background = state
                .lock()
                .ok()
                .and_then(|mut state| note_work(&mut state, &message));
            if let Some(request) = background
                && let Err(error) = write_to_cli(to_cli, b"", Some(&request))
            {
                log::error!("writing to the CLI: {error}");
            }
        }
        if let Err(error) = output.write_all(&line).and_then(|()| output.flush()) {
            log::error!("writing the CLI's output: {error}");
            break;
        }
    }
}

fn is_user_message(line: &[u8]) -> bool {
    serde_json::from_slice::<Value>(line)
        .is_ok_and(|message| message.get("type").and_then(Value::as_str) == Some("user"))
}

fn is_own_answer(message: &Value) -> bool {
    message.get("type").and_then(Value::as_str) == Some("control_response")
        && message
            .pointer("/response/request_id")
            .and_then(Value::as_str)
            .is_some_and(|id| id.starts_with(REQUEST_PREFIX))
}

/// Follows the CLI's tool calls and tasks: started in the foreground, moved to the background,
/// ended, and all of a turn's work ended with its result. Returns the request to background
/// foreground work that a waiting message needs moved.
fn note_work(state: &mut State, message: &Value) -> Option<String> {
    let task_id = || {
        message
            .get("task_id")
            .and_then(Value::as_str)
            .map(String::from)
    };
    match (
        message.get("type").and_then(Value::as_str),
        message.get("subtype").and_then(Value::as_str),
    ) {
        (Some("assistant"), _) if is_main_conversation(message) => {
            // Claude Code sends each of a message's blocks on its own, under the message's id.
            let batch = message
                .pointer("/message/id")
                .and_then(Value::as_str)
                .map(String::from);
            state.note_step(batch.as_deref());
            for id in content_ids(message, "tool_use", "id") {
                if !state.running_tools.iter().any(|tool| tool.id == id) {
                    state.running_tools.push(RunningTool {
                        id,
                        batch: batch.clone(),
                    });
                }
            }
        }
        (Some("user"), _) if is_main_conversation(message) => {
            let returned = content_ids(message, "tool_result", "tool_use_id");
            if returned.is_empty() {
                return None;
            }
            let was_held = state.batch_waits_on_foreground();
            for id in returned {
                state.running_tools.retain(|tool| tool.id != id);
            }
            // The last call waiting on the foreground work returned while it still runs.
            if was_held {
                return state.request_for_waiting_message();
            }
        }
        (Some("system"), Some("task_started")) => {
            if message.get("is_backgrounded").and_then(Value::as_bool) == Some(false)
                && let Some(task_id) = task_id()
            {
                let tool_id = message
                    .get("tool_use_id")
                    .and_then(Value::as_str)
                    .map(String::from);
                state.turn_runs = true;
                state.foreground.insert(task_id, tool_id);
                return state.request_for_waiting_message();
            }
        }
        (Some("system"), Some("task_updated")) => {
            if message
                .pointer("/patch/is_backgrounded")
                .and_then(Value::as_bool)
                == Some(true)
                && let Some(task_id) = task_id()
            {
                state.foreground.remove(&task_id);
            }
        }
        (Some("system"), Some("task_notification")) => {
            if let Some(task_id) = task_id() {
                state.foreground.remove(&task_id);
            }
        }
        // Nothing runs in the foreground past its turn.
        (Some("result"), _) => {
            state.foreground.clear();
            state.running_tools.clear();
            state.turn_runs = false;
            state.waiting_message = None;
        }
        _ => {}
    }
    None
}

/// Whether a message is the main conversation's, not a subagent's.
fn is_main_conversation(message: &Value) -> bool {
    message.get("parent_tool_use_id").is_none_or(Value::is_null)
}

/// The `field` of each content block of `kind` in a message.
fn content_ids(message: &Value, kind: &str, field: &str) -> Vec<String> {
    message
        .pointer("/message/content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some(kind))
        .filter_map(|block| block.get(field).and_then(Value::as_str))
        .map(String::from)
        .collect()
}

#[cfg(test)]
mod tests;
