//! The user's last message until the agent has answered it: while it waits for the agent to
//! start, and once it failed, for Retry. It's kept with the conversation ([`Transcript`]), so it
//! outlives its agent and the server. And the messages sent into a turn whose agent went away
//! before it took them in, which go back to the owner to send again. Apart from turns because
//! this is what sees to it that nothing the user sent is lost with an agent.
//!
//! [`Transcript`]: crate::Transcript

use agentz_protocol::thread::{ConnectionStatus, Entry, FailedMessage, TurnOutcome};
use projects::ThreadCreator;
use serde::{Deserialize, Serialize};

use crate::message_parts::{MessagePart, message_markdown};
use crate::transcripts::move_entries;
use crate::{AfterTurn, AgentThread, AgentThreadEvent};

/// The user's last message as it goes to the agent.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LastMessage<Parts = Vec<MessagePart>> {
    pub parts: Parts,
    /// It went to an agent, whose turn it may be. Otherwise no agent has seen it.
    pub reached_agent: bool,
}

/// A message sent into a turn whose agent went away before it took the message in
/// ([`AgentThreadEvent::MessagesReturned`]).
#[derive(Clone, Debug, PartialEq)]
pub enum ReturnedMessage {
    /// The user's queued message of this id ([`AgentThread::steer_message`]).
    Queued(u64),
    /// Another agent's, or `notice`, word of what the user did about a call
    /// ([`AgentThread::steer_task_notice`] with no tasks).
    FromAgent {
        text: String,
        from: ThreadCreator,
        notice: bool,
    },
}

impl LastMessage {
    pub(crate) fn unsent(parts: Vec<MessagePart>) -> Self {
        Self {
            parts,
            reached_agent: false,
        }
    }
}

impl AgentThread {
    /// The user's last message didn't get through: it waits for their Retry
    /// ([`Self::retry_message`]).
    pub(crate) fn message_failed(&mut self, reason: FailedMessage) {
        if self.last_message.is_some() {
            self.view.state.failed_message = Some(reason);
            self.conversation_revision += 1;
            self.emit(AgentThreadEvent::MessageFailed);
        }
        // The thread shows why it didn't get through: it isn't waiting to be read.
        self.read_shown_messages();
    }

    /// Has a message the conversation shows wait for the session to open, or to take the
    /// thread's settings, in its turn. One that waits already, as when it waits for a login,
    /// goes with it.
    pub(crate) fn wait_for_session(&mut self, parts: Vec<MessagePart>) {
        self.waiting_prompt = Some(match self.waiting_prompt.take() {
            Some(before) => joined(before, parts),
            None => parts,
        });
        self.start_waiting_turn();
    }

    /// The session takes messages now, the one that waited first.
    pub(crate) fn send_waiting_prompt(&mut self) {
        if let Some(parts) = self.waiting_prompt.take() {
            self.send_to_agent(parts);
        }
    }

    /// The message waiting for the session can't go to it: the agent asked for a login before
    /// its session opened (and the message fails as one the agent asks for a login at does), it
    /// couldn't start, the user stopped the turn, or the session has lost the conversation.
    /// It's marked failed until the user logs in, and then goes
    /// ([`Self::send_message_that_needed_login`]), or until they retry it.
    pub(crate) fn fail_waiting_prompt(&mut self, reason: FailedMessage) {
        let Some(parts) = self.waiting_prompt.take() else {
            return;
        };
        // The handoffs it would have brought wait in `ThreadState::pending_handoffs` still.
        self.last_message = Some(LastMessage::unsent(parts));
        self.message_failed(reason);
    }

    /// The message to keep with the conversation: the one that waits for the agent, or failed.
    pub(crate) fn kept_last_message(&self) -> Option<LastMessage<&[MessagePart]>> {
        if let Some(waiting) = &self.waiting_prompt {
            return Some(LastMessage {
                parts: waiting,
                reached_agent: false,
            });
        }
        let failed = self
            .last_message
            .as_ref()
            .filter(|_| self.view.state.failed_message.is_some())?;
        Some(LastMessage {
            parts: &failed.parts,
            reached_agent: failed.reached_agent,
        })
    }

    /// Whether the user's last message waits for the agent to start or take settings: a restart
    /// of the server now would find it unsent.
    pub fn has_unsent_message(&self) -> bool {
        self.waiting_prompt.is_some()
    }

    /// The last message as it was kept waits for Retry, unless the user has sent another. Not
    /// by itself: that can be long after they sent it.
    pub(crate) fn restore_last_message(&mut self, kept: Option<LastMessage>) {
        if self.last_message.is_some() || self.waiting_prompt.is_some() {
            return;
        }
        if let Some(kept) = kept {
            self.last_message = Some(kept);
            self.view.state.failed_message = Some(FailedMessage::TurnFailed);
        }
    }

    /// Sends the message that waits for Retry to the agent that starts now, once the
    /// conversation is read: for the user's Retry, or a message a restart of the server kept
    /// from an agent.
    pub fn resend_kept_message(&mut self) {
        if self.transcript_pending {
            self.resends_kept_message = true;
            return;
        }
        if self.view.state.failed_message.is_none() || self.is_working() {
            return;
        }
        if let Some(message) = self.last_message.take() {
            // The reply isn't more of what a failed turn said.
            self.new_message_due = true;
            self.retrying = true;
            self.send_shown_message(message.parts);
        }
    }

