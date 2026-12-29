//! Opening the ACP session: new, loaded, resumed or forked, with the defaults it starts with,
//! and the handoffs a new conversation brings. Apart from the process: a session opens again on
//! a connection that's already up, after a login or when it was lost.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::SystemTime;

use agent_client_protocol::Agent;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{
    AuthStatus, ConnectionStatus, Entry, FailedMessage, HandoffSource, LoginIdentity, LostHistory,
    PendingHandoff, SessionDefaults, SessionRestore, ThreadAgent,
};
use gpui_shared_string::SharedString;

use crate::logins::{auth_description, is_auth_required};
use crate::modes::{current_mode, is_antigravity, offers_yolo};
use crate::{AgentThread, AgentThreadEvent, MessageKind, Session, SessionSetup, error_message};

impl AgentThread {
    /// The login the agent reported while the previous session was in use
    /// ([`AgentThreadEvent::SessionLogin`]), to tell whether a session that doesn't load was
    /// lost to an account change. Set it right after starting.
    pub fn set_session_login(&mut self, login: Option<LoginIdentity>) {
        self.session_login = login;
    }

    /// Settings for the thread's first session; later ones go on with the thread's own choices
    /// ([`Self::apply_choices`]). See [`SessionDefaults`].
    pub fn set_defaults(&mut self, defaults: SessionDefaults) {
        self.defaults = defaults;
        if self.session.is_none() {
            self.show_opening_choices();
        }
    }

    /// The options the agent last listed for the thread's account, whose order the defaults go
    /// in with the thread's first session ([`Self::initial_config_options`]). Set it right
    /// after starting.
    pub fn set_listed_options(&mut self, options: Vec<acp::SessionConfigOption>) {
        self.listed_options = options;
    }

    pub(crate) fn open_session(&mut self) {
        if self.transcript_pending {
            return;
        }
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let resumes_active = self.resumes_active_session();
        self.view.state.status = ConnectionStatus::Connecting;
        self.view.state.auth_error = None;
        self.choices_run = None;
        self.show_opening_choices();
        // Its model reports are a new session's.
        self.reported_model = None;
        self.opening_session = true;
        // An active session's subagents work on, whether or not it can be resumed.
        if !resumes_active {
            self.forget_subagents();
        }
        self.replay_completed.clear();
        self.step_plan_tool_calls.clear();
        self.cursors.clear();
        self.cancel_pending_rewind("the session changed");
        self.dropping_replay = self.has_conversation && self.previous_session.is_some();
        self.opening_states.clear();
        let opening = open_session(
            connection.clone(),
            self.view.state.capabilities.clone(),
            SessionSource {
                cwd: self.view.state.cwd.clone(),
                previous_session: self.previous_session.clone(),
                stays_active: resumes_active,
                fork_source: self.fork_source.clone(),
                mcp_servers: self.mcp_servers.clone(),
                config_options: self.initial_config_options(),
            },
        );
        self.spawn(async move {
            MessageKind::SessionOpened {
                connection,
                result: opening.await,
            }
        });
    }

