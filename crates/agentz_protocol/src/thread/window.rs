//! What opening a thread sends (t3code's bounded thread window): the thread's state and its
//! newest entries, enough to fill a tall window, with each long tool call's body left out
//! ([`preview`]). A client fetches older entries as it scrolls up
//! ([`crate::Request::ThreadEntries`]) and a tool call's whole body when it's opened
//! ([`crate::Request::ToolCallBodies`]). Long threads were sent whole, mostly tool calls'
//! output nobody was looking at: a median of about 500 KB and up to 44 MB.

mod held;
mod preview;

use serde::{Deserialize, Serialize};

use super::{Entry, ThreadState, ThreadView, ToolCall, TurnTime, without_handoff};

pub use held::{
    HeldBodies, hold_bodies, hold_calls, hold_page, hold_page_turns, hold_update, hold_window,
};
pub use preview::{INLINE_BODY_BYTES, preview_entry};

/// A window or a page reaches back at most this far, or [`WINDOW_BYTES`], whichever comes
/// first: a tall window's rows, with earlier turns folded. A first answer of about 30 KB
/// comes in one round trip and a little more over a slow, far link (Cloud Relay at 300 ms).
pub const WINDOW_ENTRIES: usize = 40;
/// The most a window or a page sends of its entries, as their previews, in bytes (about).
pub const WINDOW_BYTES: usize = 20 * 1024;
/// A turn's message and its reply as its [`TurnOutline`] gives them, in bytes: what the turn
/// rail's preview shows (one line of the message, three of the reply).
const OUTLINE_MESSAGE_BYTES: usize = 160;
const OUTLINE_REPLY_BYTES: usize = 320;

/// [`crate::Request::SubscribeThread`]'s answer: the thread's state and its newest entries.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ThreadWindow {
    pub state: ThreadState,
    /// How many entries the thread has; those before `page.start` aren't sent.
    pub entry_count: usize,
    pub page: EntryPage,
    /// The entries of the user's messages before the page, for the turn rail and going to a
    /// turn. What they say isn't needed to draw the thread, and grows with it, so it's asked
    /// for after ([`crate::Request::ThreadOutline`]).
    #[serde(default)]
    pub outline: Vec<usize>,
    /// The server's id for the client's copy this window starts, at revision 0, to resume
    /// from later ([`crate::Request::ResumeThread`]).
    #[serde(default)]
    pub copy: u64,
}

/// A run of a thread's entries, as previews: [`crate::Request::ThreadEntries`]'s answer, and
/// the newest of a [`ThreadWindow`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EntryPage {
    /// The index of the first of `entries`.
    pub start: usize,
    pub entries: Vec<Entry>,
    /// The tool calls among them whose bodies were left out, in order.
    #[serde(default)]
    pub elided: Vec<ElidedBody>,
    /// The finished turns its entries need that the client doesn't hold yet
    /// ([`ThreadView::turns_before_held`]): they go before those it holds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turns: Vec<TurnTime>,
    /// The client's copy's revision once it holds the page; 0 in a window.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub revision: u64,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// What was left out of a tool call's body ([`preview_entry`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElidedBody {
    /// The entry the call is.
    pub entry: usize,
    /// The whole body's size: its output, diffs, input and what the agent sent, in bytes.
    pub bytes: u64,
    /// Its output, diffs and input are whole; only what the agent sent was left out.
    pub complete: bool,
    /// How many of the messages the agent sent of it were left out.
    pub sent: usize,
    /// Each diff's lines added and removed, when the diffs' texts were left out, so the
    /// row still reads "+84 −12".
    #[serde(default)]
    pub diff_lines: Vec<(usize, usize)>,
}

/// One of the user's messages outside the entries sent, for the turn rail's preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnOutline {
    pub entry: usize,
    /// The start of the message, without a handoff it brought.
    pub message: String,
    /// The start of the agent's last message in its turn.
    pub reply: Option<String>,
}

impl ThreadView {
    /// The thread's newest entries, whole turns where that's not much more, and every tool
    /// call waiting on the user.
    pub fn window(&self) -> ThreadWindow {
        let count = self.entries.len();
        let mut start = page_start(&self.entries, count);
        // A call waiting on the user is shown wherever it is.
        for request in &self.state.permission_requests {
            if let Some(index) = self.entries.iter().position(
                |entry| matches!(entry, Entry::ToolCall(call) if call.id == request.tool_call_id),
            ) {
                start = start.min(index);
            }
        }
        // The turns before the page are left out: a long thread's are most of its state.
        let mut state = self.state.clone();
        state
            .finished_turns
            .drain(..turns_from(&state.finished_turns, start));
        ThreadWindow {
            state,
            entry_count: count,
            page: self.page(start, count),
            outline: self.user_messages(start).map(|(entry, _)| entry).collect(),
            copy: 0,
        }
    }

