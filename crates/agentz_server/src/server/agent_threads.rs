//! Threads' agents: started when a thread is first used, changed through their connection,
//! moved into the project their folder is in, and deleted with what they kept.

use std::path::PathBuf;
use std::sync::Arc;

use agent_client_protocol::v1::schema as acp;
use agent_thread::{AgentThread, Attachments, CommandFuture};
use agentz_protocol::ConnectionId;
use agentz_protocol::accounts::{AccountId, AgentAccount};
use agentz_protocol::agents::AgentId;
use agentz_protocol::diff::RestoreAvailability;
use agentz_protocol::mcp_servers::AGENTZ_SERVER_NAME;
use agentz_protocol::thread::ThreadAgent;
use anyhow::{Context as _, Result, anyhow};
use futures::FutureExt as _;
use projects::{ProjectId, ThreadId};
use util::ResultExt as _;

use crate::checkpoints::Checkpoints;
use crate::continuations;
use crate::mcp_servers;
use crate::orchestration_instructions::NATIVE_SUBAGENTS_VARIABLE;
use crate::transcripts;

use super::instructions::give_thread_instructions;
use super::{Input, Server, tools};

impl Server {
    /// A thread's attachments, writing through the server's writer when they're kept.
    pub(super) fn attachments_for_thread(&self, thread_id: ThreadId) -> Attachments {
        let attachments = Attachments::for_thread(&self.data_dir, thread_id);
        match self.attachment_writer.handle() {
            Some(writer) => attachments.with_writer(writer),
            None => attachments,
        }
    }

    pub(super) fn delete_attachments(&self, threads: Vec<ThreadId>) {
        if threads.is_empty() {
            return;
        }
        let attachments: Vec<Attachments> = threads
            .into_iter()
            .map(|thread_id| self.attachments_for_thread(thread_id))
            .collect();
        self.runtime.spawn_blocking(move || {
            for attachments in attachments {
                attachments.remove_all().log_err();
            }
        });
    }

    /// Changes one of an agent's settings. It becomes the account's choice for new threads too,
    /// but `only_there`, for a tool's change, it doesn't.
    pub(super) fn choose_config_option(
        &mut self,
        connection: ConnectionId,
        config_id: acp::SessionConfigId,
        value: acp::SessionConfigOptionValue,
        only_there: bool,
    ) -> Result<()> {
        let agent_id = match connection {
            ConnectionId::Thread(thread_id) => self
                .projects
                .thread(thread_id)
                .and_then(|thread| thread.agent_id.clone())
                .map(AgentId::new),
            ConnectionId::LoginSession(login_session_id) => self
                .login_sessions
                .get(&login_session_id)
                .map(|session| session.agent_id.clone()),
        };
        let grammar = agent_id
            .and_then(|agent_id| self.account_description(&agent_id))
            .map(|description| description.model_grammar)
            .unwrap_or_default();
        self.update_thread(connection, |thread| {
            // A pick between two pairings of one lead keeps the session's effort.
            let keeps_effort =
                tools::fusion_sidekick_pick(grammar, thread.config_options(), &config_id, &value);
            let choose = |thread: &mut AgentThread| match keeps_effort {
                true => thread.set_fusion_sidekick(config_id, value),
                false => thread.set_config_option(config_id, value),
            };
            match only_there {
                true => thread.choosing_for_this_thread(choose),
                false => choose(thread),
            }
        })
    }

    pub(super) fn existing_thread(&self, thread_id: ThreadId) -> Result<()> {
        self.projects
            .thread(thread_id)
            .map(|_| ())
            .context("no such thread")
    }

    pub(super) fn move_to_agents(&mut self, thread_id: ThreadId) -> Result<()> {
        let thread = self.projects.thread(thread_id).context("no such thread")?;
        anyhow::ensure!(
            thread.in_workspaces(),
            "the thread is already in the Threads list"
        );
        let folder = self
            .projects
            .thread_folder(thread_id)
            .context("the thread has no folder")?;
        let project_id = match self.projects.thread_project(thread_id) {
            Some(project_id) => project_id,
            None => {
                anyhow::ensure!(folder.is_dir(), "{} was removed", folder.display());
                let project_id = self.projects.add_project(folder);
                self.refresh_repositories();
                project_id
            }
        };
        self.projects.move_thread_to_project(thread_id, project_id);
        Ok(())
    }

