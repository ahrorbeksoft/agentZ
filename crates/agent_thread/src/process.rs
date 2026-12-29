//! Starting, restarting and stopping the agent's process: the thread's constructors, the
//! connection made in the background, and what's left once the agent stops (its stderr, its
//! failure). Apart from the conversation, which outlives any one process.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{
    ConnectionStatus, FailedMessage, FailedTurn, TurnOutcome, login_code,
};
use futures::FutureExt as _;
use futures::future::BoxFuture;
use gpui_shared_string::SharedString;
use projects::TurnFailure;
use registry::{AgentCommand, CommandFuture};
use tokio::task::JoinSet;

use crate::connection::connect;
use crate::logins::login_links;
use crate::{
    AgentThread, CLOSE_SESSION_TIMEOUT, McpHost, MessageKind, STDERR_LINES_KEPT, TerminalHost,
    ThreadInbox, error_message, next_generation,
};

impl AgentThread {
    /// Starts the agent and an ACP session in `cwd`. With `previous_session`, the earlier
    /// conversation is loaded (or at least resumed) when the agent supports it. Prompts sent
    /// before the session is ready are queued. With `acp_v2`, the agent is asked for ACP v2
    /// first; with `prompt_suggestions`, for its predicted next prompts.
    ///
    /// Pass what arrives on the returned inbox to [`Self::handle`], and drain
    /// [`Self::take_events`] after each call.
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        runtime: tokio::runtime::Handle,
        agent_name: SharedString,
        command: CommandFuture,
        cwd: PathBuf,
        previous_session: Option<acp::SessionId>,
        terminal_host: Option<TerminalHost>,
        mcp_host: Option<McpHost>,
        acp_v2: bool,
        prompt_suggestions: bool,
    ) -> (Self, ThreadInbox) {
        let (mut this, inbox) =
            Self::new(Some(runtime), agent_name, ConnectionStatus::Connecting, cwd);
        this.previous_session = previous_session;
        this.terminal_host = terminal_host;
        this.mcp_host = mcp_host;
        this.acp_v2 = acp_v2;
        this.prompt_suggestions = prompt_suggestions;
        this.connect_agent(command);
        (this, inbox)
    }

    /// Starts the agent only to log in or out of it, as from its settings. No session is opened,
    /// so the agent starts in a scratch directory.
    pub fn start_for_login_session(
        runtime: tokio::runtime::Handle,
        agent_name: SharedString,
        command: CommandFuture,
        acp_v2: bool,
    ) -> (Self, ThreadInbox) {
        let (mut this, inbox) = Self::new(
            Some(runtime),
            agent_name,
            ConnectionStatus::Connecting,
            std::env::temp_dir(),
        );
        this.opens_session = false;
        this.acp_v2 = acp_v2;
        this.connect_agent(command);
        (this, inbox)
    }

    /// A thread that cannot start, e.g. because its agent is not installed.
    pub fn failed(agent_name: SharedString, error: impl Into<SharedString>) -> Self {
        let (this, _) = Self::new(
            None,
            agent_name,
            ConnectionStatus::Failed(error.into()),
            PathBuf::new(),
        );
        this
    }

    /// A thread whose agent can't start until its folder is made again: it shows the
    /// conversation restored into it, and takes no messages itself.
    pub fn without_agent(agent_name: SharedString, cwd: PathBuf) -> Self {
        let (this, _) = Self::new(None, agent_name, ConnectionStatus::Ready, cwd);
        this
    }

    /// A thread whose agent agentZ won't start, for `reason`: it shows the conversation
    /// restored into it, and takes no messages.
    pub fn read_only(agent_name: SharedString, cwd: PathBuf, reason: String) -> Self {
        let (this, _) = Self::new(
            None,
            agent_name,
            ConnectionStatus::Failed(reason.into()),
            cwd,
        );
        this
    }

    fn connect_agent(&mut self, command: CommandFuture) {
        let cwd = self.view.state.cwd.clone();
        let sender = self.sender();
        let terminal_host = self.terminal_host.clone();
        let mcp_host = self.mcp_host.clone();
        let acp_v2 = self.acp_v2;
        let prompt_suggestions = self.prompt_suggestions;
        self.spawn_task(async move {
            // The agent's own tasks, which stop the agent when dropped.
            let mut agent_tasks = JoinSet::new();
            let result = async {
                let command = command.await?;
                let connected = connect(
                    command.clone(),
                    cwd,
                    sender.clone(),
                    terminal_host,
                    mcp_host,
                    &mut agent_tasks,
                    acp_v2,
                    prompt_suggestions,
                )
                .await?;
                anyhow::Ok((command, connected))
            }
            .await;
            let connected = result.is_ok();
            sender.send(MessageKind::Connected(result)).ok();
            if connected {
                while agent_tasks.join_next().await.is_some() {}
            }
        });
    }

    /// Zed's "Reload Agent": restarts the agent and reopens the session. The thread keeps its
    /// conversation, unless it was still replaying in, when it comes again. A message that waits
    /// for the agent goes to the new one.
    pub fn reload(&mut self) {
        self.restart_with(|command| command, None);
    }

    /// The command the agent runs, its whole environment included, the account's key or token
    /// too: for the server alone, never for a client.
    pub fn command(&self) -> Option<&AgentCommand> {
        self.command.as_ref()
    }

    /// Restarts the agent with its command as `change` leaves it, as [`Self::reload`] does,
    /// then logs in with `log_in_with` if given: for a login the agent reads from its
    /// environment, which only a new process takes. False when it has none to change, as it
    /// couldn't start or is still starting: the owner works it out again ([`Self::restart_on`]).
    pub fn restart_with(
        &mut self,
        change: impl FnOnce(AgentCommand) -> AgentCommand,
        log_in_with: Option<acp::AuthMethodId>,
    ) -> bool {
        let Some(command) = self.command.clone().map(change) else {
            return false;
        };
        // Kept from now on, so the next start has it too when this one fails or is cut short: a
        // message sent then would go without the account's Network exit. A login is only tried.
        if log_in_with.is_none() {
            self.command = Some(command.clone());
        }
        self.restart(futures::future::ready(Ok(command)).boxed(), log_in_with);
        true
    }

    /// [`Self::reload`] with a command its owner works out again, for a thread that has none to
    /// start again with: its agent couldn't start, or is still starting ([`Self::can_reload`]).
    pub fn restart_on(&mut self, command: CommandFuture) {
        if !self.has_no_agent() {
            self.restart(command, None);
        }
    }

    fn restart(&mut self, command: CommandFuture, log_in_with: Option<acp::AuthMethodId>) {
        // The new agent waits for the old one to close the session it will load.
        let stopping = self.stop_agent();
        self.generation = next_generation();
        self.return_handoff();
        // What a loading session replayed comes again. Without one, or when the agent asked for
        // a login before it opened, there's nothing but messages that didn't go.
        if self.awaits_history() && self.view.state.status != ConnectionStatus::AuthRequired {
            self.forget_replayed();
        }
        self.cancel_permission_requests();
        self.cancel_elicitations(|_| true);
        self.end_agents_work();
        self.return_held_messages();
        // What the old agent printed isn't why the new one would fail.
        self.stderr_lines.clear();
        self.view.state.auth_error = None;
        self.view.state.auth_description = None;
        self.view.state.auth_status = None;
        self.view.state.logged_in = None;
        self.view.state.authenticating = None;
        self.view.state.auth_links.clear();
        self.view.state.auth_code = None;
        self.view.state.login_page = None;
        self.checked_logged_in = None;
        self.pending_auth_status = None;
        self.auth_status_updated = false;
        // The restarted agent is asked again, as Zed's reload starts the thread view over: the
        // error was the old one's, and may not hold any more (a limit that has reset). A message
        // that failed keeps its Retry.
        self.view.state.turn_error = None;
        self.view.state.verification_url = None;
        self.view.state.status = ConnectionStatus::Connecting;
        self.authenticate_once_connected = log_in_with;
        self.logout_once_connected = false;
        self.waits_for_login = false;
        // A message that waits for the agent goes on waiting, for the new one: its turn goes on,
        // unless it's to fail as the agent asks for a login. A turn the agent was in is over.
        if self.waiting_prompt.is_none() || self.turn_failure.is_some() {
            if self.is_working() && self.turn_failure.is_none() {
                self.turn_outcome = TurnOutcome::Stopped;
            }
            self.set_working(false);
        } else {
            self.turn_waits_for_session = true;
        }
        self.connect_agent(
            async move {
                stopping.await;
                command.await
            }
            .boxed(),
        );
    }

    /// Takes the agent out of the thread. The future it returns closes the agent's session
    /// first when it can (see [`Self::close_session`]), then stops the agent.
    pub(crate) fn stop_agent(&mut self) -> BoxFuture<'static, ()> {
        let closing = self.close_session();
        // Dropping these stops the agent process along with its connection.
        let running = (
            std::mem::take(&mut self.tasks),
            self.wire.take(),
            self.adopted_process.take(),
        );
        self.forget_interrupted_session();
        self.forget_prompt_in_flight();
        self.process = None;
        self.pausing = None;
        self.connection = None;
        self.session = None;
        self.choices_run = None;
        self.end_subagents();
        async move {
            if let Some(closing) = closing {
                closing.await;
            }
            drop(running);
        }
        .boxed()
    }

    /// Forgets the open session, closing it while the agent keeps running.
    pub(crate) fn drop_session(&mut self) {
        if let Some(closing) = self.close_session() {
            self.spawn_task(closing);
        }
        self.session = None;
        self.choices_run = None;
        // They belong to the session.
        self.end_subagents();
    }

    /// Whether the open session can be closed: the agent supports it and still runs here (it
    /// didn't exit or go to another server), and the connection isn't paused, which would hold
    /// the request back.
    pub(crate) fn can_close_session(&self) -> bool {
        let Some(process) = self.running_process() else {
            return false;
        };
        self.session.is_some()
            && self
                .view
                .state
                .capabilities
                .session_capabilities
                .close
                .is_some()
            && process.armed.load(Ordering::SeqCst)
            && !self.is_paused()
    }

    /// Asks the agent to close the open session, so it stops its work on it and frees it, as
    /// Zed does when a thread goes away. Resolves once the agent answers, or gives up.
    fn close_session(&self) -> Option<BoxFuture<'static, ()>> {
        if !self.can_close_session() {
            return None;
        }
        let session = self.session.as_ref()?;
        let reply = session
            .connection
            .send_request(acp::CloseSessionRequest::new(session.session_id.clone()))
            .block_task();
        Some(
            async move {
                match tokio::time::timeout(CLOSE_SESSION_TIMEOUT, reply).await {
                    Ok(Ok(_)) => {}
                    // A session the agent no longer has is closed already, as Zed takes it.
                    Ok(Err(error))
                        if error.code == agent_client_protocol::ErrorCode::RESOURCE_NOT_FOUND => {}
                    Ok(Err(error)) => log::warn!(
                        "the agent couldn't close its session: {}",
                        error_message(&error)
                    ),
                    Err(_) => log::warn!("the agent didn't close its session in time"),
                }
            }
            .boxed(),
        )
    }

    /// The agent is gone, and no answer to its prompt can end the turn any more.
    fn forget_prompt_in_flight(&mut self) {
        self.prompt_in_flight = None;
        self.prompt_abandoned = None;
        self.turn_cancelled = None;
    }

    /// Ends the agent for a reason of the server's: its account is gone. A turn in progress
    /// fails with `reason`, as when the agent stops by itself, so nothing goes on showing as
    /// at work once the server drops the thread.
    pub fn end(&mut self, reason: &str) {
        // One that stopped before keeps its own reason, and what it printed isn't this one's.
        if !self.is_working() && self.failure() == Some(TurnFailure::AgentStopped) {
            return;
        }
        self.stderr_lines.clear();
        self.fail(reason.to_string());
    }

    pub(crate) fn fail(&mut self, error: String) {
        let mut message = error;
        if !self.stderr_lines.is_empty() {
            message.push_str("\n\n");
            message.push_str(&Vec::from(self.stderr_lines.clone()).join("\n"));
        }
        // Its connection may have closed, failing the prompt, before the exit was heard of.
        if self.is_working() || self.failure() == Some(TurnFailure::AgentStopped) {
            // With its session open the agent stopped in the middle of the turn; otherwise, or
            // while the session took the thread's settings, it never got to it. Retry sends the
            // message to a new one either way.
            let stopped = self.session.is_some() && self.waiting_prompt.is_none();
            self.turn_fails(FailedTurn {
                kind: if stopped {
                    TurnFailure::AgentStopped
                } else {
                    TurnFailure::CouldNotStart
                },
                message: message.clone(),
                verification_url: None,
            });
            if stopped {
                self.message_failed(FailedMessage::TurnFailed);
            }
        }
        self.fail_waiting_prompt(FailedMessage::TurnFailed);
        self.view.state.status = ConnectionStatus::Failed(message.into());
        self.session = None;
        self.choices_run = None;
        self.forget_prompt_in_flight();
        self.return_handoff();
        self.end_subagents();
        self.return_held_messages();
        self.view.state.authenticating = None;
        self.view.state.auth_links.clear();
        self.view.state.auth_code = None;
        self.view.state.login_page = None;
        // Nobody waits for an answer to what the agent asked.
        self.cancel_permission_requests();
        self.cancel_elicitations(|_| true);
        self.forget_interrupted_session();
        self.end_agents_work();
        self.set_working(false);
    }

    /// What the agent had running went with it: its calls, a compaction, and what it left in the
    /// background. Nothing else says so, and they'd count up for good.
    fn end_agents_work(&mut self) {
        self.clear_background();
        self.stop_running_tool_calls();
        self.cancel_compactions();
    }

    pub(crate) fn record_stderr(&mut self, line: String) {
        if self.view.state.authenticating.is_some() {
            // Device logins often print the code on the line after the one that mentions it.
            let previous = self.stderr_lines.back().map(String::as_str).unwrap_or("");
            if let Some(code) = login_code(&line).or_else(|| {
                login_code(&format!("{previous}\n{line}")).filter(|code| line.contains(code))
            }) {
                self.view.state.auth_code = Some(code.into());
            }
            for link in login_links(&line) {
                if !self
                    .view
                    .state
                    .auth_links
                    .iter()
                    .any(|known| *known == link)
                {
                    self.view.state.auth_links.push(link.into());
                }
            }
        }
        if self.stderr_lines.len() == STDERR_LINES_KEPT {
            self.stderr_lines.pop_front();
        }
        self.stderr_lines.push_back(line);
    }
}
