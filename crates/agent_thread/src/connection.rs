//! Connecting to the agent: starting its process, its transport, and `initialize`, with ACP v2
//! asked first and v1 as the fallback, as Zed's `AcpConnection` does.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::schema as acp;
use anyhow::{Context as _, Result, anyhow};
use futures::SinkExt as _;
use futures::channel::mpsc;
use registry::AgentCommand;
use serde_json::Value;
use tokio::task::JoinSet;

use crate::acp_v2::Translator;
use crate::client_handlers::{client_connection, stderr_reporter};
use crate::logins::query_auth_status;
use crate::wire::Wire;
use crate::{
    AgentProcess, Connected, McpHost, MessageKind, MessageSender, ProcessGuard, TerminalHost,
    error_message,
};

/// Spawns the agent and wires up and initializes the ACP connection. The agent's process and
/// transport run in `agent_tasks`, and report through `sender`. With `acp_v2`, the agent is
/// asked for ACP v2, and one that refuses it is started again on v1, as Zed's `AcpConnection`
/// does; otherwise it's asked for v1 only. With `prompt_suggestions`, agentZ says it takes the
/// agent's predicted next prompts.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn connect(
    command: AgentCommand,
    cwd: PathBuf,
    sender: MessageSender,
    terminal_host: Option<TerminalHost>,
    mcp_host: Option<McpHost>,
    agent_tasks: &mut JoinSet<()>,
    acp_v2: bool,
    prompt_suggestions: bool,
) -> Result<Connected> {
    if !acp_v2 {
        return connect_with(
            &command,
            &cwd,
            &sender,
            terminal_host,
            mcp_host,
            agent_tasks,
            Translator::v1(),
            Arc::new(AtomicBool::new(true)),
            prompt_suggestions,
        )
        .await?
        .context("the agent refused ACP v1");
    }
    let reports_exit = Arc::new(AtomicBool::new(true));
    let asked = connect_with(
        &command,
        &cwd,
        &sender,
        terminal_host.clone(),
        mcp_host.clone(),
        agent_tasks,
        Translator::asking(),
        reports_exit.clone(),
        prompt_suggestions,
    )
    .await?;
    if let Some(connected) = asked {
        return Ok(connected);
    }
    log::info!(
        "{} refused ACP v2; starting it again on v1",
        command.path.display()
    );
    // The first process isn't the thread's agent: its end isn't the agent's.
    reports_exit.store(false, Ordering::SeqCst);
    agent_tasks.abort_all();
    while agent_tasks.join_next().await.is_some() {}
    connect_with(
        &command,
        &cwd,
        &sender,
        terminal_host,
        mcp_host,
        agent_tasks,
        Translator::v1(),
        Arc::new(AtomicBool::new(true)),
        prompt_suggestions,
    )
    .await?
    .context("the agent refused ACP v1")
}

