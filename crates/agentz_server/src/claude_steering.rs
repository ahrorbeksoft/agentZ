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
//! goes on, and the turn takes the message in at once.

use std::collections::HashSet;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use agentz_protocol::agents::AgentCommand;
use anyhow::{Context as _, Result};
use serde_json::{Value, json};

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
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .with_context(|| format!("starting {}", real_cli.to_string_lossy()))?;
    let child_input = child.stdin.take().context("the CLI's stdin")?;
    let child_output = child.stdout.take().context("the CLI's stdout")?;
    let state = Arc::new(Mutex::new(State::default()));

    let output_thread = std::thread::spawn({
        let state = state.clone();
        move || pass_output(child_output, output, &state)
    });
    // It ends with the adapter's input, or the CLI's.
    std::thread::spawn(move || pass_input(input, child_input, &state));

    if let Err(error) = output_thread
        .join()
        .map_err(|_| anyhow::anyhow!("panicked"))
    {
        log::error!("passing the CLI's output: {error}");
    }
    let status = child.wait().context("waiting for the CLI")?;
    Ok(status.code().unwrap_or(1))
}

/// What the proxy knows of the CLI's turn: its foreground work, and the requests it sent.
#[derive(Default)]
struct State {
    /// The tasks running in the foreground (Claude Code's `task_started` with
    /// `is_backgrounded: false`): commands and subagents the turn waits on.
    foreground: HashSet<String>,
    requests_sent: u64,
}

/// The adapter's lines, to the CLI. A user message that finds foreground work running is
/// followed by the request to move it to the background.
fn pass_input(input: impl Read, mut to_cli: std::process::ChildStdin, state: &Mutex<State>) {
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
        let background = is_user_message(&line)
            .then(|| background_request(state))
            .flatten();
        let mut written = to_cli.write_all(&line);
        if let Some(request) = background {
            written = written.and_then(|()| to_cli.write_all(request.as_bytes()));
        }
        if let Err(error) = written.and_then(|()| to_cli.flush()) {
            log::error!("writing to the CLI: {error}");
            break;
        }
    }
    // Dropping `to_cli` closes the CLI's input, which ends it.
}

/// The request that moves every foreground task to the background (Ctrl-B), if any runs.
fn background_request(state: &Mutex<State>) -> Option<String> {
    let mut state = state.lock().ok()?;
    if state.foreground.is_empty() {
        return None;
    }
    state.requests_sent += 1;
    let request = json!({
        "type": "control_request",
        "request_id": format!("{REQUEST_PREFIX}{}", state.requests_sent),
        "request": {"subtype": "background_tasks"},
    });
    Some(format!("{request}\n"))
}

/// The CLI's lines, to the adapter, noting its foreground work. The answers to the proxy's own
/// requests stay here.
fn pass_output(child_output: impl Read, mut output: impl Write, state: &Mutex<State>) {
    let mut child_output = BufReader::new(child_output);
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
            if let Ok(mut state) = state.lock() {
                note_work(&mut state, &message);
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

/// Follows the CLI's tasks: started in the foreground, moved to the background, ended, and
/// all of a turn's foreground work ended with its result.
fn note_work(state: &mut State, message: &Value) {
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
        (Some("system"), Some("task_started")) => {
            if message.get("is_backgrounded").and_then(Value::as_bool) == Some(false)
                && let Some(task_id) = task_id()
            {
                state.foreground.insert(task_id);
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
        (Some("result"), _) => state.foreground.clear(),
        _ => {}
    }
}

#[cfg(test)]
mod tests;
