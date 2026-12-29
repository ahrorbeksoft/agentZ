//! What the app holds of a long thread (`ThreadWindow`, t3code's bounded thread window): its
//! newest entries from opening it, older ones fetched as the conversation scrolls up or
//! something reaches for them, and tool calls' bodies fetched as they're opened. The entries
//! not fetched yet are [`Entry::Unloaded`], so every entry keeps its index. The server keeps
//! a copy of the thread as this one holds it (`agentz_protocol::thread::HeldBodies`) and sends
//! what changes as edits of that, so pages and bodies go in as they come.

use agentz_protocol::thread::{
    ElidedBody, Entry, EntryPage, HeldBodies, ThreadUpdate, ThreadView, ThreadWindow, ToolCall,
    TurnOutline, hold_bodies, hold_calls, hold_page, hold_page_turns,
};
use agentz_protocol::{Request, Response};
use collections::{HashMap, HashSet};
use gpui::{Context, Task};

use super::AgentThread;

/// What of the thread the app holds, beyond its entries.
#[derive(Default)]
pub(super) struct Held {
    /// The entries before it aren't fetched yet.
    pub(super) first_loaded: usize,
    /// The tool calls whose bodies were left out, by entry.
    pub(super) elided: HeldBodies,
    /// The user's messages before `first_loaded`, without their texts until they're in
    /// ([`AgentThread::load_outline`]).
    pub(super) outline: Vec<TurnOutline>,
    /// The outline's texts were asked for since the thread was subscribed to: it's drawn each
    /// frame, and doesn't ask each frame.
    pub(super) outline_asked_for: bool,
    /// A page of older entries on its way.
    loading_older: Option<Task<()>>,
    /// Fetching older entries failed: it isn't tried again until the thread is subscribed
    /// to again, so a row drawn each frame doesn't ask each frame.
    pub(super) older_failed: bool,
    /// Tool calls whose bodies are on their way, by entry.
    pub(super) loading_bodies: HashSet<usize>,
}

impl AgentThread {
    /// The first entry fetched: those before it are [`Entry::Unloaded`].
    pub fn first_loaded(&self) -> usize {
        self.held.first_loaded
    }

    /// The user's messages before [`Self::first_loaded`], for the turn rail.
    pub fn outline(&self) -> &[TurnOutline] {
        &self.held.outline
    }

    /// What was left out of the tool call at `index`, until its body is fetched.
    pub fn elided(&self, index: usize) -> Option<&ElidedBody> {
        self.held.elided.get(&index)
    }

    pub fn older_failed(&self) -> bool {
        self.held.older_failed
    }

    /// Takes the window a subscription answered with. The older entries fetched before stay
    /// in until the page asked for brings them as they are now (the server sends no changes
    /// of them meanwhile), and the calls opened before are fetched whole again. Returns the
    /// copy before; the caller notes which entries changed.
    pub(super) fn take_window(
        &mut self,
        window: ThreadWindow,
        cx: &mut Context<Self>,
    ) -> ThreadView {
        let ThreadWindow {
            state,
            entry_count,
            page,
            outline,
            copy,
        } = window;
        // The window brings the server's status.
        self.server_status = None;
        // A copy of its own on the server, from revision 0.
        self.copy = Some(super::resume::ServerCopy {
            id: copy,
            revision: 0,
        });
        let previous_first = self.held.first_loaded;
        let previous_elided = std::mem::take(&mut self.held.elided);
        let previous = std::mem::replace(
            &mut self.view,
            ThreadView {
                state,
                entries: vec![Entry::Unloaded; entry_count],
            },
        );
        let start = page.start;
        self.held.first_loaded = start;
        self.held.outline = outline
            .into_iter()
            .map(|entry| TurnOutline {
                entry,
                message: String::new(),
                reply: None,
            })
            .collect();
        self.held.outline_asked_for = false;
        self.held.loading_older = None;
        self.held.older_failed = false;
        self.held.loading_bodies.clear();
        let opened = opened_before(&page, &previous, &previous_elided);
        self.place_page(page);
        if previous_first < start && previous.entries.len() >= start {
            for index in previous_first..start {
                self.view.entries[index] = previous.entries[index].clone();
                if let Some(elided) = previous_elided.get(&index) {
                    self.held.elided.insert(index, elided.clone());
                }
            }
            self.held.first_loaded = previous_first;
            self.held.outline.retain(|turn| turn.entry < previous_first);
            self.request_page(start, Some(previous_first), cx);
        }
        self.fetch_bodies(opened, cx);
        previous
    }

