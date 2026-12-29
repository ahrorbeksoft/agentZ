//! What follows each burst of input: the work a change sets off (deleted threads' agents
//! stopped, tasks finished, queued messages sent), then each client sent what
//! changed in what it watches. Events and answers go out to one client or all from here too.

use collections::HashSet;

use agent_thread::subagent_card_session;
use agentz_protocol::accounts::AccountsUpdate;
use agentz_protocol::{ConnectionId, Event, Response, ServerMessage};
use futures::channel::mpsc;
use projects::ThreadId;

use super::{ClientId, Server};

impl Server {
    /// Sends subscribers what changed since the last call.
    pub(super) fn send_changes(&mut self) {
        // Stop the agents of threads that were deleted, or removed along with their project.
        let projects = &self.projects;
        self.threads
            .retain(|thread_id, _| projects.thread(*thread_id).is_some());
        let threads = &self.threads;
        self.tool_sessions
            .retain(|_, thread_id| threads.contains_key(thread_id));
        self.mcp_proxy
            .retain_threads(|thread_id| threads.contains_key(&thread_id));
        self.mcp_sign_in_waits
            .retain(|wait| threads.contains_key(&wait.thread_id));
        self.saved_transcripts
            .retain(|thread_id, _| threads.contains_key(thread_id));
        self.transcript_saves
            .retain(|thread_id, _| threads.contains_key(thread_id));
        self.agent_connections
            .retain(|thread_id| threads.contains_key(&thread_id));
        self.updates_waiting_for_commands
            .retain(|thread_id| threads.contains_key(&thread_id));
        self.close_orphaned_terminals();
        self.move_threads();
        self.end_orphaned_subagents();
        self.finish_tasks();
        let answers = self.answer_waiting_tool_calls();
        // The setup cards' waits and expiries, before what's changed is sent.
        self.check_setup_cards();
        self.check_accepted_moves();
        // And the app calls' deadlines — a late answer fails its caller here.
        self.check_app_calls();
        self.send_waiting_prompts();
        self.settle_sent_messages();
        self.announce_finished_tasks();
        self.tell_parents_of_questions();
        // Before the queue, whose next message goes to the agent picked while the turn ran.
        self.switch_agents_after_turns();
        // The user's messages before agents'.
        self.send_queued_messages();
        self.send_follow_ups();
        // Once the messages that were due have gone, which keeps their threads busy.
        self.restart_updated_agents();
        self.note_unfinished_work();
        // After the waiting tool calls, which may have started an agent to read its thread.
        self.stop_idle_agents();
        self.schedule_transcript_saves();
        self.projects.save_changes();
        self.refresh_new_git_heads();
        self.refresh_new_favicons();
        // The agent asks for its own subagents in its thread, though it's the subagent that
        // waits: its subthread shows so too.
        let asking_subagents: HashSet<ThreadId> = self
            .threads
            .iter()
            .flat_map(|(thread_id, thread)| {
                thread
                    .state
                    .permission_requests
                    .iter()
                    .filter_map(|request| {
                        let session = subagent_card_session(request.subagent_card.as_ref()?)?;
                        self.subagent_thread(*thread_id, session)
                    })
            })
            .collect();
        for (thread_id, thread) in &self.threads {
            // A task on another machine is as it was there when last asked.
            if self
                .projects
                .thread(*thread_id)
                .is_some_and(|thread| thread.runs_on().is_some())
            {
                continue;
            }
            self.projects.set_thread_blocked(
                *thread_id,
                thread.is_pending_approval() || asking_subagents.contains(thread_id),
            );
            self.projects
                .set_thread_awaiting_input(*thread_id, thread.is_awaiting_input());
            self.projects
                .set_thread_asking_for_secret(*thread_id, thread.has_pending_secret_request());
        }
        // A subthread's end changes its parent's, and a stopped agent's work is over.
        let waiting: Vec<(ThreadId, bool)> = self
            .threads
            .keys()
            .copied()
            .chain(self.projects.waiting_threads())
            .map(|thread_id| (thread_id, self.is_waiting(thread_id)))
            .collect();
        for (thread_id, waiting) in waiting {
            self.projects.set_thread_waiting(thread_id, waiting);
        }
        let projects = &self.projects;
        let login_sessions = &self.login_sessions;
        for client in self.clients.values_mut() {
            client.threads.retain(|connection, _| {
                let is_live = match connection {
                    ConnectionId::Thread(thread_id) => projects.thread(*thread_id).is_some(),
                    ConnectionId::LoginSession(login_session_id) => {
                        login_sessions.contains_key(login_session_id)
                    }
                };
                if !is_live {
                    send_to(
                        &client.outgoing,
                        ServerMessage::Event(Event::ConnectionClosed(*connection)),
                    );
                }
                is_live
            });
            let threads = &client.threads;
            client
                .copies
                .retain(|connection, _| threads.contains_key(connection));
        }

        self.broadcast_projects();
        let registry_changed = std::mem::take(&mut self.registry_changed);
        if registry_changed {
            let registry = self.registry_snapshot();
            if registry != self.registry_sent {
                self.registry_sent = registry.clone();
                self.broadcast(Event::Registry(registry));
            }
        }
        self.sync_skills(registry_changed);
        self.sync_instructions_changed(registry_changed);
        if self.instructions != self.instructions_sent
            || self.instructions_warnings != self.instructions_warnings_sent
        {
            self.instructions_sent = self.instructions.clone();
            self.instructions_warnings_sent = self.instructions_warnings.clone();
            self.broadcast(Event::Instructions {
                settings: self.instructions.clone(),
                warnings: self.instructions_warnings.clone(),
            });
        }
        if self.skills != self.skills_sent {
            self.skills_sent = self.skills.clone();
            self.broadcast(Event::Skills(self.skills.clone()));
        }
        if self.mcp_servers != self.mcp_servers_sent {
            self.mcp_servers_sent = self.mcp_servers.clone();
            let mut mcp_servers = self.mcp_servers.clone();
            for server in &mut mcp_servers {
                server.withhold(&self.stand_ins);
            }
            self.broadcast(Event::McpServers(mcp_servers));
        }
        if self.agent_settings.revision() != self.agent_settings_revision_sent {
            self.agent_settings_revision_sent = self.agent_settings.revision();
            let mut agent_settings = self.agent_settings.all().clone();
            for settings in agent_settings.values_mut() {
                settings.withhold(&self.stand_ins);
            }
            self.broadcast(Event::AgentSettings(agent_settings));
        }
        if self.accounts.revision() != self.accounts_revision_sent {
            self.accounts_revision_sent = self.accounts.revision();
            let mut update = AccountsUpdate::between(&self.accounts_sent, self.accounts.all());
            update.withhold(&self.stand_ins);
            self.accounts_sent = self.accounts.all().clone();
            self.broadcast(Event::Accounts(update));
            // Accounts removed or renamed.
            self.sync_exit_routes();
        }
        if self.machine_icon != self.machine_icon_sent {
            self.machine_icon_sent = self.machine_icon.clone();
            self.broadcast(Event::MachineIcon(self.machine_icon.clone()));
        }
        if self.title_generation != self.title_generation_sent {
            self.title_generation_sent = self.title_generation.clone();
            self.broadcast(Event::TitleGeneration(self.title_generation.clone()));
        }
        self.refresh_storage();
        self.update_node_in_use();
        if self.storage != self.storage_sent {
            self.storage_sent = self.storage.clone();
            self.broadcast(Event::Storage(self.storage.clone()));
        }
        self.send_network_changes();
        if self.artifacts.revision() != self.artifacts_revision_sent {
            self.artifacts_revision_sent = self.artifacts.revision();
            self.broadcast(Event::Artifacts(self.artifacts_snapshot()));
        }
        if std::mem::take(&mut self.activities.changed) {
            self.broadcast(Event::ActivityChanged);
        }

        // Before the changes that follow them.
        self.answer_waiting_subscriptions();
        self.send_thread_changes();

        self.send_terminal_frames();

        // After the changes, as for any other response.
        for (client, id, result) in answers {
            self.send(
                client,
                ServerMessage::Response {
                    id,
                    result: Ok(Response::ToolResult(result)),
                },
            );
        }
    }

    /// Sends session subscribers what changed in the projects since they were last sent them.
    pub(super) fn broadcast_projects(&mut self) {
        if self.projects.revision() == self.projects_revision_sent {
            return;
        }
        self.projects_revision_sent = self.projects.revision();
        let projects = self.projects.client_snapshot();
        let mut update = self.projects_sent.update_to(&projects);
        self.projects_log
            .note(&mut update, self.projects_revision_sent);
        self.projects_sent = projects;
        self.broadcast(Event::Projects(update));
    }

    pub(super) fn broadcast(&self, event: Event) {
        for client in self.clients.values() {
            if client.subscribed_to_session {
                send_to(&client.outgoing, ServerMessage::Event(event.clone()));
            }
        }
    }

    pub(super) fn send(&self, client: ClientId, message: ServerMessage) {
        if let Some(client) = self.clients.get(&client) {
            send_to(&client.outgoing, message);
        }
    }
}

/// Fails only once the client has disconnected, which the server hears about separately.
pub(super) fn send_to(outgoing: &mpsc::UnboundedSender<ServerMessage>, message: ServerMessage) {
    outgoing.unbounded_send(message).ok();
}
