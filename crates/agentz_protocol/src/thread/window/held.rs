//! A client's copy of a thread as it holds it, which the server keeps to send it what changed
//! (`ThreadView::changes_since_from`): the entries it hasn't fetched are [`Entry::Unloaded`],
//! and the calls it holds cut short are their previews, with what was left out of each
//! ([`ElidedBody`]) beside the copy. What changes in an entry it hasn't fetched isn't sent (it
//! comes as it is once fetched), and a call held cut short is sent its preview's changes, so
//! an edit of its output applies to what the client has. A call the client fetches whole is
//! held whole from then on.

use std::borrow::Cow;
use std::collections::BTreeMap;

use super::{ElidedBody, EntryPage, ThreadWindow, preview_entry};
use crate::thread::{Entry, ThreadUpdate, ThreadView, ToolCall};

/// What's left out of the calls a client holds cut short, by entry.
pub type HeldBodies = BTreeMap<usize, ElidedBody>;

impl ThreadView {
    /// The entry at `index` as a window or page sends it, and what was left out of it: a call
    /// waiting on the user goes whole, as answering it needs it all.
    pub(super) fn shown_entry(&self, index: usize, entry: &Entry) -> (Entry, Option<ElidedBody>) {
        if let Entry::ToolCall(tool_call) = entry
            && self
                .state
                .permission_requests
                .iter()
                .any(|request| request.tool_call_id == tool_call.id)
        {
            return (entry.clone(), None);
        }
        preview_entry(index, entry)
    }

    /// What changed since `held`, a client's copy, holding the calls in `bodies` cut short;
    /// `None` if nothing did.
    pub fn changes_for_held(
        &self,
        held: &ThreadView,
        from: usize,
        bodies: &HeldBodies,
    ) -> Option<ThreadUpdate> {
        let mut elided = Vec::new();
        let mut update = self.changes_shown(held, from, |index, entry, held_entry| {
            if matches!(held_entry, Some(Entry::Unloaded)) {
                return None;
            }
            let Some(held_body) = bodies.get(&index) else {
                return Some(Cow::Borrowed(entry));
            };
            let (shown, body) = self.shown_entry(index, entry);
            if body.as_ref() != Some(held_body) {
                elided.push((index, body));
            }
            Some(Cow::Owned(shown))
        });
        update.elided = elided;
        (!update.is_empty(held.entries.len())).then_some(update)
    }
}

/// Keeps a client's copy as it holds the thread once it has `update`.
pub fn hold_update(held: &mut ThreadView, bodies: &mut HeldBodies, update: &ThreadUpdate) {
    held.apply(update.clone());
    hold_bodies(bodies, update);
}

/// Keeps what's left out of the calls a client holds cut short as `update` changes it.
pub fn hold_bodies(bodies: &mut HeldBodies, update: &ThreadUpdate) {
    bodies.retain(|index, _| *index < update.entry_count);
    for (index, body) in &update.elided {
        match body {
            Some(body) => bodies.insert(*index, body.clone()),
            None => bodies.remove(index),
        };
    }
}

/// A client's copy of a thread it just got the window of.
pub fn hold_window(window: &ThreadWindow) -> (ThreadView, HeldBodies) {
    let bodies = held_page(&window.page);
    (window.clone().into_view(), bodies)
}

/// Keeps a client's copy as it holds the thread once it has `page`: the page's entries as it
/// sent them.
pub fn hold_page(held: &mut ThreadView, bodies: &mut HeldBodies, page: &EntryPage) {
    let end = (page.start + page.entries.len()).min(held.entries.len());
    for (index, entry) in (page.start..end).zip(&page.entries) {
        held.entries[index] = entry.clone();
    }
    bodies.retain(|index, _| !(page.start..end).contains(index));
    bodies.extend(held_page(page));
}

/// Keeps a client's copy as it holds the thread once it has `calls` whole, those it held cut
/// short.
pub fn hold_calls(held: &mut ThreadView, bodies: &mut HeldBodies, calls: &[(usize, ToolCall)]) {
    for (index, tool_call) in calls {
        if bodies.remove(index).is_some()
            && let Some(entry) = held.entries.get_mut(*index)
        {
            *entry = Entry::ToolCall(tool_call.clone());
        }
    }
}

fn held_page(page: &EntryPage) -> HeldBodies {
    page.elided
        .iter()
        .map(|body| (body.entry, body.clone()))
        .collect()
}