    /// Changes a connection's agent thread, starting a thread's agent if it isn't running.
    pub(super) fn update_thread<R>(
        &mut self,
        connection: ConnectionId,
        change: impl FnOnce(&mut AgentThread) -> R,
    ) -> Result<R> {
        let thread = match connection {
            ConnectionId::Thread(thread_id) => {
                // What's sent to it now would be lost with this server.
                if self
                    .threads
                    .get(&thread_id)
                    .is_some_and(AgentThread::is_paused)
                {
                    if let Some(reason) = self.shut_by_move(thread_id) {
                        return Err(anyhow!(reason));
                    }
                    return Err(anyhow!(
                        "agentZ is updating its server; try again in a moment"
                    ));
                }
                if !self.threads.contains_key(&thread_id) {
                    let thread = self.start_thread(thread_id)?;
                    self.threads.insert(thread_id, thread);
                    self.catch_up_subscribers(connection);
                }
                self.threads.get_mut(&thread_id).context("no such thread")?
            }
            ConnectionId::LoginSession(login_session_id) => {
                &mut self
                    .login_sessions
                    .get_mut(&login_session_id)
                    .context("no such login session")?
                    .thread
            }
        };
        let result = change(thread);
        self.thread_changed(connection);
        Ok(result)
    }

    /// Whether the thread's agent predicts the next message. Each prediction is a request on
    /// the user's plan, and a delegated task's next message comes from its parent (t3code's
    /// `canSuggestPrompt`).
    pub(super) fn suggests_prompts(&self, thread: &projects::Thread) -> bool {
        self.prompt_suggestions && thread.task.is_none()
    }

    /// Gives a thread what the server keeps for it, whether its agent was just started or
    /// taken over from the server before.
    pub(super) fn set_up_thread(
        &self,
        agent_thread: &mut AgentThread,
        thread_id: ThreadId,
        agent_id: &AgentId,
        account: Option<AccountId>,
    ) {
        agent_thread.set_approves_in_bypass(self.approve_in_bypass);
        agent_thread.set_session_login(
            self.projects
                .thread(thread_id)
                .and_then(|thread| thread.session_login.clone()),
        );
        if let Some(cwd) = self.projects.thread_folder(thread_id) {
            agent_thread.set_turn_hook(self.turn_hook(cwd, thread_id));
        }
        agent_thread.set_attachments(self.attachments_for_thread(thread_id));
        self.queues.show_in(thread_id, agent_thread);
        agent_thread.set_workspace_setup(self.workspace_setup(thread_id));
        self.set_login_methods(agent_thread, agent_id, account);
    }