    /// The entries before `before`, as many as a page holds, or from `from` when given.
    pub fn page_before(&self, before: usize, from: Option<usize>) -> EntryPage {
        let before = before.min(self.entries.len());
        let start = from.unwrap_or_else(|| page_start(&self.entries, before));
        self.page(start.min(before), before)
    }

    /// The tool calls at `entries` whole, for a client that has their previews.
    pub fn tool_call_bodies(&self, entries: &[usize]) -> Vec<(usize, ToolCall)> {
        entries
            .iter()
            .filter_map(|&index| match self.entries.get(index) {
                Some(Entry::ToolCall(tool_call)) => Some((index, tool_call.clone())),
                _ => None,
            })
            .collect()
    }

    fn page(&self, start: usize, end: usize) -> EntryPage {
        let mut page = EntryPage {
            start,
            entries: Vec::with_capacity(end - start),
            elided: Vec::new(),
            turns: Vec::new(),
            revision: 0,
        };
        for (index, entry) in self.entries[start..end].iter().enumerate() {
            let (entry, elided) = self.held_entry(start + index, entry);
            page.entries.push(entry);
            page.elided.extend(elided);
        }
        page
    }

    /// The user's own messages before the entry `before`, with their entries.
    fn user_messages(&self, before: usize) -> impl DoubleEndedIterator<Item = (usize, &str)> {
        self.entries[..before]
            .iter()
            .enumerate()
            .filter_map(move |(index, entry)| match entry {
                Entry::UserMessage(text) if !self.is_task_notice(index) => {
                    Some((index, text.as_str()))
                }
                _ => None,
            })
    }

    /// The user's messages before `before`, each with the start of the reply its turn ended
    /// with.
    pub fn turn_outlines(&self, before: usize) -> Vec<TurnOutline> {
        let before = before.min(self.entries.len());
        let mut end = before;
        let mut outlines: Vec<TurnOutline> = self
            .user_messages(before)
            .rev()
            .map(|(entry, message)| {
                let reply = self.entries[entry..end].iter().rev().find_map(|entry| {
                    let Entry::AgentMessage(text) = entry else {
                        return None;
                    };
                    Some(cut(text.trim(), OUTLINE_REPLY_BYTES))
                });
                end = entry;
                TurnOutline {
                    entry,
                    message: cut(without_handoff(message).trim(), OUTLINE_MESSAGE_BYTES),
                    reply,
                }
            })
            .collect();
        outlines.reverse();
        outlines
    }
}

impl ThreadWindow {
    /// The thread as a client holds it: the entries not sent yet as [`Entry::Unloaded`].
    pub fn into_view(self) -> ThreadView {
        let mut entries = Vec::with_capacity(self.entry_count);
        entries.resize(self.page.start, Entry::Unloaded);
        entries.extend(self.page.entries);
        ThreadView {
            state: self.state,
            entries,
        }
    }
}

/// Where a page ending at `end` starts: back [`WINDOW_ENTRIES`] or [`WINDOW_BYTES`],
/// whichever comes first, then to the message its turn starts with when that's at most half
/// as much again, so the turns it shows are whole.
fn page_start(entries: &[Entry], end: usize) -> usize {
    let mut start = end;
    let mut bytes = 0;
    while start > 0 && end - start < WINDOW_ENTRIES && bytes < WINDOW_BYTES {
        start -= 1;
        bytes += preview::preview_bytes(&entries[start]);
    }
    if start == 0 || matches!(entries[start], Entry::UserMessage(_)) {
        return start;
    }
    let mut turn_start = start;
    let mut more = 0;
    while turn_start > 0 && start - turn_start < WINDOW_ENTRIES / 2 && more < WINDOW_BYTES / 2 {
        turn_start -= 1;
        more += preview::preview_bytes(&entries[turn_start]);
        if matches!(entries[turn_start], Entry::UserMessage(_)) {
            return turn_start;
        }
    }
    if turn_start == 0 { 0 } else { start }
}

/// The first of `turns` a copy whose entries are fetched from `first_loaded` holds: those
/// that end after it, which its entries' turn records and rows need.
fn turns_from(turns: &[TurnTime], first_loaded: usize) -> usize {
    turns.partition_point(|turn| turn.entries_end <= first_loaded)
}

/// The start of `text`, at most `limit` bytes of it, ending at a character's boundary.
fn cut(text: &str, limit: usize) -> String {
    text[..text.floor_char_boundary(limit)].to_string()
}

#[cfg(test)]
mod tests;
