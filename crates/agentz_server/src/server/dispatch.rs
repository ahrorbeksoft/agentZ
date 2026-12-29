//! The server's loop: what arrives in its inbox (clients, requests, agents' and terminals'
//! messages, background results) handled one at a time, and each request routed to the code
//! for it, by feature in the modules here or in the server's own.

mod conversation_requests;
mod project_requests;
mod requests;
mod settings_requests;

use std::future::Future;

use agentz_protocol::{
    AgentSettingsChange, ConnectionId, ErrorResponse, Request, Response, ServerMessage,
};
use anyhow::{Context as _, Result, anyhow};
use collections::{HashMap, HashSet};
use futures::StreamExt as _;
use futures::channel::mpsc;

use super::{Client, ClientId, Input, Server};

impl Server {
    /// Runs the server until it stops. Its clients' connections end as what this returns is
    /// dropped, not before.
    pub(crate) async fn run(
        mut self,
        mut inbox: mpsc::UnboundedReceiver<Input>,
    ) -> impl Send + 'static {
        while let Some(input) = inbox.next().await {
            self.handle(input);
            // Take whatever else has arrived, so a burst of agent output is sent as one update.
            while let Ok(input) = inbox.try_recv() {
                self.handle(input);
            }
            self.send_changes();
            self.keep_awake();
            if self.stopping {
                break;
            }
        }
        self.network.stop();
        // A newer server took the threads, and keeps their transcripts now.
        if !self.handed_off.load(std::sync::atomic::Ordering::Acquire) {
            self.save_transcripts();
            self.transcript_saver.flush();
            self.attachment_writer.flush();
            // Terminals' last activity isn't saved by itself.
            self.projects.flush_saves();
            self.accounts.flush_saves();
            self.queues.flush_saves();
            self.saved_workspace_setups.flush();
            self.artifacts.flush_writes();
            self.restarts.flush();
        }
        log::info!("shutting down");
        // The inbox too: a client whose request finds it gone hangs up.
        (std::mem::take(&mut self.clients), inbox)
    }

    pub(super) fn forward<T: Send + 'static>(
        &mut self,
        mut inbox: mpsc::UnboundedReceiver<T>,
        input: impl Fn(T) -> Input + Send + 'static,
    ) {
        while self.forwarders.try_join_next().is_some() {}
        let inputs = self.inputs.clone();
        self.forwarders.spawn_on(
            async move {
                while let Some(message) = inbox.next().await {
                    if inputs.unbounded_send(input(message)).is_err() {
                        break;
                    }
                }
            },
            &self.runtime,
        );
    }

    pub(super) fn handle(&mut self, input: Input) {
        #[cfg(unix)]
        let Some(input) = self.hold_for_hand_off(input) else {
            return;
        };
        if let Input::Request {
            client,
            id,
            request,
        } = &input
            && let Some(reason) = self.refused_for_move(request)
        {
            return self.respond(*client, *id, Err(anyhow!(reason)));
        }
        match input {
            Input::Connected {
                client,
                outgoing,
                screens,
                hello,
            } => {
                self.clients.insert(
                    client,
                    Client {
                        outgoing,
                        hello: Some(hello),
                        subscribed_to_session: false,
                        watches_storage: false,
                        threads: HashMap::default(),
                        held_bodies: HashMap::default(),
                        unwatched: HashSet::default(),
                        catching_up: HashSet::default(),
                        subscribing: HashMap::default(),
                        terminals: HashMap::default(),
                        screens,
                        late_terminals: HashSet::default(),
                        machine_load: false,
                        thread_frames: Default::default(),
                        copies: HashMap::default(),
                        ending_with_it: Vec::new(),
                    },
                );
            }
            Input::Request {
                client,
                id,
                request,
            } => self.request(client, id, request),
            Input::Respond { client, id, result } => {
                self.send(client, ServerMessage::Response { id, result })
            }
            Input::PageAsk(ask) => self.answer_page_ask(ask),
            Input::Run(then) => then(self),
            Input::Disconnected(client) => {
                // Before its copies are kept, which takes them from what it had open.
                self.keep_dropped_drafts(client);
                self.keep_copies(client);
                self.clients.remove(&client);
                self.network.client_gone(client);
                self.relays.client_gone(client);
                self.app_calls_client_gone(client);
                self.mover_gone(client);
                self.stop_unwatched_machine_load();
                // Nobody is left to see these login sessions.
                self.login_sessions
                    .retain(|_, login_session| login_session.owner != Some(client));
                self.sweep_drafts();
            }
            Input::Registry(message) => {
                self.registry.handle(message);
                self.registry_changed = true;
                // Installed, removed, or the registry's list fetched again.
                self.storage_reads.agents_due = true;
            }
            Input::Shutdown => self.stopping = true,
            // The waiting calls are checked once this batch is handled.
            Input::ToolDeadline => {}
            Input::Terminal { key, serial, event } => self.terminal_event(key, serial, event),
            Input::AgentTerminal(thread_id, request) => {
                self.agent_terminal_request(thread_id, request)
            }
            Input::AgentMcp(request, responder, agent) => {
                self.answer_mcp_message(request, responder, agent)
            }
            Input::Thread(connection, message) => {
                // Otherwise the thread was deleted or the login session closed.
                if let Some(thread) = self.connection_thread_mut(connection) {
                    thread.handle(message);
                    self.thread_changed(connection);
                    // Whatever the agent sends is activity, as for t3code's idle release: an
                    // agent can work after its turn ends (Claude Agent's background tasks).
                    if let ConnectionId::Thread(thread_id) = connection {
                        self.agents_idle_since.remove(&thread_id);
                    }
                }
            }
        }
    }

    fn handle_request(&mut self, client: ClientId, request: Request) -> Result<Response> {
        match request {
            request @ (Request::SubscribeSession | Request::ResubscribeSession { .. }) => {
                let (known_registry, known_projects) = match request {
                    Request::ResubscribeSession {
                        registry_hash,
                        projects,
                    } => (registry_hash, projects),
                    _ => (None, None),
                };
                self.session_snapshot(client, known_registry, known_projects)
            }
            Request::ThreadEntries {
                connection,
                before,
                from,
            } => self.thread_entries(client, connection, before, from),
            Request::ThreadOutline { connection, before } => Ok(Response::ThreadOutline(
                self.open_view(connection)?.turn_outlines(before),
            )),
            Request::ToolCallBodies {
                connection,
                entries,
            } => self.tool_call_bodies(client, connection, &entries),
            Request::UnsubscribeThread(connection) => {
                self.end_waiting_subscription(client, connection);
                // Kept a while: opening it again resumes from it.
                self.keep_copy(client, connection);
                let subscriber = self.client(client)?;
                subscriber.unwatched.remove(&connection);
                subscriber.catching_up.remove(&connection);
                self.sweep_drafts();
                Ok(Response::Ok)
            }
            Request::UnwatchThread(connection) => self.unwatch_thread(client, connection),
            Request::WatchThread(connection) => self.watch_thread(client, connection),
            Request::ListEditors => Ok(Response::Editors(crate::editors::installed(
                &crate::editors::Environment::current(),
            ))),
            Request::OpenInEditor { editor, path, line } => {
                crate::editors::launch(
                    &crate::editors::Environment::current(),
                    &editor,
                    &path,
                    line,
                )?;
                Ok(Response::Ok)
            }
            request @ (Request::AddProject { .. }
            | Request::SetProjectName { .. }
            | Request::SetProjectIcon { .. }
            | Request::RemoveProject(_)
            | Request::SetThreadOrder(_)
            | Request::ToggleArchivedExpanded
            | Request::ToggleWorkspacesExpanded
            | Request::MoveToAgents(_)
            | Request::RenameThread { .. }
            | Request::ArchiveThread(_)
            | Request::UnarchiveThread(_)
            | Request::PinThread { .. }
            | Request::UnpinThread(_)
            | Request::SnoozeThread { .. }
            | Request::KeepSnoozed(_)
            | Request::WakeThread(_)
            | Request::ReorderThreads { .. }
            | Request::DeleteThread(_)
            | Request::SetUnsentText { .. }
            | Request::PlanWorkspace { .. }
            | Request::RetryWorkspaceSetup(_)
            | Request::UseLocal(_)
            | Request::ForkThread { .. }
            | Request::ForkSubchat { .. }
            | Request::MergeBack(_)
            | Request::SwitchAgent { .. }) => self.project_request(request),
            request @ (Request::DropHandoff { .. }
            | Request::Prompt { .. }
            | Request::Cancel(_)
            | Request::CancelWithSubthreads(_)
            | Request::RespondToPermission { .. }
            | Request::CancelToolCall { .. }
            | Request::SetConfigOption { .. }
            | Request::SetMode { .. }
            | Request::ClearPlan(_)
            | Request::CancelAuthentication(_)
            | Request::RespondToElicitation { .. }
            | Request::SaveMessageSecret { .. }
            | Request::DeleteSecretFiles { .. }
            | Request::DismissElicitation { .. }
            | Request::DismissNotice { .. }
            | Request::TerminalLogin { .. }
            | Request::OpenLoginPage { .. }
            | Request::Reauthenticate(_)
            | Request::Logout(_)
            | Request::RetrySession(_)
            | Request::RetryMessage(_)
            | Request::Reload(_)) => self.conversation_request(client, request),
            request @ (Request::SetCleanupRules(_)
            | Request::SetTerminalShell(_)
            | Request::SetMachineIcon(_)
            | Request::SetTitleGeneration(_)
            | Request::SetInstructions(_)
            | Request::SetPageTheme(_)
            | Request::SetAutoArchive(_)
            | Request::SetSubthreadLimit(_)
            | Request::SetAlwaysAllowedTools(_)
            | Request::SetModelPreferences(_)
            | Request::SetAcpV2(_)
            | Request::SetPromptSuggestions(_)
            | Request::SetNativeSubagents(_)
            | Request::SetContinueAfterRestarts(_)
            | Request::SetApproveInBypass(_)
            | Request::SetDesignDefaults(_)) => self.settings_request(client, request),
            request @ (Request::QueueMessage { .. }
            | Request::RemoveQueuedMessage { .. }
            | Request::UpdateQueuedMessage { .. }
            | Request::SteerQueuedMessage { .. }
            | Request::SendQueuedMessageNow { .. }
            | Request::ClearQueue(_)) => self.queue_request(request),
            Request::UnreadableFilesSeen => {
                self.unreadable_files.clear();
                Ok(Response::Ok)
            }
            Request::OpenLoginSession { agent_id, account } => {
                self.client(client)?;
                let id = self.runs_on(&agent_id, account)?;
                self.accounts
                    .get(&agent_id)
                    .account(id)
                    .context("there's no such account")?;
                let login_session_id = self.open_login_session(agent_id, account, Some(client));
                // Opening the agent's settings checks its login.
                self.check_login_session_with_command(login_session_id);
                Ok(Response::LoginSessionOpened(login_session_id))
            }
            Request::CloseLoginSession(login_session_id) => {
                self.login_sessions
                    .remove(&login_session_id)
                    .context("no such login session")?;
                Ok(Response::Ok)
            }
            Request::RefreshRegistry { if_stale } => {
                if if_stale {
                    self.registry.refresh_if_stale();
                } else {
                    self.registry.refresh();
                }
                self.registry_changed = true;
                Ok(Response::Ok)
            }
            Request::InstallAgent(agent_id) => {
                self.registry.install(&agent_id);
                self.registry_changed = true;
                Ok(Response::Ok)
            }
            Request::UninstallAgent(agent_id) => {
                self.registry.uninstall(&agent_id);
                self.registry_changed = true;
                Ok(Response::Ok)
            }
            Request::RemoveCustomAgent(agent_id) => self.remove_custom_agent(&agent_id),
            Request::AgentIcons(ids) => Ok(Response::AgentIcons(
                ids.iter()
                    .filter_map(|id| self.registry.icon(id).cloned())
                    .collect(),
            )),
            Request::UpdateAgentSettings {
                agent_id,
                account,
                mut change,
            } => {
                if let Some(id) = account {
                    self.accounts
                        .get(&agent_id)
                        .account(id)
                        .context("there's no such account")?;
                }
                self.complete_settings_change(&agent_id, account, false, &mut change)?;
                match change {
                    // An account's own, never Shared's.
                    change @ (AgentSettingsChange::SetLoginMethod(_)
                    | AgentSettingsChange::SetModels(_)
                    | AgentSettingsChange::ForgetFusionSidekick(_)) => {
                        self.update_account_settings(&agent_id, account, |settings| {
                            change.apply(settings)
                        });
                        Ok(Response::Ok)
                    }
                    change => {
                        self.change_account_choices(&agent_id, account, |settings| {
                            change.apply(settings)
                        });
                        Ok(Response::Ok)
                    }
                }
            }
            request @ (Request::AddAccount(_)
            | Request::UpdateSharedAccountSettings { .. }
            | Request::UseSharedAccountSettings { .. }
            | Request::CopyAccountSettings { .. }
            | Request::RemoveAccount { .. }
            | Request::UpdateAccount { .. }
            | Request::SetNetworkExit { .. }
            | Request::RefreshUsage { .. }) => self.account_request(request),
            request @ (Request::AddSkill(_)
            | Request::CreateSkill { .. }
            | Request::DeleteSkill(_)
            | Request::ReadSkill(_)
            | Request::SetSkillKeptOff { .. }
            | Request::FindSkills
            | Request::AdoptSkill { .. }
            | Request::DismissSkill { .. }) => self.skill_request(request),
            request @ (Request::SetProjectSkills { .. }
            | Request::SetProjectSkillKeptOff { .. }) => self.project_skill_request(request),
            request @ (Request::SaveMcpServer { .. }
            | Request::DeleteMcpServer(_)
            | Request::SetMcpServerEnabled { .. }
            | Request::SetMcpServerKeptOff { .. }) => self.mcp_server_request(request),
            Request::ContinueAtReset { thread_id, on } => {
                self.continue_at_reset(thread_id, on)?;
                Ok(Response::Ok)
            }
            Request::ImportAgentSessions {
                agent_id,
                account,
                sessions,
                archived,
            } => self.import_agent_sessions(agent_id, account, sessions, archived),
            Request::Ping => Ok(Response::Ok),
            Request::SettingValues(of) => self.setting_values(client, of),
            Request::ServerStatus => Ok(Response::ServerStatus(self.server_status())),
            Request::TerminalShells => Ok(Response::TerminalShells(self.terminal_shells())),
            Request::Shutdown => {
                self.stopping = true;
                Ok(Response::Ok)
            }
            Request::ListTools { caller } => Ok(Response::Tools(self.tool_definitions(caller))),
            Request::SetPeers(peers) => {
                self.client(client)?;
                // The peers list is the app's relay registry: only it registers, so no
                // other kind can make itself the relay calls land on.
                anyhow::ensure!(self.client_is_app(client), "only the app sends its peers");
                self.set_peers(client, peers);
                // A project just combined shows how it stands without waiting for the next read.
                self.refresh_copy_statuses();
                Ok(Response::Ok)
            }
            Request::PeerArtifacts {
                machine,
                changed,
                deleted,
            } => {
                anyhow::ensure!(self.client_is_app(client), "only the app sends its peers'");
                self.peer_artifacts_changed(machine, changed, deleted);
                Ok(Response::Ok)
            }
            Request::RelayToolResult { relay_id, result } => {
                self.relays.finish(relay_id, result);
                Ok(Response::Ok)
            }
            Request::StopRelayedCommand { command } => {
                self.relays.stop_command(&command);
                Ok(Response::Ok)
            }
            request @ (Request::StartTerminal(_)
            | Request::UnsubscribeTerminal(_)
            | Request::TerminalInput { .. }
            | Request::TerminalSelectionText(_)
            | Request::FindInTerminal { .. }
            | Request::RestartTerminal(_)
            | Request::CloseTerminal(_)) => self.terminal_request(client, request),
            Request::DeleteArtifact(id) => {
                self.delete_artifact(id)?;
                Ok(Response::Ok)
            }
            Request::ArtifactRelayed { relay_id, result } => {
                self.artifact_relayed(relay_id, result);
                Ok(Response::Ok)
            }
            Request::SubscribeMachineLoad => self.subscribe_machine_load(client),
            Request::UnsubscribeMachineLoad => self.unsubscribe_machine_load(client),
            Request::MacPermissions { ask } => {
                crate::mac_permissions::read(ask).map(Response::MacPermissions)
            }
            Request::WatchStorage(watches) => {
                self.client(client)?.watches_storage = watches;
                self.refresh_storage();
                Ok(Response::Ok)
            }
            Request::AnswerSetupCard {
                thread_id,
                id,
                answer,
            } => self.answer_setup_card(client, thread_id, id, answer),
            Request::AppCallResult { call_id, result } => {
                self.finish_app_call(client, call_id, result);
                Ok(Response::Ok)
            }
            Request::Activity { since } => Ok(Response::Activity(self.activities.since(since))),
            // `Self::request` answers these itself, some once their work is done.
            Request::SubscribeThread(_)
            | Request::ResumeThread { .. }
            | Request::AddAttachment { .. }
            | Request::CopyAttachment { .. }
            | Request::Attachment { .. }
            | Request::ImageFile { .. }
            | Request::UploadFile { .. }
            | Request::ReadUploadedFile { .. }
            | Request::SubscribeTerminal(_)
            | Request::Authenticate { .. }
            | Request::AnswerSecretRequest { .. }
            | Request::SaveCustomAgent(_)
            | Request::RepoSkills { .. }
            | Request::ProjectSkills(_)
            | Request::ListAgentSessions { .. }
            | Request::UseLimitReset { .. }
            | Request::ListFiles(_)
            | Request::ExistingFiles(_)
            | Request::FileStatuses(_)
            | Request::MentionedThread(_)
            | Request::ThreadMarkdown(_)
            | Request::ProjectFavicon(_)
            | Request::RegenerateTitle(_)
            | Request::CleanUpDictation { .. }
            | Request::ClearStorage(_)
            | Request::UsageStats(_)
            | Request::SetModelPrice { .. }
            | Request::CleanUpNow
            | Request::SearchMessages(_)
            | Request::CleanBuildOutput(_)
            | Request::StopLocalServer { .. }
            | Request::ProjectImageFiles(_)
            | Request::HandOff { .. }
            | Request::CallTool { .. }
            | Request::ThreadDiff { .. }
            | Request::ThreadChanges { .. }
            | Request::FileChanges { .. }
            | Request::RestoreCheckpoint { .. }
            | Request::UndoRevert { .. }
            | Request::EditMessage { .. }
            | Request::ChangesSinceMessage { .. }
            | Request::ListBranches { .. }
            | Request::SwitchBranch { .. }
            | Request::GitCommit { .. }
            | Request::GitPush { .. }
            | Request::StopGitPush { .. }
            | Request::CreateThread { .. }
            | Request::CreateTerminalThread { .. }
            | Request::CreateWorkspacesThread { .. }
            | Request::ProjectGit(_)
            | Request::FolderGit(_)
            | Request::FetchOrigin(_)
            | Request::RemoveWorkspace { .. }
            | Request::SyncWorkspace { .. }
            | Request::BringBackWorkspace { .. }
            | Request::BrowseDirectories { .. }
            | Request::Artifact(_)
            | Request::ReplacedEntries { .. }
            | Request::Network(_)
            | Request::BrowserFiles(_)
            | Request::AccountSync(_)
            | Request::MoveThread(_)
            | Request::CloneProject { .. }
            | Request::CompleteSetupLogin { .. }
            | Request::CompleteLoginPage { .. }
            | Request::RunApprovedTool { .. }
            | Request::McpSignIn(_) => Err(anyhow!("this request is answered elsewhere")),
        }
    }

    pub(super) fn client(&mut self, client: ClientId) -> Result<&mut Client> {
        self.clients
            .get_mut(&client)
            .context("the client disconnected")
    }

    /// Runs `work` off the server's task, then `then` with its result on it.
    pub(super) fn spawn_then<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
        then: impl FnOnce(&mut Server, T) + Send + 'static,
    ) {
        let inputs = self.inputs.clone();
        self.runtime.spawn(async move {
            let result = work.await;
            inputs
                .unbounded_send(Input::Run(Box::new(move |server| then(server, result))))
                .ok();
        });
    }

    /// Runs `act` on the server's task each time `interval` passes, for as long as it runs.
    pub(super) fn every(&self, interval: std::time::Duration, act: fn(&mut Server)) {
        let inputs = self.inputs.clone();
        self.runtime.spawn(async move {
            loop {
                tokio::time::sleep(interval).await;
                if inputs.unbounded_send(Input::Run(Box::new(act))).is_err() {
                    break;
                }
            }
        });
    }

    /// Answers a request, after sending what it changed.
    pub(super) fn respond(&mut self, client: ClientId, id: u64, result: Result<Response>) {
        let result = result.map_err(|error| ErrorResponse {
            message: format!("{error:#}"),
        });
        self.send_changes();
        self.send(client, ServerMessage::Response { id, result });
    }
}
