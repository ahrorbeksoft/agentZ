//! Threads' agents moved to a new version once it's installed (Settings › Agents' Update, or
//! the registry): each thread whose agent still runs the version it started on restarts on
//! the new one by itself once it's idle, resuming its session, with a divider in its
//! conversation ("Claude Agent updated to 0.34.0"; `design/planned-ui`, topic 12 D).

use agentz_protocol::ConnectionId;
use agentz_protocol::agents::{AgentId, InstallState};
use agentz_protocol::thread::ConnectionStatus;
use gpui_shared_string::SharedString;
use projects::ThreadId;
use util::ResultExt as _;

use super::Server;

impl Server {
    /// The version of the agent installed now: the registry's, or the one a custom agent said
    /// it was when it was last saved.
    pub(super) fn agent_version(&self, agent_id: &AgentId) -> Option<SharedString> {
        if let Some(agent) = self.custom_agents.get(agent_id) {
            let version = agent.info.as_ref()?.version.trim();
            return (!version.is_empty()).then(|| version.to_string().into());
        }
        match self.registry.install_state(agent_id) {
            InstallState::Installed { version, .. } => Some(version),
            _ => None,
        }
    }

    /// Restarts the agent of each idle thread that runs another version than the one
    /// installed now, so it goes on with the new one in the session it had.
    pub(super) fn restart_updated_agents(&mut self) {
        if self.handing_off {
            return;
        }
        let updated: Vec<(ThreadId, AgentId, SharedString)> = self
            .threads
            .iter()
            .filter_map(|(thread_id, thread)| {
                let running = thread.agent_version()?;
                let agent_id = AgentId::new(self.projects.thread(*thread_id)?.agent_id.clone()?);
                let installed = self.agent_version(&agent_id)?;
                (installed != *running).then_some((*thread_id, agent_id, installed))
            })
            .filter(|(thread_id, _, _)| self.is_idle_for_update(*thread_id))
            .collect();
        for (thread_id, agent_id, version) in updated {
            let name = self.agent_name(&agent_id);
            log::info!(
                "restarting the agent of thread {} on {name} {version}",
                thread_id.0
            );
            self.stop_agent(thread_id);
            self.tool_sessions
                .retain(|_, session_thread| *session_thread != thread_id);
            self.mcp_proxy.remove_thread(thread_id);
            self.update_thread(ConnectionId::Thread(thread_id), |thread| {
                thread.mark_agent_updated(&agent_id.0, &name, &version)
            })
            .log_err();
        }
    }

    /// Whether restarting the thread's agent loses nothing: no turn, nothing waiting on the
    /// user or to be sent, no background work or dev server, and its session open (or waiting
    /// for a login).
    fn is_idle_for_update(&self, thread_id: ThreadId) -> bool {
        let Some(thread) = self.threads.get(&thread_id) else {
            return false;
        };
        matches!(
            thread.status(),
            ConnectionStatus::Ready | ConnectionStatus::AuthRequired
        ) && !self.needs_agent(thread_id)
            && !self.has_queued_messages(thread_id)
            && !self.follow_ups.contains_key(&thread_id)
            && !self.agents_server_listens(thread_id)
    }
}