    pub(super) fn start_thread(&mut self, thread_id: ThreadId) -> Result<AgentThread> {
        let thread = self.projects.thread(thread_id).context("no such thread")?;
        let cwd = self
            .projects
            .thread_folder(thread_id)
            .context("no such project")?;
        let previous_session = thread.session_id.clone().map(acp::SessionId::new);
        if let Some(task) = thread.task.as_ref().filter(|task| task.is_agents_own()) {
            let running = task.outcome.is_none();
            let agent_name = thread
                .agent_id
                .clone()
                .map(|agent_id| self.agent_name(&AgentId::new(agent_id)))
                .unwrap_or_else(|| "Agent".into());
            let mut agent_thread =
                self.restored_subagent_thread(thread_id, agent_name, cwd, running);
            agent_thread.expect_transcript();
            self.saved_transcripts.remove(&thread_id);
            self.load_transcript(thread_id);
            return Ok(agent_thread);
        }
        if thread.terminal.is_some() {
            return Ok(AgentThread::failed(
                "Terminal".into(),
                "This thread runs a terminal, not an agent.",
            ));
        }
        if let Some(runs_on) = thread.runs_on() {
            return Ok(AgentThread::failed(
                "Agent".into(),
                format!(
                    "This task runs on {} as thread {} there.",
                    runs_on.machine, runs_on.thread.0
                ),
            ));
        }
        let Some(agent_id) = thread.agent_id.clone().map(AgentId::new) else {
            return Ok(AgentThread::failed(
                "Agent".into(),
                "This thread has no agent.",
            ));
        };
        let mut account = thread.account;
        let is_draft = thread.is_draft;
        let prompt_suggestions = self.suggests_prompts(thread);
        // A draft has nothing of a login's yet, so one made while the agent had no account
        // takes the account for new threads once there is one.
        if account.is_none() && is_draft {
            account = self.accounts.get(&agent_id).new_thread_account();
            self.projects.set_thread_account(thread_id, account);
        }
        if self.shut_by_move(thread_id).is_some() {
            return Ok(self.stand_in(thread_id, &agent_id, account, cwd));
        }
        if let Some(reason) = self
            .kept_to_read(&agent_id, account, is_draft)
            .or_else(|| self.folder_is_gone(thread_id))
        {
            let agent_thread = AgentThread::read_only(self.agent_name(&agent_id), cwd, reason);
            return Ok(self.restored_thread(thread_id, &agent_id, account, agent_thread));
        }
        if self.workspace_is_gone(thread_id) {
            let agent_thread = AgentThread::without_agent(self.agent_name(&agent_id), cwd);
            return Ok(self.restored_thread(thread_id, &agent_id, account, agent_thread));
        }
        let session_account = AgentAccount {
            agent_id: agent_id.clone(),
            account,
        };
        let mut mcp_servers = Vec::new();
        let mut gives_agentz = false;
        // The session's tool credential, which only an agent given agentZ's tools may hold.
        let mut tool_token = None;
        let mut relay = None;
        if let Some(control) = self.agent_control.clone() {
            if mcp_servers::gives_agentz(&self.mcp_servers, &session_account) {
                gives_agentz = true;
                let token = uuid::Uuid::new_v4().to_string();
                self.tool_sessions.insert(token.clone(), thread_id);
                // Agents that take MCP servers on their ACP connection get this one in place
                // of the bridge.
                mcp_servers.push(acp::McpServer::Acp(acp::McpServerAcp::new(
                    AGENTZ_SERVER_NAME,
                    token.clone(),
                )));
                mcp_servers.push(acp::McpServer::Stdio(
                    acp::McpServerStdio::new(AGENTZ_SERVER_NAME, &control.executable)
                        .args(vec!["mcp-bridge".into()])
                        .env(vec![
                            acp::EnvVariable::new(
                                "AGENTZ_SOCKET",
                                control.socket.to_string_lossy().into_owned(),
                            ),
                            acp::EnvVariable::new("AGENTZ_MCP_TOKEN", token.clone()),
                            acp::EnvVariable::new(
                                NATIVE_SUBAGENTS_VARIABLE,
                                if self.native_subagents { "1" } else { "0" },
                            ),
                        ]),
                ));
                tool_token = Some(token);
            }
            relay = self.register_relay(thread_id, &session_account, control.executable);
        }
        let command = self.thread_command(thread_id, &agent_id, account, tool_token);
        let (mut agent_thread, inbox) = AgentThread::start(
            self.runtime.clone(),
            self.agent_name(&agent_id),
            command,
            cwd,
            previous_session,
            Some(self.agent_terminal_host(thread_id)),
            Some(self.agent_mcp_host()),
            self.acp_v2,
            prompt_suggestions,
        );
        agent_thread.set_agent_version(self.agent_version(&agent_id));
        agent_thread.set_agent(ThreadAgent {
            agent_id: agent_id.0.to_string(),
            name: self.agent_name(&agent_id).to_string(),
            account,
        });
        if let Some(handoffs) = continuations::load(&self.data_dir, thread_id).log_err() {
            agent_thread.set_handoffs(handoffs);
        }
        agent_thread.expect_transcript();
        self.saved_transcripts.remove(&thread_id);
        mcp_servers.extend(mcp_servers::for_session(
            &self.mcp_servers,
            &session_account,
            relay.as_ref(),
        ));
        // A session starting is when the design probes remote servers whose sign-in
        // state isn't known yet.
        self.probe_sign_ins();
        agent_thread.set_mcp_servers(mcp_servers);
        // The project's directives are told even where agentZ's tools aren't given.
        give_thread_instructions(self, &mut agent_thread, thread_id, gives_agentz);
        self.set_up_thread(&mut agent_thread, thread_id, &agent_id, account);
        let settings = self.account_settings(&agent_id, account);
        agent_thread.set_defaults(settings.session_defaults());
        agent_thread.set_listed_options(settings.known_config_options);
        if let Some(config_options) = self.pending_session_choices.remove(&thread_id) {
            agent_thread.choose_for_next_session(config_options);
        }
        self.load_transcript(thread_id);
        let connection = ConnectionId::Thread(thread_id);
        self.forward(inbox, move |message| Input::Thread(connection, message));
        Ok(agent_thread)
    }