    pub(crate) fn session_opened(
        &mut self,
        connection: ConnectionTo<Agent>,
        result: std::result::Result<SessionSetup, agent_client_protocol::Error>,
    ) {
        self.dropping_replay = false;
        self.opening_session = false;
        let mut opening_states = std::mem::take(&mut self.opening_states);
        match result {
            Ok(setup) => {
                // The one that was active here is gone, if the agent didn't have it any more.
                if self
                    .session
                    .as_ref()
                    .is_some_and(|open| open.session_id != setup.session_id)
                {
                    self.forget_subagents();
                    self.forget_interrupted_session();
                }
                let session = setup.session_id.0.to_string();
                let reported_state = opening_states.remove(&session);
                // The conversation agentZ kept is there, whether or not the agent replays it.
                let shown_restore = match setup.restore {
                    SessionRestore::ResumedWithoutHistory if self.has_conversation => {
                        SessionRestore::Loaded
                    }
                    restore => restore,
                };
                self.has_conversation = true;
                self.fork_source = None;
                self.view.state.config_options = setup.config_options;
                self.view.state.modes = setup.modes;
                self.confirmed_mode = current_mode(
                    self.view.state.modes.as_ref(),
                    &self.view.state.config_options,
                );
                self.synthesizes_yolo = is_antigravity(self.view.state.agent_info.as_ref())
                    && !offers_yolo(
                        self.view.state.modes.as_ref(),
                        &self.view.state.config_options,
                    );
                // A YOLO chosen in an earlier session of the thread goes on in this one: the
                // agent's own mode is `default` in both.
                self.synthetic_yolo &= self.synthesizes_yolo;
                self.offer_synthetic_yolo();
                self.view.state.session_restore = Some(shown_restore);
                self.session = Some(Session {
                    connection,
                    session_id: setup.session_id,
                });
                // A fork holds its source's conversation, so it's worth restoring at once.
                if matches!(
                    setup.restore,
                    SessionRestore::Loaded
                        | SessionRestore::ResumedWithoutHistory
                        | SessionRestore::Forked
                ) {
                    self.remember_session();
                }
                if setup.restore == SessionRestore::Forked {
                    self.drop_fork_handoffs();
                }
                self.view.state.status = ConnectionStatus::Ready;
                if self.session_proves_login
                    && self
                        .view
                        .state
                        .auth_status
                        .as_ref()
                        .is_none_or(AuthStatus::is_logged_in)
                {
                    self.view.state.logged_in = Some(true);
                    self.emit(AgentThreadEvent::SessionProvedLogin);
                }
                self.view.state.auth_description = None;
                self.model_reported();
                if self.opens_session {
                    self.apply_choices();
                }
                // A launch the session's settings couldn't take (an effort it never offered)
                // already failed the thread: nothing more goes.
                if matches!(self.view.state.status, ConnectionStatus::Failed(_)) {
                    return;
                }
                // Going on in the new session would have the agent answer without the
                // conversation, unaware of it, so the user decides how it goes on.
                self.view.state.lost_history =
                    (setup.restore == SessionRestore::Unavailable).then(|| self.why_history_lost());
                if self.view.state.lost_history.is_some() {
                    // One that failed before (for want of a login, often) would go there too.
                    if self.view.state.failed_message.is_some() {
                        self.view.state.failed_message = Some(FailedMessage::LostHistory);
                    }
                    self.fail_queued_prompts(FailedMessage::LostHistory);
                    self.set_working(false);
                    return;
                }
                // As in Zed's resume, the state isn't a turn's end: it says what the agent is
                // doing now. Without it the agent's work is unknown, though none of it can have
                // begun in a process started for this thread.
                match reported_state {
                    Some((state, background)) => {
                        self.agent_state_reported(session, state, background)
                    }
                    None if self.is_v2()
                        && matches!(
                            setup.restore,
                            SessionRestore::Loaded | SessionRestore::ResumedWithoutHistory
                        ) =>
                    {
                        log::warn!(
                            "{} resumed session {session} without reporting its current state",
                            self.view.state.agent_name
                        );
                    }
                    None => {}
                }
                self.show_waiting_requests();
                for prompt in std::mem::take(&mut self.queued_prompts) {
                    self.send_to_agent(prompt);
                }
                self.send_message_that_needed_login();
            }
            Err(error) if is_auth_required(&error) => {
                self.view.state.status = ConnectionStatus::AuthRequired;
                self.found_logged_out();
                self.view.state.auth_description = auth_description(&error);
                self.fail_waiting_message();
            }
            // The agent works on in the session it couldn't resume, so the thread stays with
            // it, where the user tried to go on with it, to try again.
            Err(error) if self.interrupted_session.is_some() => {
                self.view.state.status = ConnectionStatus::AuthRequired;
                self.view.state.auth_error = Some(
                    format!("Couldn't load the session again: {}", error_message(&error)).into(),
                );
                self.view.state.opening_choices = None;
                self.fail_waiting_message();
            }
            Err(error) => self.fail(format!("starting a session: {}", error_message(&error))),
        }
    }