    /// Whether the message that waits for Retry never got to an agent.
    pub fn keeps_unsent_message(&self) -> bool {
        self.view.state.failed_message.is_some()
            && self
                .last_message
                .as_ref()
                .is_some_and(|message| !message.reached_agent)
    }

    /// The message the conversation shows last with the one before it, if no agent got that one,
    /// as when it couldn't start: the conversation shows both, and the next message alone would
    /// leave the agent without the first. One the user stopped stays behind.
    pub(crate) fn with_unsent_before(&mut self, parts: Vec<MessagePart>) -> Vec<MessagePart> {
        let before = self
            .last_message
            .take()
            .filter(|before| !before.reached_agent);
        let was_stopped = self.view.state.finished_turns.last().is_some_and(|turn| {
            turn.outcome == TurnOutcome::Stopped && turn.entries_end + 1 >= self.view.entries.len()
        });
        match (before, self.view.state.failed_message) {
            (Some(before), Some(FailedMessage::TurnFailed | FailedMessage::NeedsLogin))
                if !was_stopped =>
            {
                joined(before.parts, parts)
            }
            // One for a lost conversation goes with it, as the server tells the new session.
            _ => parts,
        }
    }

    /// Ends the turn of a message that still waits for the agent, as the user stopped it or the
    /// server failed it ([`Self::fail_turn`]). The message waits for Retry: nothing else tells
    /// that the agent never got it.
    pub(crate) fn end_unsent_turn(&mut self) {
        self.end_turn_as_asked();
        self.fail_waiting_prompt(FailedMessage::TurnFailed);
        self.set_working(false);
        self.send_next_after_turn();
    }

    /// Takes the messages sent into the turn, or held until it ends, out of a thread whose agent
    /// goes away. The user's and other agents' go back to the owner; tasks' notices are the
    /// server's to tell again.
    pub(crate) fn return_held_messages(&mut self) {
        self.prompt_started = true;
        let untaken = std::mem::take(&mut self.steered_prompts)
            .into_iter()
            .filter(|prompt| !prompt.taken)
            .map(|prompt| AfterTurn {
                parts: prompt.parts,
                steering: prompt.steering,
                from: prompt.from,
                notice: prompt.notice,
                message_id: None,
            });
        let held: Vec<AfterTurn> = std::mem::take(&mut self.after_turn)
            .into_iter()
            .chain(untaken)
            .chain(std::mem::take(&mut self.steers_before_prompt))
            .collect();
        let mut returned = Vec::new();
        for message in held {
            if let Some(id) = message.steering {
                self.steering_ended(id);
                returned.push(ReturnedMessage::Queued(id));
                continue;
            }
            let from = match (message.from, message.notice) {
                (Some(from), _) => Some((from, false)),
                (None, Some(notice)) if notice.tasks.is_empty() => Some((notice.from, true)),
                (None, _) => None,
            };
            returned.extend(from.map(|(from, notice)| ReturnedMessage::FromAgent {
                text: message_markdown(&message.parts),
                from,
                notice,
            }));
        }
        if !returned.is_empty() {
            self.emit(AgentThreadEvent::MessagesReturned(returned));
        }
    }

    /// Drops the entries a loading session replayed, which come again as it loads again, but for
    /// the message the user sent meanwhile: that's in no history.
    pub(crate) fn forget_replayed(&mut self) {
        let unsent = self.kept_last_message().and_then(|_| {
            self.view
                .entries
                .iter()
                .rposition(|entry| matches!(entry, Entry::UserMessage(_)))
        });
        let kept = unsent.map(|index| self.view.entries.swap_remove(index));
        self.view.entries.clear();
        self.view.entries.extend(kept);
        let is_working = self.is_working();
        move_entries(&mut self.view.state, is_working, |index| {
            (Some(index) == unsent).then_some(0)
        });
        self.view.state.turn_started_entries = self.view.entries.len();
        self.view.state.plan.clear();
        self.view.state.plans.clear();
        self.entry_changed(0);
    }

    /// Whether the thread has no agent to start: it was made to show the conversation only.
    pub fn has_no_agent(&self) -> bool {
        self.runtime.is_none()
    }

    /// Whether the agent can start again as it did before ([`Self::reload`]). One that couldn't
    /// start has no command to: the owner works it out again ([`Self::restart_on`]).
    pub fn can_reload(&self) -> bool {
        self.command.is_some() || self.view.state.command.is_some()
    }

    /// Whether its agent isn't running, as it couldn't start or stopped.
    pub fn has_failed(&self) -> bool {
        matches!(self.view.state.status, ConnectionStatus::Failed(_))
    }
}

/// Two messages the conversation shows apart, for the agent to take as one.
fn joined(before: Vec<MessagePart>, after: Vec<MessagePart>) -> Vec<MessagePart> {
    let mut parts = before;
    parts.push(MessagePart::Text("\n\n".into()));
    parts.extend(after);
    parts
}