    /// Gives a session its relay credential, which trades for the machine's own on each
    /// `/mcp/up` hop (design/mcp-auth §§8-9), independent of agentZ's tool credential. Every
    /// session has one while the pages server runs, so a remote it signs in to mid-thread
    /// relays right away.
    fn register_relay(
        &mut self,
        thread_id: ThreadId,
        account: &AgentAccount,
        executable: PathBuf,
    ) -> Option<mcp_servers::Relay> {
        let port = self.pages.as_ref()?.port;
        let token = uuid::Uuid::new_v4().to_string();
        let routes = crate::mcp_proxy::plan_routes(&self.mcp_servers, account);
        let routed = routes.keys().cloned().collect();
        self.mcp_proxy.register(
            token.clone(),
            crate::mcp_proxy::Session {
                thread_id,
                account: account.clone(),
                routes,
            },
        );
        Some(mcp_servers::Relay {
            port,
            token,
            routed,
            executable,
        })
    }

    /// The command the thread's agent starts with: its account's, with what its shell finds
    /// agentZ by, the tool credential `tool_token` among it when it's given agentZ's tools.
    fn thread_command(
        &mut self,
        thread_id: ThreadId,
        agent_id: &AgentId,
        account: Option<AccountId>,
        tool_token: Option<String>,
    ) -> CommandFuture {
        // The folder's shared skills are linked and its excludes rewritten before the
        // agent starts in it.
        let skills_ready = self.sync_thread_skills(thread_id);
        let command = self.agent_command(agent_id, account, true);
        let control = self.agent_control.clone();
        let command = async move {
            if let Some(ready) = skills_ready {
                ready.await;
            }
            let mut command = command.await?;
            if let Some(control) = control {
                // For agents without MCP, which can still run the CLI from their shell tool, as
                // herdr's `HERDR_*` variables allow.
                command.env.extend([
                    (
                        "AGENTZ_BIN_PATH".to_string(),
                        control.executable.to_string_lossy().into_owned(),
                    ),
                    (
                        "AGENTZ_SOCKET".to_string(),
                        control.socket.to_string_lossy().into_owned(),
                    ),
                    ("AGENTZ_THREAD_ID".to_string(), thread_id.0.to_string()),
                ]);
                // The same credential for `agentz-server call` from the agent's shell.
                if let Some(token) = tool_token {
                    command
                        .env
                        .insert(agentz_protocol::TOOL_TOKEN_VARIABLE.to_string(), token);
                }
            }
            Ok(command)
        }
        .boxed();
        self.with_browser_programs(command, ConnectionId::Thread(thread_id))
    }

    /// Reload Agent: starts the thread's agent again, as its account has it now when it has no
    /// command to start again with (it couldn't start, or is still starting). The thread keeps
    /// its conversation and what waits in it.
    pub(super) fn reload_agent(&mut self, thread_id: ThreadId) -> Result<()> {
        let connection = ConnectionId::Thread(thread_id);
        match self.threads.get(&thread_id) {
            // It runs in its parent's agent.
            Some(thread) if thread.runs_in_parent() => Ok(()),
            Some(thread) if thread.can_reload() => {
                self.update_thread(connection, AgentThread::reload)
            }
            // It was made to show its conversation only, for a reason that may be gone: its
            // account or folder is back.
            Some(thread) if thread.has_no_agent() => {
                self.stop_agent(thread_id);
                self.update_thread(connection, |_| ())
            }
            Some(_) => self.restart_agent_from_account(thread_id),
            None => self.update_thread(connection, |_| ()),
        }
    }

