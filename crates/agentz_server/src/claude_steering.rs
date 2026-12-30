//! Steering Claude Agent without waiting for the command it runs. Claude Code takes a message
//! sent into a turn only once the tool call it waits on returns. Claude Code 2.1.337 moved a
//! running command to the background for it ("so that a message that arrived while it was
//! running can reach you"), and 2.1.341 no longer does, so a steer or a task's result waited
//! minutes behind a build. Claude Code still backgrounds its foreground work on request
//! (Ctrl-B, the Agent SDK's `backgroundTasks`, the `background_tasks` control request), but
//! Claude Agent's ACP adapter never asks. It runs the CLI that `CLAUDE_CODE_EXECUTABLE`
//! names, so agentZ names itself: `agentz-server` with [`REAL_CLI_VARIABLE`] set passes the
//! lines between the adapter and the real CLI, and while a user message waits in a turn, it asks
//! the CLI to move the calls that hold it to the background. The work goes on, and the turn
//! takes the message in at once. [`turn`] follows the turn and says what to ask for. Lines pass
//! unchanged but for a message Claude Code would keep past the step it came in
//! ([`turn::Turn::message_arrives`]).

mod turn;

use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};

use agentz_protocol::agents::AgentCommand;
use anyhow::{Context as _, Result};
use serde_json::Value;

use turn::{Answer, Turn};

pub(crate) mod permissions;

use permissions::RemovalCheck;

/// Set on Claude Agent's process to the Claude Code it would run: `agentz-server` started with
/// it runs as the steering proxy in front of that CLI.
pub const REAL_CLI_VARIABLE: &str = "AGENTZ_CLAUDE_CLI";

/// The variable by which Claude Agent's adapter runs another Claude Code.
pub const EXECUTABLE_VARIABLE: &str = "CLAUDE_CODE_EXECUTABLE";

/// How long after the CLI said it moved nothing it's asked again, as t3code does.
const RETRY_INTERVAL: Duration = Duration::from_secs(1);

/// How long a message waits for the calls queued behind the one that runs. Past it, the running
/// one moves though a later one may need what it does: Claude hears that it was moved, and the
/// user isn't left waiting on a build they can't see the reason for.
const HOLD_LIMIT: Duration = Duration::from_secs(15);

/// Makes Claude Agent run its Claude Code through this binary's proxy: the CLI beside the
/// adapter, as it ships, or the one the account's environment names.
pub(crate) fn steer_through_proxy(command: &mut AgentCommand) {
    let Some(real_cli) = real_cli(command, cfg!(windows)) else {
        return;
    };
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

/// The Claude Code the adapter would run, as its `claude-cli.ts` finds it: the one named in its
/// environment, or the one beside it, which is `claude.exe` on Windows.
fn real_cli(command: &AgentCommand, windows: bool) -> Option<PathBuf> {
    let real_cli = match command.env.get(EXECUTABLE_VARIABLE) {
        Some(named) if windows && is_batch_file(Path::new(named)) => {
            // The adapter refuses any other batch file and says so, which it must go on doing.
            let cli = cli_behind_npm_shim(Path::new(named));
            if cli.is_none() {
                log::warn!("no Claude Code to steer behind {named}");
            }
            return cli;
        }
        Some(named) => PathBuf::from(named),
        None => command
            .path
            .parent()?
            .join(if windows { "claude.exe" } else { "claude" }),
    };
    if !real_cli.is_file() {
        log::warn!(
            "Claude Agent's Claude Code isn't at {}; it steers without the proxy",
            real_cli.display()
        );
        return None;
    }
    Some(real_cli)
}

fn is_batch_file(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("cmd") || extension.eq_ignore_ascii_case("bat")
    })
}

