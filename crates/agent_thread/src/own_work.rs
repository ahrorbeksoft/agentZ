//! The agent's work without a prompt, as ACP v2 reports it (`state_update`): going on past its
//! prompt's answer, or once background work it waited for ended. Apart from turns, which a
//! prompt starts and, on v1, its answer ends.

use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{ConnectionStatus, Entry, TurnOutcome};
use serde_json::Value;

use crate::{AgentState, AgentThread, AgentThreadEvent, MessageKind, TurnPoint};

impl AgentThread {
    pub(crate) fn start_own_work(&mut self) {
        log::info!("{} is working without a prompt", self.view.state.agent_name);
        self.working_on_its_own = true;
        // Its reply is a message of its own, not more of the last one.
        self.new_message_due = true;
        // Quiet until it shows it does more than compact its context.
        self.quiet_since = Some(self.view.entries.len());
        self.set_working(true);
        self.reopen_last_turn();
    }

    /// Ends the quiet of the agent's work of its own once it shows more than a compaction of
    /// its context: a message, a tool call, a request, or a compaction that failed. Till
    /// then, the thread isn't working to its owner, and the work's end isn't a turn's: t3code
    /// keeps such a run out of the thread list and its notifications unless it fails
    /// (`isSilentRunForShell`), as Claude Agent's compaction before its prompt cache expires,
    /// which it starts by itself an hour after the last request.
    pub(crate) fn end_quiet_work_once_shown(&mut self) {
        let Some(start) = self.quiet_since else {
            return;
        };
        let only_compacts = self
            .view
            .entries
            .get(start..)
            .unwrap_or_default()
            .iter()
            .all(|entry| {
                matches!(entry, Entry::Compaction(compaction)
                    if compaction.status != acp::CompactionStatus::Failed)
            });
        if only_compacts
            && self.view.state.permission_requests.is_empty()
            && self.view.state.elicitations.is_empty()
        {
            return;
        }
        self.quiet_since = None;
        self.reopened_turn = None;
        if self.working_on_its_own {
            self.note_own_work_shown();
        }
        self.emit(AgentThreadEvent::WorkingChanged(true));
    }

    /// Whether the agent's work of its own has been nothing but a compaction so far.
    pub(crate) fn is_quiet_work(&self) -> bool {
        self.quiet_since.is_some()
    }

    /// Makes the agent's work of its own part of the turn before it, when nothing came between
    /// them: a turn ends with the user's next message, not each time the agent pauses.
    fn reopen_last_turn(&mut self) {
        let Some(last) = self.view.state.finished_turns.last() else {
            return;
        };
        if last.entries_end != self.view.entries.len() || last.outcome != TurnOutcome::Completed {
            return;
        }
        let Some(last) = self.view.state.finished_turns.pop() else {
            return;
        };
        self.reopened_turn = Some(last.clone());
        self.view.state.turn_started_entries = last.entries_start;
        self.view.state.turn_started_on = Some(last.started_on());
        self.view.state.turn_model_changes = last.model_changes;
        // The turn's time is the time it worked, not the pause.
        self.view.state.turn_started_at = SystemTime::now().checked_sub(last.duration);
        self.conversation_revision += 1;
    }

    /// Whether the turn whose prompt was just answered goes on: on ACP v2 the agent reports
    /// that it works on, or has a message sent into the turn to take in. One that steers with
    /// prompts on v1 goes on under the message sent into the turn.
    pub(crate) fn turn_goes_on(&self) -> bool {
        self.session.is_some()
            && self.view.state.status == ConnectionStatus::Ready
            && (self.is_v2() || self.steers_with_prompts)
            && self.goes_on_by_report()
    }

    /// Keeps the thread working past its prompt's answer, as the agent's work of its own, so
    /// what it does next is one turn with this one: one footer, and no idle thread between.
    ///
    /// It doesn't start a new message: the answer reaches the thread after what the agent sent
    /// behind it (it waits for its future, and the turn's checkpoint), so the agent's next
    /// reply may have begun already. That reply starts its message where the agent says so,
    /// in order: its `running` after `idle`, or the message sent into the turn that it took.
    pub(crate) fn go_on_past_prompt(&mut self) {
        self.working_on_its_own = true;
    }

    /// The agent's work of its own ended. It's a turn, so the owner's work after a turn (a
    /// checkpoint) is done for it too, and then what waited for it goes.
    pub(crate) fn end_own_work(&mut self) {
        log::info!(
            "{}'s work without a prompt ended",
            self.view.state.agent_name
        );
        self.working_on_its_own = false;
        let Some(hook) = self.turn_hook.clone() else {
            self.own_work_ended();
            return;
        };
        self.own_work_ending = true;
        self.spawn(async move {
            hook(TurnPoint::Ended).await;
            MessageKind::OwnWorkEnded
        });
    }

    pub(crate) fn own_work_ended(&mut self) {
        self.own_work_ending = false;
        // As at a prompt's end: no one waits for an answer any more, and an agent that never
        // cancels its request would leave it shown.
        self.cancel_permission_requests();
        self.cancel_elicitations(|elicitation| {
            !elicitation.opened
                && matches!(
                    elicitation.request.scope(),
                    acp::ElicitationScope::Session(_)
                )
        });
        self.set_working(false);
        if let Some(message) = self.after_turn.pop_front() {
            self.send_after(message);
        }
    }

    /// On ACP v2 the thread works as the agent reports: work it starts with no prompt (going on
    /// once a background task ended) is its own, and ends at `idle`. A turn whose prompt was
    /// answered goes on while the agent works on, or has a message sent into the turn to take.
    pub(crate) fn agent_state_reported(
        &mut self,
        session: String,
        state: AgentState,
        background: Option<Vec<Value>>,
    ) {
        if self.session.is_none() {
            if self.view.state.status == ConnectionStatus::Connecting {
                self.opening_states.insert(session, (state, background));
            }
            return;
        }
        if !self.is_own_session(&session) {
            return;
        }
        let previous = self.agent_state.replace(state);
        match state {
            AgentState::Running | AgentState::RequiresAction => {
                // Work after `idle` is a reply of its own, even before the answer to the
                // prompt that `idle` ended reaches the thread.
                if previous == Some(AgentState::Idle) {
                    self.new_message_due = true;
                }
                if !self.is_working() && self.view.state.status == ConnectionStatus::Ready {
                    self.start_own_work();
                }
            }
            AgentState::Idle => {
                if self.working_on_its_own && !self.own_work_ending && !self.goes_on_by_report() {
                    self.end_own_work();
                }
            }
        }
        if let Some(background) = background {
            self.background_reported(&background);
        }
    }

    /// Whether the agent on v2 works on, by what it reported: it's running, or it has yet to
    /// take in a message sent into the turn. One that steers with prompts on v1 works on
    /// until it answered every message sent into the turn, the last of which ends it.
    pub(crate) fn goes_on_by_report(&self) -> bool {
        matches!(
            self.agent_state,
            Some(AgentState::Running | AgentState::RequiresAction)
        ) || self.steered_prompts.iter().any(|prompt| !prompt.taken)
            || (self.steers_with_prompts && !self.steered_prompts.is_empty())
    }

    pub(crate) fn is_own_session(&self, session: &str) -> bool {
        self.session
            .as_ref()
            .is_some_and(|open| &*open.session_id.0 == session)
    }
}