    /// Starts the thread's agent again as its account has it now, where the command it was
    /// started with isn't known or no longer holds.
    pub(super) fn restart_agent_from_account(&mut self, thread_id: ThreadId) -> Result<()> {
        let thread = self.projects.thread(thread_id).context("no such thread")?;
        let account = thread.account;
        let agent_id = thread
            .agent_id
            .clone()
            .map(AgentId::new)
            .context("the thread has no agent")?;
        let tool_token = self
            .tool_sessions
            .iter()
            .find(|(_, session_thread)| **session_thread == thread_id)
            .map(|(token, _)| token.clone());
        let command = self.thread_command(thread_id, &agent_id, account, tool_token);
        let version = self.agent_version(&agent_id);
        self.update_thread(ConnectionId::Thread(thread_id), |thread| {
            thread.set_agent_version(version);
            thread.restart_on(command);
        })
    }

    /// Starts the agent again of a thread whose agent stopped or couldn't start, as a message
    /// waits for it.
    pub(super) fn start_failed_agent(&mut self, thread_id: ThreadId) -> Result<()> {
        let has_failed = self
            .threads
            .get(&thread_id)
            .is_some_and(AgentThread::has_failed);
        if has_failed {
            self.reload_agent(thread_id)?;
        }
        Ok(())
    }

    /// [`Self::start_failed_agent`], for a message about to go to the thread, which one made
    /// without an agent, while its folder was gone, can't take either.
    pub(super) fn start_agent_for_message(&mut self, thread_id: ThreadId) -> Result<()> {
        let has_no_agent = self
            .threads
            .get(&thread_id)
            .is_some_and(|thread| thread.has_no_agent() && !thread.runs_in_parent());
        if has_no_agent {
            return self.reload_agent(thread_id);
        }
        self.start_failed_agent(thread_id)
    }

    /// Reads the transcript the server kept for a thread off the event loop, after any write of
    /// it still queued, and puts it in the thread. Until then the session waits to open: an
    /// agent's replay added first would be replaced by what the read then returned. One that
    /// can't be read whole is set aside first, and the thread says so.
    pub(super) fn load_transcript(&self, thread_id: ThreadId) {
        let data_dir = self.data_dir.clone();
        let saver = self.transcript_saver.handle();
        self.spawn_then(
            async move {
                tokio::task::spawn_blocking(move || {
                    transcripts::open(&data_dir, saver.as_ref(), thread_id)
                })
                .await
                .context("reading a transcript")
                .log_err()
            },
            move |server, kept| {
                let (mut transcript, unreadable) =
                    kept.map_or((None, None), |kept| (kept.transcript, kept.unreadable));
                let connection = ConnectionId::Thread(thread_id);
                // Ended subagents' cards go over what was kept: added before it, the restore
                // would replace them.
                let cards = server.ended_subagent_cards(thread_id);
                let revision_and_file_current = {
                    let Some(thread) = server.threads.get_mut(&thread_id) else {
                        return;
                    };
                    let settled = transcript.as_mut().is_some_and(|transcript| {
                        server.restarts.settle_transcript(thread_id, transcript)
                    });
                    let file_is_current = transcript.is_some()
                        && unreadable.is_none()
                        && thread.entries.is_empty()
                        && cards.is_empty()
                        && !settled;
                    thread.transcript_loaded(transcript);
                    if let Some(unreadable) = unreadable {
                        let (title, description) = unreadable_notice(&unreadable);
                        thread.add_notice(acp::NoticeSeverity::Warning, title, Some(description));
                    }
                    for (subthread, end, report) in cards {
                        thread.end_subagent_card(subthread, end, report);
                    }
                    (thread.conversation_revision(), file_is_current)
                };
                server.send_unsent_instead(thread_id);
                // The file's cards meet the grants the machine has: a sign-in that
                // finished while the thread was away settles its card (and delivers a
                // promised message); a server's end takes its cards with it.
                server.reconcile_mcp_sign_in_cards(thread_id);
                server.saved_transcripts.remove(&thread_id);
                if let (Some(revision), true) = revision_and_file_current {
                    server.saved_transcripts.insert(thread_id, revision);
                }
                server.thread_changed(connection);
                // With a message sent while it was read, which the app keeps no copy of.
                server.save_transcript(thread_id);
            },
        );
    }

