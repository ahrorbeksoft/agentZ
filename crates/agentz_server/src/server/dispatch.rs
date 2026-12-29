//! The server's loop: what arrives in its inbox (clients, requests, agents' and terminals'
//! messages, background results) handled one at a time, and each request routed to the code
//! for it.

use std::future::Future;
use std::path::PathBuf;

use agentz_protocol::{
    AgentSettingsChange, ConnectionId, ErrorResponse, Request, Response, ServerMessage,
};
use anyhow::{Context as _, Result, anyhow};
use collections::{HashMap, HashSet};
use futures::StreamExt as _;
use futures::channel::mpsc;

use crate::machine_kind;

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

    fn handle(&mut self, input: Input) {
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
                request:
                    Request::CallTool {
                        caller,
                        name,
                        arguments,
                    },
            } => self.call_tool(client, id, caller, name, arguments),
            Input::Request {
                client,
                id,
                request: Request::ThreadDiff { thread_id, scope },
            } => self.thread_diff(client, id, thread_id, scope),
            Input::Request {
                client,
                id,
                request: Request::ThreadChanges { thread_id, scope },
            } => self.thread_changes(client, id, thread_id, scope),
            Input::Request {
                client,
                id,
                request: Request::SubscribeThread(connection),
            } => self.subscribe_thread(client, id, connection),
            Input::Request {
                client,
                id,
                request:
                    Request::ResumeThread {
                        connection,
                        copy,
                        revision,
                    },
            } => self.resume_thread(client, id, connection, copy, revision),
            Input::Request {
                client,
                id,
                request:
                    Request::HandOff {
                        stop_running_turns,
                        executable,
                    },
            } => self.update_server(client, id, stop_running_turns, executable),
            Input::Request {
                client,
                id,
                request: Request::RestoreCheckpoint { thread_id, scope },
            } => self.restore_checkpoint(client, id, thread_id, scope),
            Input::Request {
                client,
                id,
                request:
                    Request::UndoRevert {
                        thread_id,
                        scope,
                        discard_changes,
                    },
            } => self.undo_revert(client, id, thread_id, scope, discard_changes),
            Input::Request {
                client,
                id,
                request:
                    Request::EditMessage {
                        thread_id,
                        entry,
                        prompt,
                        put_files_back,
                    },
            } => self.edit_message(client, id, thread_id, entry, prompt, put_files_back, None),
            Input::Request {
                client,
                id,
                request: Request::ChangesSinceMessage { thread_id, entry },
            } => self.changes_since_message(client, id, thread_id, entry),
            Input::Request {
                client,
                id,
                request:
                    request @ (Request::ListBranches { .. }
                    | Request::SwitchBranch { .. }
                    | Request::GitCommit { .. }
                    | Request::GitPush { .. }
                    | Request::StopGitPush { .. }),
            } => self.git_request(client, id, request),
            Input::Request {
                client,
                id,
                request: Request::ListAgentSessions { agent_id, account },
            } => self.list_agent_sessions(client, id, agent_id, account),
            Input::Request {
                client,
                id,
                request: Request::UseLimitReset { agent_id, account },
            } => self.use_limit_reset(client, id, agent_id, account),
            Input::Request {
                client,
                id,
                request:
                    Request::Authenticate {
                        connection,
                        method_id,
                        meta,
                    },
            } => self.authenticate(client, id, connection, method_id, meta),
            Input::Request {
                client,
                id,
                request: Request::ListFiles(of),
            } => self.list_files(client, id, of),
            Input::Request {
                client,
                id,
                request: Request::ExistingFiles(paths),
            } => self.existing_files(client, id, paths),
            Input::Request {
                client,
                id,
                request: Request::FileChanges { thread_id, path },
            } => self.file_changes(client, id, thread_id, path),
            Input::Request {
                client,
                id,
                request: Request::FileStatuses(of),
            } => self.file_statuses(client, id, of),
            Input::Request {
                client,
                id,
                request: Request::MentionedThread(thread_id),
            } => self.read_mentioned_thread(client, id, thread_id),
            Input::Request {
                client,
                id,
                request: Request::ThreadMarkdown(thread_id),
            } => self.read_thread_markdown(client, id, thread_id),
            Input::Request {
                client,
                id,
                request: Request::ProjectFavicon(project_id),
            } => self.project_favicon(client, id, project_id),
            Input::Request {
                client,
                id,
                request: Request::RegenerateTitle(thread_id),
            } => self.regenerate_title(client, id, thread_id),
            Input::Request {
                client,
                id,
                request:
                    Request::CleanUpDictation {
                        text,
                        instructions,
                        generation,
                    },
            } => self.clean_up_dictation(client, id, text, instructions, generation),
            Input::Request {
                client,
                id,
                request: Request::ProjectImageFiles(project_id),
            } => self.project_image_files(client, id, project_id),
            Input::Request {
                client,
                id,
                request: Request::SaveCustomAgent(change),
            } => self.save_custom_agent(client, id, change),
            Input::Request {
                client,
                id,
                request: Request::ClearStorage(cache),
            } => self.clear_storage(client, id, cache),
            Input::Request {
                client,
                id,
                request: Request::CleanUpNow,
            } => self.clean_up_now(client, id),
            Input::Request {
                client,
                id,
                request: Request::CleanBuildOutput(path),
            } => self.clean_build_output(client, id, path),
            Input::Request {
                client,
                id,
                request:
                    request @ (Request::AddAttachment { .. }
                    | Request::CopyAttachment { .. }
                    | Request::Attachment { .. }
                    | Request::ImageFile { .. }
                    | Request::UploadFile { .. }
                    | Request::ReadUploadedFile { .. }),
            } => self.attachment_request(client, id, request),
            Input::Request {
                client,
                id,
                request: Request::StopLocalServer { pid },
            } => self.stop_local_server(client, id, pid),
            Input::Request {
                client,
                id,
                request: request @ (Request::UsageStats(_) | Request::SetModelPrice { .. }),
            } => self.usage_stats_request(client, id, request),
            Input::Request {
                client,
                id,
                request: Request::ReplacedEntries { thread_id, made_at },
            } => self.replaced_entries(client, id, thread_id, made_at),
            Input::Request {
                client,
                id,
                request: Request::SearchMessages(search),
            } => self.search_messages(client, id, search),
            Input::Respond { client, id, result } => {
                self.send(client, ServerMessage::Response { id, result })
            }
            Input::PageAsk(ask) => self.answer_page_ask(ask),
            Input::Request {
                client,
                id,
                request: Request::Network(request),
            } => self.network_request(client, id, request),
            Input::Request {
                client,
                id,
                request: Request::BrowserFiles(request),
            } => self.browser_files_request(client, id, request),
            Input::Request {
                client,
                id,
                request: Request::AccountSync(request),
            } => self.account_sync_request(client, id, request),
            Input::Request {
                client,
                id,
                request: Request::MoveThread(request),
            } => self.move_thread_request(client, id, request),
            Input::Request {
                client,
                id,
                request: Request::CloneProject { url, path },
            } => self.clone_project(client, id, url, path),
            Input::Request {
                client,
                id,
                request: Request::McpSignIn(request),
            } => self.mcp_sign_in_request(client, id, request),
            Input::Run(then) => then(self),
            Input::Request {
                client,
                id,
                request:
                    request @ (Request::CreateThread { .. }
                    | Request::CreateTerminalThread { .. }
                    | Request::CreateWorkspacesThread { .. }
                    | Request::ProjectGit(_)
                    | Request::FolderGit(_)
                    | Request::FetchOrigin(_)
                    | Request::RemoveWorkspace { .. }
                    | Request::SyncWorkspace { .. }
                    | Request::BringBackWorkspace { .. }),
            } => self.workspace_request(client, id, request),
            Input::Request {
                client,
                id,
                request:
                    Request::CompleteSetupLogin {
                        thread_id,
                        id: card_id,
                        address,
                    },
            } => self.complete_setup_login(client, id, thread_id, card_id, address),
            Input::Request {
                client,
                id,
                request:
                    Request::CompleteLoginPage {
                        connection,
                        address,
                    },
            } => self.complete_login_page(client, id, connection, address),
            Input::Request {
                client,
                id,
                request: Request::RunApprovedTool { name, arguments },
            } => self.run_approved_tool(client, id, name, arguments),
            Input::Request {
                client,
                id,
                request:
                    Request::AnswerSecretRequest {
                        connection,
                        request,
                        answer,
                    },
            } => self.take_secret_answer(client, id, connection, request, answer),
            Input::Request {
                client,
                id,
                request: Request::SubscribeTerminal(key),
            } => self.subscribe_terminal(client, id, key),
            Input::Request {
                client,
                id,
                request: Request::RepoSkills { action },
            } => self.repo_skill_request(client, id, action),
            Input::Request {
                client,
                id,
                request: Request::ProjectSkills(project_id),
            } => self.project_skills_request(client, id, project_id),
            Input::Request {
                client,
                id,
                request: Request::BrowseDirectories { partial_path },
            } => self.spawn_then(
                async move {
                    tokio::task::spawn_blocking(move || crate::directories::browse(&partial_path))
                        .await
                        .map_err(anyhow::Error::from)
                        .and_then(|listing| listing)
                },
                move |server, listing| {
                    server.respond(client, id, listing.map(Response::Directories))
                },
            ),
            Input::Request {
                client,
                id,
                request,
            } => {
                let result = self
                    .handle_request(client, request)
                    .map_err(|error| ErrorResponse {
                        message: format!("{error:#}"),
                    });
                // What the request changed goes first, so a client that hears back from, say,
                // `CreateThread` already has the thread.
                self.send_changes();
                self.send(client, ServerMessage::Response { id, result });
            }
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
                let thread = match connection {
                    ConnectionId::Thread(id) => self.threads.get_mut(&id),
                    ConnectionId::LoginSession(id) => self
                        .login_sessions
                        .get_mut(&id)
                        .map(|login_session| &mut login_session.thread),
                };
                // Otherwise the thread was deleted or the login session closed.
                if let Some(thread) = thread {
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
            // Handled by `subscribe_thread`, since it may answer once the transcript is in.
            Request::SubscribeThread(_) | Request::ResumeThread { .. } => {
                Err(anyhow!("subscriptions are handled separately"))
            }
            Request::ThreadEntries {
                connection,
                before,
                from,
            } => self.thread_entries(client, connection, before, from),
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

            Request::AddProject { path } => {
                // Typed on another machine, so it may not exist here.
                // Collecting the components drops a trailing `/` left by completion.
                let path: PathBuf = crate::directories::expand_home(&path)
                    .components()
                    .collect();
                if !path.is_dir() {
                    return Err(anyhow!("{} isn't a folder here", path.display()));
                }
                let project = self.projects.add_project(path);
                self.refresh_repositories();
                Ok(Response::ProjectAdded(project))
            }
            Request::SetProjectName { project_id, name } => {
                self.projects.set_project_name(project_id, &name);
                Ok(Response::Ok)
            }
            Request::SetProjectIcon { project_id, icon } => {
                self.projects.set_project_icon(project_id, icon);
                Ok(Response::Ok)
            }
            Request::RemoveProject(project_id) => {
                self.ensure_no_moves_in(project_id)?;
                let threads = self
                    .projects
                    .threads()
                    .iter()
                    .filter(|thread| thread.project_id == project_id)
                    .map(|thread| thread.id)
                    .collect::<Vec<_>>();
                for thread_id in &threads {
                    self.drop_workspace_setup(*thread_id);
                    self.queues.remove(*thread_id);
                    self.message_ids.forget_thread(*thread_id);
                }
                self.delete_attachments(threads.clone());
                self.delete_checkpoints(threads);
                self.projects.remove_project(project_id);
                Ok(Response::Ok)
            }
            Request::SetThreadOrder(order) => {
                self.projects.set_thread_order(order);
                Ok(Response::Ok)
            }
            Request::ToggleArchivedExpanded => {
                self.projects.toggle_archived_expanded();
                Ok(Response::Ok)
            }
            Request::ToggleWorkspacesExpanded => {
                self.projects.toggle_workspaces_expanded();
                Ok(Response::Ok)
            }
            Request::MoveToAgents(thread_id) => {
                self.move_to_agents(thread_id)?;
                Ok(Response::Ok)
            }

            Request::RenameThread { thread_id, title } => {
                self.existing_thread(thread_id)?;
                // An agent that keeps session titles has the new one too, as in Zed.
                if let Some(thread) = self.threads.get_mut(&thread_id)
                    && !thread.is_paused()
                    && !title.trim().is_empty()
                {
                    thread.set_title(title.clone());
                }
                self.projects.set_custom_title(thread_id, title);
                Ok(Response::Ok)
            }
            Request::ArchiveThread(thread_id) => {
                self.existing_thread(thread_id)?;
                self.projects.archive_thread(thread_id);
                self.thread_archived();
                Ok(Response::Ok)
            }
            Request::UnarchiveThread(thread_id) => {
                self.existing_thread(thread_id)?;
                self.projects.unarchive_thread(thread_id);
                Ok(Response::Ok)
            }
            Request::PinThread {
                thread_id,
                order_key,
            } => {
                self.existing_thread(thread_id)?;
                self.projects.pin_thread(thread_id, order_key)?;
                Ok(Response::Ok)
            }
            Request::UnpinThread(thread_id) => {
                self.existing_thread(thread_id)?;
                self.projects.unpin_thread(thread_id);
                Ok(Response::Ok)
            }
            Request::SnoozeThread { thread_id, until } => {
                self.existing_thread(thread_id)?;
                self.projects.snooze_thread(thread_id, until)?;
                Ok(Response::Ok)
            }
            Request::KeepSnoozed(thread_id) => {
                self.existing_thread(thread_id)?;
                self.projects.keep_snoozed(thread_id);
                Ok(Response::Ok)
            }
            Request::WakeThread(thread_id) => {
                self.existing_thread(thread_id)?;
                self.projects.wake_thread(thread_id);
                Ok(Response::Ok)
            }
            Request::ReorderThreads { section, keys } => {
                self.projects.set_order_keys(section, keys)?;
                Ok(Response::Ok)
            }
            Request::DeleteThread(thread_id) => {
                self.existing_thread(thread_id)?;
                self.delete_thread(thread_id);
                Ok(Response::Ok)
            }
            Request::SetUnsentText {
                thread_id,
                text,
                mentions,
            } => {
                self.existing_thread(thread_id)?;
                self.projects.set_unsent_text(thread_id, text, mentions);
                // A draft emptied elsewhere goes, like one left empty.
                self.sweep_drafts();
                Ok(Response::Ok)
            }
            Request::PlanWorkspace { thread_id, plan } => self.plan_workspace(thread_id, plan),
            Request::RetryWorkspaceSetup(thread_id) => self.retry_workspace_setup(thread_id),
            Request::UseLocal(thread_id) => self.use_local(thread_id),
            Request::DropHandoff {
                connection,
                made_at,
            } => {
                self.update_thread(connection, |thread| thread.drop_handoff(made_at))?;
                Ok(Response::Ok)
            }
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
            Request::ForkThread { thread_id, entry } => {
                Ok(Response::ThreadCreated(self.fork_thread(thread_id, entry)?))
            }
            Request::ForkSubchat {
                thread_id,
                prompt,
                draft,
            } => Ok(Response::ThreadCreated(
                self.fork_subchat(thread_id, prompt, draft)?,
            )),
            Request::MergeBack(thread_id) => {
                self.merge_back(thread_id)?;
                Ok(Response::Ok)
            }
            Request::SwitchAgent {
                thread_id,
                agent_id,
                account,
                config_options,
            } => {
                self.switch_agent(thread_id, agent_id, account, config_options)?;
                Ok(Response::Ok)
            }

            Request::Prompt {
                connection,
                prompt,
                message_id,
            } => self.user_prompt(connection, prompt, message_id, false),
            Request::Cancel(connection) => {
                let is_stopped = match connection {
                    ConnectionId::Thread(thread_id) => {
                        self.stop_requested(thread_id);
                        self.stop_workspace_setup(thread_id)
                            || self.stop_subagent(thread_id)
                            || self.stop_waiting_task(thread_id)
                    }
                    ConnectionId::LoginSession(_) => false,
                };
                if !is_stopped {
                    if let ConnectionId::Thread(thread_id) = connection {
                        self.close_stopped_turns_secrets(thread_id);
                    }
                    self.update_thread(connection, |thread| thread.cancel())?;
                }
                Ok(Response::Ok)
            }
            Request::CancelWithSubthreads(connection) => {
                if let ConnectionId::Thread(thread_id) = connection {
                    self.cancel_subthreads(thread_id);
                    self.stop_workspace_setup(thread_id);
                    self.close_stopped_turns_secrets(thread_id);
                }
                self.update_thread(connection, |thread| thread.cancel())?;
                Ok(Response::Ok)
            }
            request @ (Request::QueueMessage { .. }
            | Request::RemoveQueuedMessage { .. }
            | Request::UpdateQueuedMessage { .. }
            | Request::SteerQueuedMessage { .. }
            | Request::SendQueuedMessageNow { .. }
            | Request::ClearQueue(_)) => self.queue_request(request),
            Request::AddAttachment { .. }
            | Request::CopyAttachment { .. }
            | Request::Attachment { .. }
            | Request::ImageFile { .. }
            | Request::UploadFile { .. }
            | Request::ReadUploadedFile { .. } => {
                Err(anyhow!("attachments are handled separately"))
            }
            Request::RespondToPermission {
                connection,
                tool_call_id,
                option_id,
            } => {
                self.update_thread(connection, |thread| {
                    thread.respond_to_permission(&tool_call_id, option_id)
                })?;
                Ok(Response::Ok)
            }
            Request::CancelToolCall {
                connection,
                tool_call_id,
            } => {
                self.update_thread(connection, |thread| thread.cancel_tool_call(&tool_call_id))?;
                Ok(Response::Ok)
            }
            Request::SetConfigOption {
                connection,
                config_id,
                value,
            } => {
                self.choose_config_option(connection, config_id, value, false)?;
                Ok(Response::Ok)
            }
            Request::SetMode {
                connection,
                mode_id,
            } => {
                self.update_thread(connection, |thread| thread.set_mode(mode_id))?;
                Ok(Response::Ok)
            }
            Request::ClearPlan(connection) => {
                self.update_thread(connection, |thread| thread.clear_plan())?;
                Ok(Response::Ok)
            }
            Request::Authenticate { .. } => Err(anyhow!("logging in is handled separately")),
            Request::CancelAuthentication(connection) => {
                self.update_thread(connection, |thread| thread.cancel_authentication())?;
                Ok(Response::Ok)
            }
            Request::RespondToElicitation {
                connection,
                elicitation,
                action,
            } => {
                self.update_thread(connection, |thread| {
                    thread.respond_to_elicitation(elicitation, action)
                })?;
                Ok(Response::Ok)
            }
            Request::AnswerSecretRequest { .. } => {
                Err(anyhow!("answering a secret is handled separately"))
            }
            Request::SaveMessageSecret { connection, value } => {
                self.save_message_secret(connection, &value)
            }
            Request::DeleteSecretFiles {
                connection,
                request,
            } => {
                self.delete_secret_files(connection, request);
                Ok(Response::Ok)
            }
            Request::DismissElicitation {
                connection,
                elicitation,
            } => {
                self.update_thread(connection, |thread| thread.dismiss_elicitation(elicitation))?;
                Ok(Response::Ok)
            }
            Request::UnreadableFilesSeen => {
                self.unreadable_files.clear();
                Ok(Response::Ok)
            }
            Request::DismissNotice { connection, notice } => {
                self.update_thread(connection, |thread| thread.dismiss_notice(notice))?;
                Ok(Response::Ok)
            }
            Request::TerminalLogin {
                connection,
                method_id,
            } => {
                self.client(client)?;
                self.note_login_start(connection, client);
                self.start_terminal_login(connection, method_id)?;
                Ok(Response::Ok)
            }
            Request::OpenLoginPage { connection, url } => {
                let in_terminal_login = self.terminal_login_runs(connection);
                let for_clients = self.login_pages_to_clients(connection);
                // Only a connection that's running: this mustn't start a thread's agent.
                let runs = match connection {
                    ConnectionId::Thread(thread_id) => self.threads.contains_key(&thread_id),
                    ConnectionId::LoginSession(login_session_id) => {
                        self.login_sessions.contains_key(&login_session_id)
                    }
                };
                if !runs {
                    return Err(anyhow!("the agent isn't running"));
                }
                self.update_thread(connection, |thread| {
                    thread.open_login_page(url.into(), in_terminal_login, for_clients)
                })?
                .map_err(|error| anyhow!(error))?;
                Ok(Response::Ok)
            }
            Request::Reauthenticate(connection) => {
                self.update_thread(connection, |thread| thread.reauthenticate())?;
                Ok(Response::Ok)
            }
            Request::Logout(connection) => {
                self.logout(connection)?;
                Ok(Response::Ok)
            }
            Request::RetrySession(connection) => {
                self.update_thread(connection, |thread| thread.retry_session())?;
                Ok(Response::Ok)
            }
            Request::RetryMessage(connection) => {
                self.retry_message(connection)?;
                Ok(Response::Ok)
            }
            Request::Reload(connection) => {
                self.update_thread(connection, |thread| thread.reload())?;
                if let ConnectionId::LoginSession(login_session_id) = connection {
                    self.check_login_session_with_command(login_session_id);
                }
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
            Request::SaveCustomAgent(_) => Err(anyhow!("saving an agent is handled separately")),
            Request::RemoveCustomAgent(agent_id) => self.remove_custom_agent(&agent_id),
            Request::AgentIcons(ids) => Ok(Response::AgentIcons(
                ids.iter()
                    .filter_map(|id| self.registry.icon(id).cloned())
                    .collect(),
            )),
            Request::UpdateAgentSettings {
                agent_id,
                account,
                change,
            } => {
                if let Some(id) = account {
                    self.accounts
                        .get(&agent_id)
                        .account(id)
                        .context("there's no such account")?;
                }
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
            Request::RepoSkills { .. } | Request::ProjectSkills(_) => {
                Err(anyhow!("skills' slow requests are handled separately"))
            }
            Request::SetInstructions(settings) => {
                self.set_instructions(settings)?;
                Ok(Response::Ok)
            }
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
            Request::ListAgentSessions { .. } => {
                Err(anyhow!("listing sessions is handled separately"))
            }
            Request::UseLimitReset { .. } => {
                Err(anyhow!("using a limit reset is handled separately"))
            }
            Request::ListFiles(_) => Err(anyhow!("listing files is handled separately")),
            Request::ExistingFiles(_) => Err(anyhow!("files are looked for separately")),
            Request::FileStatuses(_) => Err(anyhow!("files' statuses are read separately")),
            Request::MentionedThread(_) => Err(anyhow!("mentioned threads are read separately")),
            Request::ThreadMarkdown(_) => Err(anyhow!("threads' Markdown is read separately")),
            Request::ProjectFavicon(_) => Err(anyhow!("favicons are handled separately")),
            Request::RegenerateTitle(_) => {
                Err(anyhow!("regenerating titles is handled separately"))
            }
            Request::CleanUpDictation { .. } => {
                Err(anyhow!("cleaning up dictations is handled separately"))
            }
            Request::ClearStorage(_) => Err(anyhow!("clearing storage is handled separately")),
            Request::UsageStats(_) | Request::SetModelPrice { .. } => {
                Err(anyhow!("Stats requests are handled separately"))
            }
            Request::CleanUpNow => Err(anyhow!("cleaning up is handled separately")),
            Request::SearchMessages(_) => Err(anyhow!("searching messages is handled separately")),
            Request::CleanBuildOutput(_) => {
                Err(anyhow!("cleaning build output is handled separately"))
            }
            Request::StopLocalServer { .. } => {
                Err(anyhow!("stopping local servers is handled separately"))
            }
            Request::SetCleanupRules(rules) => {
                self.set_cleanup_rules(rules)?;
                Ok(Response::Ok)
            }
            Request::ProjectImageFiles(_) => {
                Err(anyhow!("listing image files is handled separately"))
            }

            Request::Ping => Ok(Response::Ok),
            Request::ServerStatus => Ok(Response::ServerStatus(self.server_status())),
            Request::TerminalShells => Ok(Response::TerminalShells(self.terminal_shells())),
            Request::SetTerminalShell(shell) => {
                Ok(Response::TerminalShells(self.set_terminal_shell(shell)?))
            }
            Request::Shutdown => {
                self.stopping = true;
                Ok(Response::Ok)
            }
            Request::HandOff { .. } => Err(anyhow!("updating is handled separately")),
            Request::ListTools { caller } => Ok(Response::Tools(self.tool_definitions(caller))),
            Request::SetMachineIcon(icon) => {
                machine_kind::save_choice(&self.data_dir.join("machine.json"), icon.clone())?;
                self.machine_icon.chosen = icon;
                Ok(Response::Ok)
            }
            Request::SetTitleGeneration(settings) => self.set_title_generation(settings),
            Request::SetPeers(peers) => {
                self.client(client)?;
                // The peers list is the app's relay registry: only it registers, so no
                // other kind can make itself the relay calls land on.
                anyhow::ensure!(self.client_is_app(client), "only the app sends its peers");
                self.relays.set_peers(client, peers);
                // A project just combined shows how it stands without waiting for the next read.
                self.refresh_copy_statuses();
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
            // Handled by `call_tool`, `thread_diff` and `workspace_request`, since they may answer
            // later.
            Request::CallTool { .. } => Err(anyhow!("tool calls are handled separately")),
            Request::ThreadDiff { .. }
            | Request::ThreadChanges { .. }
            | Request::FileChanges { .. }
            | Request::RestoreCheckpoint { .. }
            | Request::UndoRevert { .. } => Err(anyhow!("diffs are handled separately")),
            Request::EditMessage { .. } | Request::ChangesSinceMessage { .. } => {
                Err(anyhow!("edits are handled separately"))
            }
            Request::ListBranches { .. }
            | Request::SwitchBranch { .. }
            | Request::GitCommit { .. }
            | Request::GitPush { .. }
            | Request::StopGitPush { .. } => Err(anyhow!("git requests are handled separately")),
            request @ (Request::StartTerminal(_)
            | Request::UnsubscribeTerminal(_)
            | Request::TerminalInput { .. }
            | Request::TerminalSelectionText(_)
            | Request::FindInTerminal { .. }
            | Request::RestartTerminal(_)
            | Request::CloseTerminal(_)) => self.terminal_request(client, request),
            Request::CreateThread { .. }
            | Request::CreateTerminalThread { .. }
            | Request::CreateWorkspacesThread { .. }
            | Request::ProjectGit(_)
            | Request::FolderGit(_)
            | Request::FetchOrigin(_)
            | Request::RemoveWorkspace { .. }
            | Request::SyncWorkspace { .. }
            | Request::BringBackWorkspace { .. } => {
                Err(anyhow!("workspace requests are handled separately"))
            }
            Request::BrowseDirectories { .. } => Err(anyhow!("browsing is handled separately")),
            Request::Artifact(request) => self
                .artifact_request(request)
                .map(Response::Artifact)
                .map_err(|error| anyhow!(error)),
            Request::DeleteArtifact(id) => {
                self.delete_artifact(id)?;
                Ok(Response::Ok)
            }
            Request::SetPageTheme(theme) => {
                self.set_page_theme(theme);
                Ok(Response::Ok)
            }
            Request::SetAutoArchive(days) => {
                self.set_auto_archive(days)?;
                Ok(Response::Ok)
            }
            Request::SetSubthreadLimit(limit) => {
                self.set_subthread_limit(limit)?;
                Ok(Response::Ok)
            }
            // What may change without asking is the user's to say, never an agent's.
            Request::SetAlwaysAllowedTools(tools) => {
                anyhow::ensure!(
                    self.client_is_app(client),
                    "only the app sets what changes without asking"
                );
                self.set_always_allowed_tools(tools)?;
                Ok(Response::Ok)
            }
            Request::SetModelPreferences(preferences) => {
                self.set_model_preferences(preferences)?;
                Ok(Response::Ok)
            }
            Request::SetAcpV2(acp_v2) => {
                self.set_acp_v2(acp_v2)?;
                Ok(Response::Ok)
            }
            Request::SetPromptSuggestions(prompt_suggestions) => {
                self.set_prompt_suggestions(prompt_suggestions)?;
                Ok(Response::Ok)
            }
            Request::SetNativeSubagents(native_subagents) => {
                self.set_native_subagents(native_subagents)?;
                Ok(Response::Ok)
            }
            Request::SetContinueAfterRestarts(enabled) => {
                self.set_continue_after_restarts(enabled)?;
                Ok(Response::Ok)
            }
            Request::SetApproveInBypass(approve) => {
                self.set_approve_in_bypass(approve)?;
                Ok(Response::Ok)
            }
            Request::SetDesignDefaults(settings) => {
                self.set_design_defaults(settings)?;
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
            Request::ReplacedEntries { .. }
            | Request::Network(_)
            | Request::BrowserFiles(_)
            | Request::AccountSync(_)
            | Request::MoveThread(_)
            | Request::CloneProject { .. }
            | Request::CompleteSetupLogin { .. }
            | Request::CompleteLoginPage { .. }
            | Request::SubscribeTerminal(_)
            | Request::RunApprovedTool { .. }
            | Request::McpSignIn(_) => Err(anyhow!("this request is handled before the others")),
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

    /// Answers a request, after sending what it changed.
    pub(super) fn respond(&mut self, client: ClientId, id: u64, result: Result<Response>) {
        let result = result.map_err(|error| ErrorResponse {
            message: format!("{error:#}"),
        });
        self.send_changes();
        self.send(client, ServerMessage::Response { id, result });
    }
}