/// The `claude.exe` npm's `claude.cmd` runs: in the `node_modules` beside a global shim, or
/// around a project's `node_modules/.bin`. npm leaves a line of text there when Claude Code's
/// install step was skipped, so it has to be a program.
fn cli_behind_npm_shim(shim: &Path) -> Option<PathBuf> {
    if !shim.file_name()?.eq_ignore_ascii_case("claude.cmd") {
        return None;
    }
    let folder = shim.parent()?;
    ["node_modules", ".."].into_iter().find_map(|modules| {
        let cli = folder
            .join(modules)
            .join("@anthropic-ai/claude-code/bin/claude.exe");
        let mut header = [0; 2];
        std::fs::File::open(&cli)
            .and_then(|mut file| file.read_exact(&mut header))
            .ok()?;
        (&header == b"MZ").then_some(cli)
    })
}

/// Runs the real CLI with this process's arguments, between this process's stdin and stdout,
/// and exits with its exit code.
pub fn run(real_cli: OsString) -> Result<()> {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    let code = proxy(
        &real_cli,
        &arguments,
        std::io::stdin(),
        std::io::stdout(),
        HOLD_LIMIT,
    )?;
    std::process::exit(code);
}

/// Runs `real_cli` with `arguments`, passing `input` to it and its output to `output`, and
/// returns its exit code. A message waits `hold_limit` for calls that may need the running one.
fn proxy(
    real_cli: &OsString,
    arguments: &[OsString],
    input: impl Read + Send + 'static,
    output: impl Write + Send + 'static,
    hold_limit: Duration,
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
    let turn = Arc::new(Mutex::new(Turn::default()));
    let (asks, to_ask) = mpsc::channel();

    let output_thread = std::thread::spawn({
        let turn = turn.clone();
        let asks = asks.clone();
        move || pass_output(child_output, output, &turn, &asks)
    });
    // It ends with the CLI's output and the adapter's input.
    std::thread::spawn({
        let turn = turn.clone();
        let to_cli = to_cli.clone();
        move || ask(&to_ask, &turn, &to_cli, hold_limit)
    });
    // It ends with the adapter's input, or the CLI's.
    std::thread::spawn(move || pass_input(input, &to_cli, &turn, &asks));

    if let Err(error) = output_thread
        .join()
        .map_err(|_| anyhow::anyhow!("panicked"))
    {
        log::error!("passing the CLI's output: {error}");
    }
    let status = child.wait().context("waiting for the CLI")?;
    Ok(status.code().unwrap_or(1))
}

/// The CLI's input: the adapter's lines, and the proxy's requests. The input thread closes it as
/// the adapter's input ends.
type ToCli = Arc<Mutex<Option<ChildStdin>>>;

/// What the CLI's output calls for: requests or a refusal ([`RemovalCheck`]) to send it, or
/// asking again in a second for what it said it couldn't move. A message it got calls for asking
/// once it has waited long enough. A thread of its own sends them,
/// since the CLI may stop reading while its output isn't read.
enum Ask {
    Now(String),
    InASecond,
    OnceWaitedLong { sent_by: Instant },
}

/// The adapter's lines, to the CLI. A user message that comes into a turn is followed by the
/// requests to move the calls it waits on to the background.
fn pass_input(input: impl Read, to_cli: &ToCli, turn: &Mutex<Turn>, asks: &mpsc::Sender<Ask>) {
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
        let message = user_message(&line);
        let is_message = message.is_some();
        // It counts as waiting from before the CLI has it, so the CLI's word that it took it in
        // is never missed, and moves work only from after.
        if let Some(mut message) = message
            && lock(turn).message_arrives(&mut message)
        {
            line = format!("{message}\n").into_bytes();
        }
        let mut written = write_to_cli(to_cli, &line);
        if is_message && written.is_ok() {
            let requests = lock(turn).message_sent();
            written = write_requests(to_cli, requests);
            let sent_by = Instant::now();
            if asks.send(Ask::OnceWaitedLong { sent_by }).is_err() {
                log::error!("the thread writing to the CLI ended");
            }
        }
        if let Err(error) = written {
            log::error!("writing to the CLI: {error}");
            break;
        }
    }
    // Dropping the CLI's input closes it, which ends the CLI.
    if let Ok(mut to_cli) = to_cli.lock() {
        to_cli.take();
    }
}