    /// The session didn't open for want of a login, so the message that waited for it fails, and
    /// its turn ends. A turn the agent still runs, in an active session it couldn't resume, goes
    /// on.
    fn fail_waiting_message(&mut self) {
        if self.interrupted_session.is_some() && !self.turn_waits_for_session {
            return;
        }
        self.fail_queued_prompts(FailedMessage::NeedsLogin);
        self.set_working(false);
    }

    /// The conversations to go with the next message ([`ThreadState::pending_handoffs`]).
    ///
    /// [`ThreadState::pending_handoffs`]: crate::ThreadState::pending_handoffs
    pub fn set_handoffs(&mut self, handoffs: Vec<PendingHandoff>) {
        self.view.state.pending_handoffs = handoffs;
    }

    /// Another conversation to go with the next message, in place of a waiting one it replaces
    /// ([`HandoffSource::replaces`]).
    pub fn add_handoff(&mut self, handoff: PendingHandoff) {
        let pending = &mut self.view.state.pending_handoffs;
        pending.retain(|pending| !handoff.source.replaces(&pending.source));
        pending.push(handoff);
    }

    /// Who answers the thread's turns, for their records. Set it right after starting.
    pub fn set_agent(&mut self, agent: ThreadAgent) {
        self.agent = Some(agent);
    }

    /// The version of its agent the server starts it on. Set it right after starting.
    pub fn set_agent_version(&mut self, version: Option<SharedString>) {
        self.agent_version = version;
    }

    pub fn agent_version(&self) -> Option<&SharedString> {
        self.agent_version.as_ref()
    }

    /// Goes on without a conversation the next message would have brought: the one made at
    /// `made_at`.
    pub fn drop_handoff(&mut self, made_at: SystemTime) {
        let pending = &mut self.view.state.pending_handoffs;
        let Some(position) = pending
            .iter()
            .position(|handoff| handoff.made_at == made_at)
        else {
            return;
        };
        let handoff = pending.remove(position);
        // Shown at a message that didn't get through, it didn't go there after all.
        self.view
            .state
            .handoffs
            .retain(|mark| mark.made_at != handoff.made_at);
        self.conversation_revision += 1;
        self.emit(AgentThreadEvent::HandoffDropped);
    }

    /// Opens the thread's first session as a fork of `source`, another thread's session (ACP's
    /// `session/fork`), when the agent can fork sessions: the agent then knows that
    /// conversation, so the fork's conversation doesn't go with its first message. Otherwise a
    /// new session opens, and it does. Call it right after starting.
    pub fn fork_session(&mut self, source: acp::SessionId) {
        self.fork_source = Some(source);
    }

    /// The forked session knows the conversation the fork began with.
    fn drop_fork_handoffs(&mut self) {
        let forks: Vec<SystemTime> = self
            .view
            .state
            .pending_handoffs
            .iter()
            .filter(|handoff| matches!(handoff.source, HandoffSource::Fork { .. }))
            .map(|handoff| handoff.made_at)
            .collect();
        for made_at in forks {
            self.drop_handoff(made_at);
        }
    }

    /// The handoffs that went with a prompt the agent didn't take wait for the next message
    /// again, ahead of newer ones, unless one has taken their place.
    pub(crate) fn return_handoff(&mut self) {
        let in_flight = std::mem::take(&mut self.handoff_in_flight);
        let pending = &mut self.view.state.pending_handoffs;
        let returning: Vec<PendingHandoff> = in_flight
            .into_iter()
            .filter(|handoff| {
                !pending
                    .iter()
                    .any(|pending| pending.source.replaces(&handoff.source))
            })
            .collect();
        pending.splice(0..0, returning);
    }

    /// Whether the user has sent a message, or queued one.
    pub fn has_user_message(&self) -> bool {
        self.view
            .entries
            .iter()
            .any(|entry| matches!(entry, Entry::UserMessage(_)))
    }

    /// Tries to open the session again, e.g. after logging in through a terminal.
    pub fn retry_session(&mut self) {
        if self.view.state.status == ConnectionStatus::AuthRequired {
            self.open_session();
        }
    }

