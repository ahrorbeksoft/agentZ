//! Switching a thread's agent or account (t3code's in-thread provider switch): at once
//! between turns, or once the running turn ends when picked while it runs.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::ConnectionId;
use agentz_protocol::accounts::AccountChoice;
use agentz_protocol::agents::{AgentId, InstallState};
use agentz_protocol::thread::{
    ConnectionStatus, Entry, HandoffSource, PendingHandoff, ThreadAgent, compacted_handoff,
    handoff_budget, switch_handoff,
};
use anyhow::{Context as _, Result};
use projects::{NextAgent, ThreadId};
use util::ResultExt as _;

use super::Server;
use super::workspace_requests::new_session_window;
use crate::continuations;

impl Server {
    /// The thread goes on with `agent_id` on `account` ([`Request::SwitchAgent`]): its agent
    /// stops, keeping the conversation, and the new one starts in the session it had in the
    /// thread, if it was there before, or a new one. Its next message brings what that session
    /// hasn't seen ([`switch_handoff`]). While a turn runs, the turn goes on with the agent it
    /// started on, and the switch waits for it to end ([`projects::Thread::next_agent`],
    /// `design/composer-subthreads` topic 4 A).
    pub(super) fn switch_agent(
        &mut self,
        thread_id: ThreadId,
        agent_id: AgentId,
        account: AccountChoice,
        config_options: projects::ConfigValueChoices,
    ) -> Result<()> {
        let thread = self
            .projects
            .thread(thread_id)
            .context("no such thread")?
            .clone();
        anyhow::ensure!(thread.terminal.is_none(), "a terminal thread has no agent");
        // A subthread agentZ delegated takes another agent as any thread does
        // (`design/composer-subthreads`, topic 9 A); one that runs elsewhere has no agent here
        // to switch.
        if let Some(task) = &thread.task {
            anyhow::ensure!(
                !task.is_agents_own(),
                "the agent's own subagent runs on its parent's agent"
            );
            anyhow::ensure!(
                task.runs_on.is_none(),
                "the task runs on another machine; switch it there"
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
        // Its conversation goes on only on an account agentZ keeps. A paused account takes no
        // switch, but a thread already on it keeps it, so picking it again changes nothing.
        let is_own_account = thread.agent_id.as_deref() == Some(&*agent_id.0)
            && matches!(account, AccountChoice::Account(id) if thread.account == Some(id))
            && self.is_paused(&agent_id, thread.account);
        let account = if is_own_account {
            thread.account
        } else {
            self.choose_account(&agent_id, account)?
        };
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
        // The agent the turn runs on, picked again, takes no switch once it ends.
        if current.as_ref().is_some_and(|current| current.is(&to)) {
            self.projects.set_next_agent(thread_id, None);
            return Ok(());
        }
        if self
            .threads
            .get(&thread_id)
            .is_some_and(|running| running.is_working())
        {
            self.projects.set_next_agent(
                thread_id,
                Some(NextAgent {
                    agent_id: to.agent_id,
                    account: to.account,
                    config_options,
                }),
            );
            return Ok(());
        }
        let connection = ConnectionId::Thread(thread_id);
        // Its conversation is what the new agent is told.
        if !self.threads.contains_key(&thread_id) {
            self.update_thread(connection, |_| {})?;
        }
        let running = self.threads.get(&thread_id).context("no such thread")?;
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
                    HandoffSource::Agent { since, .. } | HandoffSource::Moved { since, .. } => {
                        Some(since)
                    }
                    _ => None,
                })
                .unwrap_or(running.entries.len())
        };
        // The latest finished compaction retires the sessions from before it: going back to
        // one starts a new session from the thread as it stands after it
        // (`design/upstream-features/`, topic 13 B).
        let compacted_at = running.entries.iter().rposition(|entry| {
            matches!(entry, Entry::Compaction(compaction)
                if compaction.status == acp::CompactionStatus::Completed)
        });
        let returning = self.projects.switch_thread_agent(
            thread_id,
            to.agent_id.clone(),
            to.account,
            seen,
            compacted_at,
        );
        let retired = returning.is_none()
            && self
                .projects
                .has_retired_session(thread_id, &to.agent_id, to.account);
        // The other conversations still go: forks merged back, and a whole conversation this
        // thread hasn't started on yet, which tells the new agent everything.
        let mut handoffs: Vec<PendingHandoff> = pending
            .into_iter()
            .filter(|handoff| {
                handoff.source.tells_everything()
                    || !matches!(
                        handoff.source,
                        HandoffSource::Agent { .. } | HandoffSource::Moved { .. }
                    )
            })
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
            let handoff = match compacted_at.filter(|_| retired) {
                Some(compaction) => compacted_handoff(
                    running,
                    thread_id,
                    &thread.title,
                    from,
                    to,
                    compaction,
                    budget,
                ),
                None => switch_handoff(running, thread_id, &thread.title, from, to, since, budget),
            };
            handoffs.splice(0..0, handoff);
        }
        if config_options.is_empty() {
            self.pending_session_choices.remove(&thread_id);
        } else {
            self.pending_session_choices
                .insert(thread_id, config_options);
        }
        self.stop_agent(thread_id);
        self.tool_sessions
            .retain(|_, session_thread| *session_thread != thread_id);
        self.mcp_proxy.remove_thread(thread_id);
        continuations::save(&self.data_dir, thread_id, &handoffs).log_err();
        // Starts the new agent, which takes the handoff from its file.
        self.update_thread(connection, |_| {})
    }

    /// Makes the switches picked while turns ran, once each turn has ended
    /// ([`projects::Thread::next_agent`]): the next message, a queued one too, goes to the new
    /// agent with what it hasn't seen.
    pub(super) fn switch_agents_after_turns(&mut self) {
        let due: Vec<(ThreadId, NextAgent)> = self
            .projects
            .threads()
            .iter()
            .filter_map(|thread| Some((thread.id, thread.next_agent.clone()?)))
            .filter(|(thread_id, _)| {
                !self
                    .threads
                    .get(thread_id)
                    .is_some_and(|running| running.is_working())
                    // A message steered in belongs to the agent whose turn it stopped. Only
                    // once it has gone does the switch take the messages still queued behind it.
                    && !self.queues.is_steering(*thread_id)
            })
            .collect();
        for (thread_id, next) in due {
            // Made once: a switch that fails leaves the thread with its agent.
            self.projects.set_next_agent(thread_id, None);
            let agent_id = AgentId::new(next.agent_id);
            self.switch_agent(
                thread_id,
                agent_id,
                AccountChoice::of(next.account),
                next.config_options,
            )
            .context("switching the agent picked while the turn ran")
            .log_err();
        }
    }
}