/// [`connect`] with one process, or `None` when the agent refused v2 with `-32022` or gave a
/// v2 reply that couldn't be read.
#[allow(clippy::too_many_arguments)]
async fn connect_with(
    command: &AgentCommand,
    cwd: &Path,
    sender: &MessageSender,
    terminal_host: Option<TerminalHost>,
    mcp_host: Option<McpHost>,
    agent_tasks: &mut JoinSet<()>,
    translator: Translator,
    reports_exit: Arc<AtomicBool>,
    prompt_suggestions: bool,
) -> Result<Option<Connected>> {
    // Stopped by `ProcessGuard` rather than on drop, so a handed-off agent can outlive this
    // process. In a group of its own, so what it starts stops with it.
    let mut process_command = tokio::process::Command::new(&command.path);
    for variable in &command.env_remove {
        process_command.env_remove(variable);
    }
    process_command.args(&command.args).envs(&command.env);
    #[cfg(unix)]
    let mark = crate::left_running::new_mark();
    #[cfg(unix)]
    process_command
        .process_group(0)
        .env(agentz_protocol::agents::LAUNCH_VARIABLE, &mark);
    let mut child = process_command
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| {
            // The system says "No such file or directory" of the program then too.
            if cwd.is_dir() {
                format!("starting {}", command.path.display())
            } else {
                format!("the folder {} is gone", cwd.display())
            }
        })?;
    let pid = child.id().context("the agent exited at once")?;
    #[cfg(windows)]
    let job = util::process::JobObject::new()
        .and_then(|job| {
            job.assign_process(pid)?;
            Ok(job)
        })
        .map_err(|error| {
            log::error!("failed to assign the agent (pid {pid}) to a job object: {error:#}");
        })
        .ok()
        .map(Arc::new);
    let process = AgentProcess {
        pid,
        armed: Arc::new(AtomicBool::new(true)),
        #[cfg(unix)]
        mark: Some(mark),
        #[cfg(windows)]
        job,
    };
    let guard = ProcessGuard(process.clone());
    let stdin = child.stdin.take().context("agent has no stdin")?;
    let stdout = child.stdout.take().context("agent has no stdout")?;
    let stderr = child.stderr.take().context("agent has no stderr")?;
    agent_tasks.spawn({
        let sender = sender.clone();
        async move {
            let message = match child.wait().await {
                Ok(status) => format!("The agent exited ({status})."),
                Err(error) => format!("The agent stopped: {error}"),
            };
            guard.exited();
            if reports_exit.load(Ordering::SeqCst) {
                sender.send(MessageKind::Exited(message)).ok();
            }
        }
    });

    let (incoming, incoming_lines) = mpsc::unbounded();
    let (outgoing_lines, outgoing) = mpsc::unbounded();
    let runtime = tokio::runtime::Handle::current();
    #[cfg(unix)]
    let (stdin, stdout, stderr) = (
        crate::wire::OutputPipe::from_fd(stdin.into_owned_fd()?)?,
        crate::wire::InputPipe::from_fd(stdout.into_owned_fd()?)?,
        crate::wire::InputPipe::from_fd(stderr.into_owned_fd()?)?,
    );
    #[cfg(windows)]
    let (stdin, stdout, stderr) = (
        crate::wire::OutputPipe::from_stdio(stdin),
        crate::wire::InputPipe::from_stdio(stdout),
        crate::wire::InputPipe::from_stdio(stderr),
    );
    let mut wire = Wire::new(
        &runtime,
        stdin,
        stdout,
        stderr,
        (Vec::new(), Vec::new()),
        incoming,
        outgoing,
        stderr_reporter(sender.clone()),
        None,
        translator,
    )?;
    wire.resume(&runtime);

    let supports_terminals = terminal_host.is_some();
    let transport = transport(outgoing_lines, incoming_lines);
    let (connection_future, connection) =
        client_connection(transport, sender.clone(), terminal_host, mcp_host);
    agent_tasks.spawn(connection_future);
    let connection = connection
        .await
        .map_err(|_| anyhow!("the agent closed the connection before it was ready"))?;

    let version = env!("CARGO_PKG_VERSION");
    let initialize = connection
        .send_request(
            acp::InitializeRequest::new(ProtocolVersion::V1)
                .client_capabilities(client_capabilities(supports_terminals, prompt_suggestions))
                .client_info(acp::Implementation::new("agentZ", version)),
        )
        .block_task();
    let initialize_response = match initialize.await {
        Ok(response) => response,
        Err(error) if refuses_v2(&error) || is_invalid_v2_initialize(&error) => return Ok(None),
        Err(error) => {
            return Err(anyhow!(error_message(&error))).context("initializing the agent");
        }
    };
    anyhow::ensure!(
        initialize_response.protocol_version >= ProtocolVersion::V1,
        "the agent speaks an unsupported ACP version"
    );
    let auth_status = if initialize_response.agent_capabilities.auth.status.is_some() {
        query_auth_status(&connection, sender, agent_tasks).await
    } else {
        None
    };
    Ok(Some(Connected {
        connection,
        capabilities: initialize_response.agent_capabilities,
        auth_status,
        auth_methods: initialize_response.auth_methods,
        agent_info: initialize_response.agent_info,
        wire,
        process,
    }))
}