    /// Fetches what the outline's messages say, once, for the turn rail's preview.
    pub fn load_outline(&mut self, cx: &mut Context<Self>) {
        let is_missing = |turn: &TurnOutline| turn.message.is_empty() && turn.reply.is_none();
        let Some(connection) = self.connection else {
            return;
        };
        if self.held.outline_asked_for || !self.held.outline.iter().any(is_missing) {
            return;
        }
        self.held.outline_asked_for = true;
        let response = self.client.read(cx).request(Request::ThreadOutline {
            connection,
            before: self.held.first_loaded,
        });
        cx.spawn(async move |this, cx| {
            let response = response.await;
            this.update(cx, |this, cx| match response {
                Ok(Response::ThreadOutline(turns)) => {
                    let mut turns: HashMap<usize, TurnOutline> =
                        turns.into_iter().map(|turn| (turn.entry, turn)).collect();
                    for held in &mut this.held.outline {
                        if let Some(turn) = turns.remove(&held.entry) {
                            *held = turn;
                        }
                    }
                    this.copy_changed(cx);
                    cx.notify();
                }
                Ok(response) => log::error!("expected the turns' outlines, got {response:?}"),
                Err(error) => log::error!("fetching the turns' outlines: {error:#}"),
            })
            .ok();
        })
        .detach();
    }

    /// Fetches a page of the entries before the first fetched, unless one is on its way.
    pub fn load_older(&mut self, cx: &mut Context<Self>) {
        if self.held.first_loaded > 0
            && self.held.loading_older.is_none()
            && !self.held.older_failed
        {
            self.request_page(self.held.first_loaded, None, cx);
        }
    }

    /// Fetches every entry from `entry` on: going to a turn above what's held, or finding
    /// in the whole thread.
    pub fn load_from(&mut self, entry: usize, cx: &mut Context<Self>) {
        if entry < self.held.first_loaded {
            self.request_page(self.held.first_loaded, Some(entry), cx);
        }
    }

    fn request_page(&mut self, before: usize, from: Option<usize>, cx: &mut Context<Self>) {
        let Some(connection) = self.connection else {
            return;
        };
        let response = self.client.read(cx).request(Request::ThreadEntries {
            connection,
            before,
            from,
        });
        self.held.loading_older = Some(cx.spawn(async move |this, cx| {
            let response = response.await;
            this.update(cx, |this, cx| {
                this.held.loading_older = None;
                match response {
                    Ok(Response::ThreadEntries(page)) => {
                        this.note_revision(page.revision);
                        let opened = opened_before(&page, &this.view, &this.held.elided);
                        let placed = this.place_page(page);
                        this.note_changed(placed);
                        this.fetch_bodies(opened, cx);
                        cx.notify();
                    }
                    Ok(response) => {
                        log::error!("expected older entries, got {response:?}");
                        this.held.older_failed = true;
                        cx.notify();
                    }
                    Err(error) => {
                        log::error!("fetching older entries: {error:#}");
                        this.held.older_failed = true;
                        cx.notify();
                    }
                }
            })
            .ok();
        }));
    }

    /// Puts a page's entries in as they came, when it reaches what's held (the thread may
    /// have changed meanwhile). Returns the entries it put in.
    fn place_page(&mut self, page: EntryPage) -> std::ops::Range<usize> {
        let end = page.start + page.entries.len();
        if page.start > self.held.first_loaded
            || end < self.held.first_loaded
            || end > self.view.entries.len()
        {
            log::info!("dropped a page of entries the thread changed under");
            // The server's copy holds its turns all the same.
            hold_page_turns(&mut self.view, &page);
            return 0..0;
        }
        hold_page(&mut self.view, &mut self.held.elided, &page);
        self.held.first_loaded = self.held.first_loaded.min(page.start);
        let first_loaded = self.held.first_loaded;
        self.held.outline.retain(|turn| turn.entry < first_loaded);
        page.start..end
    }