fn user_message(line: &[u8]) -> Option<Value> {
    serde_json::from_slice::<Value>(line)
        .ok()
        .filter(|message| message.get("type").and_then(Value::as_str) == Some("user"))
}

fn write_to_cli(to_cli: &ToCli, lines: &[u8]) -> std::io::Result<()> {
    let mut to_cli = to_cli
        .lock()
        .map_err(|_| std::io::Error::other("the CLI's input lock is poisoned"))?;
    let Some(to_cli) = to_cli.as_mut() else {
        return Ok(());
    };
    to_cli.write_all(lines)?;
    to_cli.flush()
}

fn write_requests(to_cli: &ToCli, requests: Option<String>) -> std::io::Result<()> {
    match requests {
        Some(requests) => write_to_cli(to_cli, requests.as_bytes()),
        None => Ok(()),
    }
}

/// The CLI's lines, to the adapter, following its turn. The answers to the proxy's own requests
/// stay here, and so do the deletes it refuses.
fn pass_output(
    child_output: impl Read,
    mut output: impl Write,
    turn: &Mutex<Turn>,
    asks: &mpsc::Sender<Ask>,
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
            let refusal = removals.refusal(&message);
            let refused = refusal.is_some();
            let (answer, requests) = {
                let mut turn = lock(turn);
                match turn.answered(&message) {
                    Answer::NotOurs => (Answer::NotOurs, turn.follow(&message)),
                    answer => (answer, None),
                }
            };
            let ask = match answer {
                Answer::AskAgain => Some(Ask::InASecond),
                Answer::NotOurs | Answer::Settled => requests.map(Ask::Now),
            };
            for ask in ask.into_iter().chain(refusal.map(Ask::Now)) {
                if asks.send(ask).is_err() {
                    log::error!("the thread writing to the CLI ended");
                }
            }
            if refused || answer != Answer::NotOurs {
                continue;
            }
        }
        if let Err(error) = output.write_all(&line).and_then(|()| output.flush()) {
            log::error!("writing the CLI's output: {error}");
            break;
        }
    }
}

/// Sends the CLI the proxy's requests, and those it moved nothing for again a second later, for
/// as long as a message waits: it answers so of a command it has started but not registered yet
/// as work it can move. A message that waited `hold_limit` has the calls held till then asked for.
fn ask(asks: &mpsc::Receiver<Ask>, turn: &Mutex<Turn>, to_cli: &ToCli, hold_limit: Duration) {
    let mut again_at: Option<Instant> = None;
    // When each message was sent, the oldest first.
    let mut held: VecDeque<Instant> = VecDeque::new();
    loop {
        let held_until = held.front().map(|sent_by| *sent_by + hold_limit);
        let ask = match again_at.into_iter().chain(held_until).min() {
            Some(at) => asks.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => asks
                .recv()
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
        };
        let requests = match ask {
            Ok(Ask::Now(requests)) => Some(requests),
            Ok(Ask::InASecond) => {
                again_at.get_or_insert_with(|| Instant::now() + RETRY_INTERVAL);
                None
            }
            Ok(Ask::OnceWaitedLong { sent_by }) => {
                held.push_back(sent_by);
                None
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let now = Instant::now();
                if held_until.is_some_and(|at| at <= now)
                    && let Some(sent_by) = held.pop_front()
                {
                    lock(turn).stop_holding(sent_by)
                } else if again_at.is_some_and(|at| at <= now) {
                    again_at = None;
                    lock(turn).ask_again()
                } else {
                    None
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        if let Err(error) = write_requests(to_cli, requests) {
            log::error!("writing to the CLI: {error}");
        }
    }
}

fn lock(turn: &Mutex<Turn>) -> MutexGuard<'_, Turn> {
    // What's known of the turn stays usable, so a panic in the other thread mustn't end steering.
    turn.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests;