    /// Gives the agent the user's new title for the session, when it takes one
    /// (`session/set_title`), as Zed does on a rename. The agent's own titles still follow.
    pub fn set_title(&mut self, title: String) {
        let Some(session) = &self.session else {
            return;
        };
        if self
            .view
            .state
            .capabilities
            .session_capabilities
            .title
            .is_none()
        {
            return;
        }
        let response = session
            .connection
            .send_request(acp::SetSessionTitleRequest::new(
                session.session_id.clone(),
                title,
            ))
            .block_task();
        self.spawn(async move { MessageKind::TitleSet(response.await) });
    }

    /// Keeps the open session as the one to restore. A new session is only worth restoring once it
    /// has a prompt: agents don't save empty sessions, so loading one later would fail.
    pub(crate) fn remember_session(&mut self) {
        let Some(session) = &self.session else {
            return;
        };
        if self.previous_session.as_ref() != Some(&session.session_id) {
            let session_id = session.session_id.clone();
            // Later retries should restore this session rather than start another.
            self.previous_session = Some(session_id.clone());
            self.session_login = None;
            self.emit(AgentThreadEvent::SessionStarted(session_id));
        }
        self.note_session_login();
    }

    /// Whether the agent, started again, goes on in the open session: the session has a prompt,
    /// so the agent keeps it, and the agent loads or resumes sessions.
    pub fn resumes_session(&self) -> bool {
        let capabilities = &self.view.state.capabilities;
        self.view.state.lost_history.is_none()
            && self
                .session
                .as_ref()
                .is_some_and(|session| self.previous_session.as_ref() == Some(&session.session_id))
            && (capabilities.load_session || capabilities.session_capabilities.resume.is_some())
    }

    /// Keeps the login the agent reports while the session to restore is open: an agent that
    /// goes on with a session on another account (Claude Agent, Codex) uses it there from now.
    pub(crate) fn note_session_login(&mut self) {
        let in_use = self
            .session
            .as_ref()
            .is_some_and(|session| self.previous_session.as_ref() == Some(&session.session_id));
        let Some(status) = self
            .view
            .state
            .auth_status
            .as_ref()
            .filter(|status| in_use && status.is_logged_in())
        else {
            return;
        };
        let login = status.identity();
        let is_news = self
            .session_login
            .as_ref()
            .is_none_or(|known| known.differs_from(&login) || known.is_completed_by(&login));
        if is_news {
            self.session_login = Some(login.clone());
            self.emit(AgentThreadEvent::SessionLogin(login));
        }
    }

    /// Why the previous session didn't load: as far as agentZ can tell, because the agent
    /// reports another login than the one that session was used with.
    pub(crate) fn why_history_lost(&self) -> LostHistory {
        let account_changed = self
            .session_login
            .as_ref()
            .zip(self.view.state.auth_status.as_ref())
            .is_some_and(|(known, status)| {
                status.is_logged_in() && known.differs_from(&status.identity())
            });
        if account_changed {
            LostHistory::AccountChanged
        } else {
            LostHistory::Unexplained
        }
    }
}

/// Every agent takes stdio servers; HTTP and SSE ones only go to agents that announce them, as
/// ACP asks. So do servers on the ACP connection itself, each in place of the stdio server of
/// its name — an `mcp-bridge` to the same tools — which goes to the agents that don't take them.
pub(crate) fn servers_the_agent_takes(
    capabilities: &acp::McpCapabilities,
    mcp_servers: Vec<acp::McpServer>,
) -> Vec<acp::McpServer> {
    let over_acp: HashSet<String> = mcp_servers
        .iter()
        .filter_map(|server| match server {
            acp::McpServer::Acp(server) if capabilities.acp => Some(server.name.clone()),
            acp::McpServer::Http(server) if capabilities.http => Some(server.name.clone()),
            _ => None,
        })
        .collect();
    mcp_servers
        .into_iter()
        .filter(|server| match server {
            acp::McpServer::Http(_) => capabilities.http,
            acp::McpServer::Sse(_) => capabilities.sse,
            acp::McpServer::Acp(_) => capabilities.acp,
            acp::McpServer::Stdio(server) => !over_acp.contains(&server.name),
            _ => true,
        })
        .collect()
}