/// Whether the agent refused ACP v2 and takes v1 (Zed's `v1_only_mismatch`).
fn refuses_v2(error: &agent_client_protocol::Error) -> bool {
    if i32::from(error.code) != crate::acp_v2::UNSUPPORTED_VERSION {
        return false;
    }
    let Some(data) = error.data.as_ref() else {
        return false;
    };
    let Some(supported) = data.get("supported").and_then(Value::as_array) else {
        return false;
    };
    data.get("requested").and_then(Value::as_u64) == Some(2)
        && supported
            .iter()
            .all(|value| value.as_u64().is_some_and(|version| version > 0))
        && supported.iter().any(|value| value.as_u64() == Some(1))
        && !supported.iter().any(|value| value.as_u64() == Some(2))
}

/// Whether the agent's reply to a v2 `initialize` couldn't be read as v2, so it's started again
/// on v1 ([`crate::acp_v2::INVALID_V2_INITIALIZE`]).
fn is_invalid_v2_initialize(error: &agent_client_protocol::Error) -> bool {
    error
        .data
        .as_ref()
        .and_then(|data| data.get(crate::acp_v2::INVALID_V2_INITIALIZE))
        .is_some()
}

/// What agentZ supports, as Zed's `client_capabilities_for_agent` says it. Prompt suggestions
/// are the user's choice (Settings › General › Experimental), as t3code's Labs switch: an agent
/// that predicts the next prompt spends a request of the user's plan on each.
pub(crate) fn client_capabilities(
    supports_terminals: bool,
    prompt_suggestions: bool,
) -> acp::ClientCapabilities {
    let mut session = acp::ClientSessionCapabilities::new()
        .config_options(
            acp::SessionConfigOptionsCapabilities::new()
                .boolean(acp::BooleanConfigOptionCapabilities::new()),
        )
        .notices(acp::NoticeCapabilities::new())
        .compaction(acp::CompactionCapabilities::new())
        .cursors(acp::SessionCursorsCapabilities::new())
        .rewind(acp::SessionRewindCapabilities::new());
    if prompt_suggestions {
        session = session.prompt_suggestions(acp::PromptSuggestionsCapabilities::new());
    }
    acp::ClientCapabilities::new()
        .terminal(supports_terminals)
        // The server runs terminal logins itself (`TerminalKey::Login`). Agents offer them
        // only to clients that say so: Claude Agent offers no login at all otherwise. The
        // `_meta` flag below is the older form, as Zed sends it. `gateway` asks for the
        // methods that log in through an LLM gateway (Claude Agent, Codex), which take a
        // base URL and headers in `authenticate`'s `_meta`.
        .auth(
            acp::AuthCapabilities::new()
                .terminal(true)
                .meta(acp::Meta::from_iter([("gateway".to_string(), true.into())])),
        )
        // Notices and compaction updates, which Zed shows behind its ACP beta setting.
        .session(session)
        .elicitation(
            acp::ElicitationCapabilities::new()
                .form(acp::ElicitationFormCapabilities::new())
                .url(acp::ElicitationUrlCapabilities::new()),
        )
        // ACP's subagent sessions: an agent runs each of its subagents in a session of its own.
        .subagents(acp::SubagentCapabilities::new())
        // Plans by id (`plan_update` and `plan_removed`), as Zed takes them.
        .plan(acp::PlanCapabilities::new())
        // `terminal_output` has Claude Agent stream a command's output and exit code as it
        // runs (`_meta.terminal_output` and `terminal_exit` on its updates), as Zed asks.
        .meta(acp::Meta::from_iter([
            ("terminal-auth".to_string(), true.into()),
            ("terminal_output".to_string(), true.into()),
        ]))
}

pub(crate) type Transport = agent_client_protocol::Lines<
    futures::sink::SinkMapErr<mpsc::UnboundedSender<String>, fn(mpsc::SendError) -> std::io::Error>,
    mpsc::UnboundedReceiver<std::io::Result<String>>,
>;

/// Lines over the channels the wire passes them through.
pub(crate) fn transport(
    outgoing: mpsc::UnboundedSender<String>,
    incoming: mpsc::UnboundedReceiver<std::io::Result<String>>,
) -> Transport {
    let to_io_error: fn(mpsc::SendError) -> std::io::Error = std::io::Error::other;
    agent_client_protocol::Lines::new(outgoing.sink_map_err(to_io_error), incoming)
}
