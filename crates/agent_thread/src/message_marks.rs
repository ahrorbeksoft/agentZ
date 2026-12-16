//! Where the user's messages that a client gave ids are ([`ThreadState::message_marks`]): in
//! the conversation or held for the agent, and whether the agent has taken them in. The
//! client shows its own copy of a message until the thread does, and "Not read yet" under one
//! the agent hasn't taken in; a message it sent that's in no mark, the queue or steering
//! didn't get through.
//!
//! [`ThreadState::message_marks`]: crate::ThreadState::message_marks

use agentz_protocol::thread::MessageMark;

use crate::AgentThread;

/// How many marks of messages the agent has taken in are kept: enough for a client to see its
/// latest land. Those it hasn't taken in are all kept.
const READ_MARKS_KEPT: usize = 8;

impl AgentThread {
    /// The message `id` shows at `entry`, or with `None` is held for the agent; `read` once the
    /// agent has it.
    pub(crate) fn mark_message(&mut self, id: Option<u64>, entry: Option<usize>, read: bool) {
        let Some(id) = id else {
            return;
        };
        let marks = &mut self.view.state.message_marks;
        marks.retain(|mark| mark.id != id);
        marks.push(MessageMark { id, entry, read });
        trim_read_marks(marks);
    }

    /// The server holds the message `id` for the thread while what it mentions is read.
    pub fn hold_message(&mut self, id: Option<u64>) {
        self.mark_message(id, None, false);
    }

    /// A message held for the agent won't go (its agent stopped): its client shows it as not
    /// sent, to send again.
    pub(crate) fn drop_held_message(&mut self, id: Option<u64>) {
        if let Some(id) = id {
            self.view
                .state
                .message_marks
                .retain(|mark| mark.id != id || mark.entry.is_some());
        }
    }

    /// The messages the conversation shows have gone to the agent, or failed where the thread
    /// shows why.
    pub(crate) fn read_shown_messages(&mut self) {
        let marks = &mut self.view.state.message_marks;
        if marks.iter().any(|mark| mark.entry.is_some() && !mark.read) {
            for mark in marks.iter_mut() {
                mark.read |= mark.entry.is_some();
            }
            trim_read_marks(marks);
        }
    }

    /// The id the client gave the queued message `id` sent into the turn, while it steers.
    pub(crate) fn steering_message_id(&self, id: Option<u64>) -> Option<u64> {
        let id = id?;
        self.view
            .state
            .steering_messages
            .iter()
            .find(|message| message.id == id)
            .and_then(|message| message.message_id)
    }
}

/// Drops the oldest marks of messages the agent has, past [`READ_MARKS_KEPT`].
fn trim_read_marks(marks: &mut Vec<MessageMark>) {
    let mut extra = marks
        .iter()
        .filter(|mark| mark.read)
        .count()
        .saturating_sub(READ_MARKS_KEPT);
    marks.retain(|mark| {
        let drop = extra > 0 && mark.read;
        if drop {
            extra -= 1;
        }
        !drop
    });
}