/// What the thread's session opens from.
struct SessionSource {
    cwd: PathBuf,
    previous_session: Option<acp::SessionId>,
    /// `previous_session` is active on this connection, and stays so if resuming it fails.
    stays_active: bool,
    fork_source: Option<acp::SessionId>,
    mcp_servers: Vec<acp::McpServer>,
    /// What a new session starts on.
    config_options: Vec<acp::InitialSessionConfigOption>,
}

/// Opens the thread's session: loads or resumes `previous_session` when the agent supports it
/// (in that order, like Zed), or else forks `fork_source` when the agent can, otherwise starts
/// a new one.
async fn open_session(
    connection: ConnectionTo<Agent>,
    capabilities: acp::AgentCapabilities,
    source: SessionSource,
) -> std::result::Result<SessionSetup, agent_client_protocol::Error> {
    let SessionSource {
        cwd,
        previous_session,
        stays_active,
        fork_source,
        mcp_servers,
        config_options,
    } = source;
    let mcp_servers = servers_the_agent_takes(&capabilities.mcp_capabilities, mcp_servers);
    let had_previous_session = previous_session.is_some();
    if let Some(session_id) = previous_session {
        if capabilities.load_session {
            let loading = connection
                .send_request(
                    acp::LoadSessionRequest::new(session_id.clone(), cwd.clone())
                        .mcp_servers(mcp_servers.clone()),
                )
                .block_task();
            match loading.await {
                Ok(response) => {
                    return Ok(SessionSetup {
                        session_id,
                        config_options: response.config_options.unwrap_or_default(),
                        modes: response.modes,
                        restore: SessionRestore::Loaded,
                    });
                }
                Err(error) if is_auth_required(&error) => return Err(error),
                // A new session would leave this one working out of the thread's reach.
                Err(error)
                    if stays_active
                        && error.code != agent_client_protocol::ErrorCode::RESOURCE_NOT_FOUND =>
                {
                    return Err(error);
                }
                Err(error) => {
                    log::warn!(
                        "couldn't load session {session_id}: {}",
                        error_message(&error)
                    )
                }
            }
        } else if capabilities.session_capabilities.resume.is_some() {
            let resuming = connection
                .send_request(
                    acp::ResumeSessionRequest::new(session_id.clone(), cwd.clone())
                        .mcp_servers(mcp_servers.clone()),
                )
                .block_task();
            match resuming.await {
                Ok(response) => {
                    return Ok(SessionSetup {
                        session_id,
                        config_options: response.config_options.unwrap_or_default(),
                        modes: response.modes,
                        restore: SessionRestore::ResumedWithoutHistory,
                    });
                }
                Err(error) if is_auth_required(&error) => return Err(error),
                Err(error) => {
                    log::warn!(
                        "couldn't resume session {session_id}: {}",
                        error_message(&error)
                    )
                }
            }
        }
    } else if let Some(source) = fork_source
        && capabilities.session_capabilities.fork.is_some()
    {
        match connection
            .send_request(
                acp::ForkSessionRequest::new(source.clone(), cwd.clone())
                    .mcp_servers(mcp_servers.clone()),
            )
            .block_task()
            .await
        {
            // Going on in the source's own session would mix the two threads' conversations.
            Ok(response) if response.session_id != source => {
                return Ok(SessionSetup {
                    session_id: response.session_id,
                    config_options: response.config_options.unwrap_or_default(),
                    modes: response.modes,
                    restore: SessionRestore::Forked,
                });
            }
            Ok(_) => log::warn!("forking session {source} gave back the same session"),
            Err(error) if is_auth_required(&error) => return Err(error),
            Err(error) => {
                log::warn!("couldn't fork session {source}: {}", error_message(&error))
            }
        }
    }

    let new_session = connection
        .send_request(
            acp::NewSessionRequest::new(cwd)
                .mcp_servers(mcp_servers)
                .config_options(config_options),
        )
        .block_task()
        .await?;
    Ok(SessionSetup {
        session_id: new_session.session_id,
        config_options: new_session.config_options.unwrap_or_default(),
        modes: new_session.modes,
        restore: if had_previous_session {
            SessionRestore::Unavailable
        } else {
            SessionRestore::New
        },
    })
}
