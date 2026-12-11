//! Switching a thread's agent or account (t3code's in-thread provider switch) between turns.

use agentz_protocol::ConnectionId;
use agentz_protocol::accounts::AccountChoice;
use agentz_protocol::agents::{AgentId, InstallState};
use agentz_protocol::thread::{
    ConnectionStatus, HandoffSource, PendingHandoff, ThreadAgent, handoff_budget, switch_handoff,
};
use anyhow::{Context as _, Result};
use projects::ThreadId;
use util::ResultExt as _;

use super::Server;
use super::workspace_requests::new_session_window;
use crate::continuations;

impl Server {
    /// The thread goes on with `agent_id` on `account` ([`Request::SwitchAgent`]): its agent
    /// stops, keeping the conversation, and the new one starts in the session it had in the
    /// thread, if it was there before, or a new one. Its next message brings what that session
    /// hasn't seen ([`switch_handoff`]).
    pub(super) fn switch_agent(
        &mut self,
        thread_id: ThreadId,
        agent_id: AgentId,
        account: AccountChoice,
    ) -> Result<()> {
        let thread = self
            .projects
            .thread(thread_id)
            .context("no such thread")?
            .clone();
        anyhow::ensure!(thread.terminal.is_none(), "a terminal thread has no agent");
        // A subthread agentZ delegated takes another agent as any thread does; one that runs
        // elsewhere or hasn't started has no agent here to switch.
        if let Some(task) = &thread.task {
            anyhow::ensure!(
                !task.is_agents_own(),
                "the agent's own subagent runs on its parent's agent"
            );
            anyhow::ensure!(
                task.runs_on.is_none(),
                "the task runs on another machine; switch it there"
            );
            anyhow::ensure!(
                !task.is_queued(),
                "the task hasn't started yet; switch it once it has"
            );
        }
        anyhow::ensure!(
            self.custom_agents.contains_key(&agent_id)
                || matches!(
                    self.registry.install_state(&agent_id),
                    InstallState::Installed { .. }
                ),
            "{} isn't installed",
            self.agent_name(&agent_id)
        );
        // Its conversation goes on only on an account agentZ keeps.
        let account = self.choose_account(&agent_id, account)?;
        self.runs_on(&agent_id, account)?;
        let to = ThreadAgent {
            agent_id: agent_id.0.to_string(),
            name: self.agent_name(&agent_id).to_string(),
            account,
        };
        let current = thread.agent_id.clone().map(|current| ThreadAgent {
            name: self.agent_name(&AgentId::new(current.clone())).to_string(),
            agent_id: current,
            account: thread.account,
        });
        if current.as_ref().is_some_and(|current| current.is(&to)) {
            return Ok(());
        }
        let connection = ConnectionId::Thread(thread_id);
        // Its conversation is what the new agent is told.
        if !self.threads.contains_key(&thread_id) {
            self.update_thread(connection, |_| {})?;
        }
        let running = self.threads.get(&thread_id).context("no such thread")?;
        anyhow::ensure!(
            !running.is_working(),
            "the thread is working; stop it or wait for it to finish first"
        );
        anyhow::ensure!(
            !(*running.status() == ConnectionStatus::Connecting
                && running.conversation_revision().is_none()
                && thread.session_id.is_some()),
            "the thread is still loading its conversation"
        );
        let pending = running.state.pending_handoffs.clone();
        let tells_everything = pending
            .iter()
            .any(|handoff| handoff.source.tells_everything());
        // A session that was still to be told what it missed has seen only what it saw then,
        // and one whose whole conversation was still to go has seen none of it.
        let seen = if tells_everything {
            0
        } else {
            pending
                .iter()
                .find_map(|handoff| match handoff.source {
                    HandoffSource::Agent { since, .. } => Some(since),
                    _ => None,
                })
                .unwrap_or(running.entries.len())
        };
        let returning =
            self.projects
                .switch_thread_agent(thread_id, to.agent_id.clone(), to.account, seen);
        // The other conversations still go: forks merged back, and a whole conversation this
        // thread hasn't started on yet, which tells the new agent everything.
        let mut handoffs: Vec<PendingHandoff> = pending
            .into_iter()
            .filter(|handoff| !matches!(handoff.source, HandoffSource::Agent { .. }))
            .collect();
        if !tells_everything {
            // From the agent that answered last, which isn't the current one when it was
            // switched to and never answered.
            let from = running
                .state
                .finished_turns
                .iter()
                .rev()
                .find_map(|turn| turn.agent.clone())
                .or(current)
                .unwrap_or_else(|| ThreadAgent {
                    name: running.agent_name().to_string(),
                    ..ThreadAgent::default()
                });
            let since = returning.as_ref().map_or(0, |session| session.seen);
            // Another account of the same agent likely runs the same model, whose window is
            // known; another agent's isn't until its session says.
            let window = (from.agent_id == to.agent_id)
                .then(|| new_session_window(running.state.usage))
                .flatten();
            let budget = handoff_budget(window, 0);
            handoffs.splice(
                0..0,
                switch_handoff(running, thread_id, &thread.title, from, to, since, budget),
            );
        }
        self.stop_agent(thread_id);
        self.tool_sessions
            .retain(|_, session_thread| *session_thread != thread_id);
        continuations::save(&self.data_dir, thread_id, &handoffs).log_err();
        // Starts the new agent, which takes the handoff from its file.
        self.update_thread(connection, |_| {})
    }
}