    /// Fetches the bodies of the calls at `entries` that were left out, unless they're on
    /// their way.
    pub fn fetch_bodies(
        &mut self,
        entries: impl IntoIterator<Item = usize>,
        cx: &mut Context<Self>,
    ) {
        let Some(connection) = self.connection else {
            return;
        };
        let entries: Vec<usize> = entries
            .into_iter()
            .filter(|index| {
                self.held.elided.contains_key(index) && !self.held.loading_bodies.contains(index)
            })
            .collect();
        if entries.is_empty() {
            return;
        }
        self.held.loading_bodies.extend(entries.iter().copied());
        let response = self.client.read(cx).request(Request::ToolCallBodies {
            connection,
            entries: entries.clone(),
        });
        cx.spawn(async move |this, cx| {
            let response = response.await;
            this.update(cx, |this, cx| {
                for index in &entries {
                    this.held.loading_bodies.remove(index);
                }
                match response {
                    Ok(Response::ToolCallBodies { calls, revision }) => {
                        this.note_revision(revision);
                        this.place_bodies(calls);
                        cx.notify();
                    }
                    Ok(response) => log::error!("expected tool calls, got {response:?}"),
                    Err(error) => log::error!("fetching tool calls: {error:#}"),
                }
            })
            .ok();
        })
        .detach();
    }

    fn place_bodies(&mut self, calls: Vec<(usize, ToolCall)>) {
        // A call the server sent whole meanwhile is held whole already.
        let placed: Vec<usize> = calls
            .iter()
            .map(|(index, _)| *index)
            .filter(|index| self.held.elided.contains_key(index))
            .collect();
        hold_calls(&mut self.view, &mut self.held.elided, &calls);
        for index in placed {
            self.note_changed(index..index + 1);
        }
    }

    /// Keeps what's left out of the calls held cut short as `update` changes it. When it ends
    /// the conversation before the first entry fetched (an edit of an older message), those it
    /// adds after are fetched. Returns whether it shortens the conversation.
    pub(super) fn hold_update(&mut self, update: &ThreadUpdate) -> bool {
        hold_bodies(&mut self.held.elided, update);
        self.held.first_loaded = self.held.first_loaded.min(update.entry_count);
        update.entry_count < self.view.entries.len()
    }

    /// After an update that shortened the conversation: an entry left unfetched after the
    /// first fetched moves the first fetched past it.
    pub(super) fn held_update(&mut self, shortened: bool) {
        if !shortened {
            return;
        }
        let count = self.view.entries.len();
        self.held.outline.retain(|turn| turn.entry < count);
        if let Some(last_unloaded) = self.view.entries[self.held.first_loaded.min(count)..]
            .iter()
            .rposition(|entry| *entry == Entry::Unloaded)
        {
            self.held.first_loaded += last_unloaded + 1;
        }
        self.held.first_loaded = self.held.first_loaded.min(count);
    }

    #[cfg(test)]
    pub(crate) fn hold_from_for_test(
        &mut self,
        first_loaded: usize,
        outline: Vec<TurnOutline>,
        elided: Vec<ElidedBody>,
    ) {
        for entry in &mut self.view.entries[..first_loaded] {
            *entry = Entry::Unloaded;
        }
        self.held.first_loaded = first_loaded;
        self.held.outline = outline;
        self.held.elided = elided.into_iter().map(|body| (body.entry, body)).collect();
        self.note_changed(0..self.view.entries.len());
    }
}

/// The calls `page` brings cut short that `held` has whole: opened before, they're fetched
/// whole again.
fn opened_before(page: &EntryPage, held: &ThreadView, elided: &HeldBodies) -> Vec<usize> {
    page.elided
        .iter()
        .map(|body| body.entry)
        .filter(|index| {
            !elided.contains_key(index)
                && match (
                    held.entries.get(*index),
                    page.entries.get(index - page.start),
                ) {
                    (Some(held), Some(sent)) => same_call(held, sent),
                    _ => false,
                }
        })
        .collect()
}

/// Whether `held` is the call `sent` is a preview of.
fn same_call(held: &Entry, sent: &Entry) -> bool {
    matches!(
        (held, sent),
        (Entry::ToolCall(held), Entry::ToolCall(sent)) if held.id == sent.id
    )
}
