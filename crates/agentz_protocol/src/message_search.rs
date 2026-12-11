//! Go To's search of what threads said ([`Request::SearchMessages`]): the user's and the
//! agents' messages in the threads' kept conversations, as t3code's command palette searches
//! its threads' messages.

use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::ThreadId;
// Only the docs link to these.
#[cfg(doc)]
use crate::{Request, Response};

/// How many messages Go To shows, t3code's `PALETTE_MESSAGE_LIMIT`.
pub const MESSAGE_MATCH_LIMIT: usize = 10;

/// [`Request::SearchMessages`]: answered with [`Response::MessageMatches`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MessageSearch {
    /// As typed: matched ignoring case and accents, as Go To matches titles.
    pub query: String,
    /// The threads to search: those Go To lists that its title matches don't show already.
    pub threads: Vec<ThreadId>,
    /// At most this many matches, the most recently written first.
    pub limit: usize,
}

/// A message that holds the query.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MessageMatch {
    pub thread_id: ThreadId,
    /// The message's entry in the thread's conversation.
    pub entry: usize,
    /// The user's message, or else the agent's.
    pub from_user: bool,
    /// The message around its first match, on one line: a few words before it, cut with an
    /// ellipsis where the message goes on.
    pub snippet: String,
    /// When the message was written: sent, or the agent's turn ended. Unknown for messages
    /// from before agentZ kept the times.
    pub written_at: Option<SystemTime>,
}