    /// Runs the `terminal/*` requests of a thread's agent.
    pub(super) fn agent_terminal_host(&self, thread_id: ThreadId) -> agent_thread::TerminalHost {
        let inputs = self.inputs.clone();
        Arc::new(move |request| {
            inputs
                .unbounded_send(Input::AgentTerminal(thread_id, request))
                .ok();
        })
    }

    /// Takes a checkpoint as each of a thread's turns starts and ends.
    pub(super) fn turn_hook(&self, cwd: PathBuf, thread_id: ThreadId) -> agent_thread::TurnHook {
        let mut checkpoints = Checkpoints::new(cwd, &self.machine.id, thread_id);
        if self.restore_availability(thread_id) == RestoreAvailability::Available {
            checkpoints = checkpoints.in_own_workspace();
        }
        Arc::new(move |point| {
            let checkpoints = checkpoints.clone();
            async move { checkpoints.on_turn(point).await }.boxed()
        })
    }

    /// Removes the thread, its subthreads, and what they kept: their transcripts, checkpoints,
    /// attachments, queued messages, any conversation waiting to go with a first message, and
    /// their sessions in their agents' history. A chat's folder goes too. Their agents stop
    /// with the next changes.
    pub(super) fn delete_thread(&mut self, thread_id: ThreadId) {
        let chat_folder = self
            .projects
            .thread(thread_id)
            .filter(|thread| thread.is_chat() && thread.task.is_none())
            .and_then(|thread| thread.workspace.clone());
        let threads = self.projects.thread_and_subthreads(thread_id);
        self.delete_agent_sessions(&threads);
        let deleting_checkpoints = self.forget_threads(&threads);
        let workspaces = self.note_deleted_workspaces(thread_id);
        self.projects.delete_thread(thread_id);
        self.threads_gone();
        self.spawn_then(deleting_checkpoints, move |server, ()| {
            server.thread_deleted(workspaces)
        });
        if let Some(folder) = chat_folder {
            self.remove_chat_folder(folder);
        }
    }

    /// Removes a project's threads with it, and what agentZ kept of them. Their sessions stay in
    /// their agents' history, and their worktrees and pastures where they are.
    pub(super) fn remove_project(&mut self, project_id: ProjectId) {
        let threads: Vec<ThreadId> = self
            .projects
            .threads()
            .iter()
            .filter(|thread| thread.project_id == project_id)
            .map(|thread| thread.id)
            .collect();
        let deleting_checkpoints = self.forget_threads(&threads);
        self.projects.remove_project(project_id);
        self.threads_gone();
        self.runtime.spawn(deleting_checkpoints);
    }

    /// Forgets what agentZ keeps of threads about to go from the store, but for what
    /// [`Self::threads_gone`] does after. The returned work deletes their checkpoints.
    fn forget_threads(&mut self, threads: &[ThreadId]) -> impl Future<Output = ()> + Send + use<> {
        for thread_id in threads {
            self.draft_due.remove(thread_id);
            self.branches_to_name.remove(thread_id);
            self.pending_session_choices.remove(thread_id);
            self.drop_workspace_setup(*thread_id);
            continuations::remove(&self.data_dir, *thread_id).log_err();
            self.transcript_saver.remove(*thread_id);
            self.saved_transcripts.remove(thread_id);
            self.queues.remove(*thread_id);
            self.message_ids.forget_thread(*thread_id);
        }
        self.delete_attachments(threads.to_vec());
        self.delete_checkpoints(threads)
    }

    /// Forgets what's found to be of no thread, once threads went from the store.
    fn threads_gone(&mut self) {
        // A copy that stayed of one that moved kept its artifacts out of the lists.
        self.artifacts.lists_changed();
        self.delete_secrets_of_gone_threads();
        self.forget_thread_storage();
    }
}

/// What a thread says when the conversation the server kept couldn't be read whole.
fn unreadable_notice(unreadable: &transcripts::UnreadableTranscript) -> (String, String) {
    let title = if unreadable.rest_was_read {
        "Part of this conversation couldn't be read"
    } else {
        "The conversation so far couldn't be read"
    };
    (
        title.to_string(),
        format!("Its file is kept as {}.", unreadable.file.display()),
    )
}
