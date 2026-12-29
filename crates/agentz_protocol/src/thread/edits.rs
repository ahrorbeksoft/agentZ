//! Where the user edited an earlier message of theirs ([`crate::Request::EditMessage`]): the
//! conversation from it on was replaced, and what it was is kept for its divider.

use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use super::{Entry, ThreadView};

/// Where an edit replaced the conversation ([`super::ThreadState::edits`]): the edited message
/// went in at `entry`, in place of `messages` messages from there on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditMark {
    pub entry: usize,
    /// The user's messages and the agents' replies it replaced, as the divider counts them.
    /// None in a fork, which has no copy of them, and so no divider ([`Self::for_a_fork`]).
    pub messages: usize,
    pub made_at: SystemTime,
    /// An agent rewrote the user's message (`agentz_thread_edit`), rather than the user.
    #[serde(default)]
    pub by_agent: bool,
}

impl EditMark {
    /// What a fork keeps of the mark: that an agent rewrote the message, so it's the user's
    /// to edit there too. What it replaced stays with the thread forked from.
    pub fn for_a_fork(&self) -> Option<Self> {
        self.by_agent.then_some(Self {
            messages: 0,
            ..*self
        })
    }

    /// Whether what it replaced can be read under a divider.
    pub fn has_divider(&self) -> bool {
        self.messages > 0
    }
}

/// What an edit replaced, kept with the thread's transcript, apart from its state: clients
/// read it only when its divider is opened ([`crate::Request::ReplacedEntries`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReplacedPart {
    pub mark: EditMark,
    pub entries: Vec<Entry>,
}

/// The messages among `entries` as an edit's divider counts them: each of the user's, and
/// each turn's reply, however many pieces its text came in.
pub fn replaced_message_count(entries: &[Entry]) -> usize {
    let mut count = 0;
    let mut turn_has_reply = false;
    for entry in entries {
        match entry {
            Entry::UserMessage(_) => {
                count += 1;
                turn_has_reply = false;
            }
            Entry::AgentMessage(text) if !turn_has_reply && !text.trim().is_empty() => {
                count += 1;
                turn_has_reply = true;
            }
            _ => {}
        }
    }
    count
}

impl ThreadView {
    /// The edit that replaced the conversation from the user message at `index`, if one did.
    pub fn edit_mark(&self, index: usize) -> Option<&EditMark> {
        self.state
            .edits
            .iter()
            .rev()
            .find(|mark| mark.entry == index)
    }

    /// Whether the message at `index` is the user's to edit: one they sent, or one of theirs
    /// an agent rewrote, which is theirs again once they edit it.
    pub fn is_users_to_edit(&self, index: usize) -> bool {
        matches!(self.entries.get(index), Some(Entry::UserMessage(_)))
            && !self.is_task_notice(index)
            && (self.prompt_sender(index).is_none()
                || self.edit_mark(index).is_some_and(|mark| mark.by_agent))
    }
}
