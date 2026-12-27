//! Full Screen (`design/small-and-wide`, topics 1 and 13 to 17): a file, the changes or the
//! terminals take the thread's place, one at a time, with the agent panel's column kept beside
//! them for their own list, and ‹, Escape or the same key goes back. A thread opened from
//! another takes its place too, as the active thread. There is no tabbed panel: what the rest
//! of the shell does to the panel's tabs acts here on the one thing open, which `tabs_of` gives
//! as a panel of a single tab. The thread it covers keeps its view, so its scroll position and
//! draft are there on the way back. `render.rs` draws it.

mod render;

use std::time::Duration;

use agentz_protocol::FilesOf;
use gpui::{App, Context, Entity, Subscription, Window};
use ui::prelude::*;
use web_time::Instant;

use super::{Shell, ThreadView};
use crate::file_explorer::{FileExplorer, FileExplorerEvent};
use crate::layout_mode::LayoutMode;
use crate::machines::ThreadKey;
use crate::panel_layouts::PanelLayouts;
use crate::tabbed_panel::{PanelTab, PanelTabs, TabGroup};

/// How long what opens takes to fade in over what it replaces (topic 15 C).
const FADE_DURATION: Duration = Duration::from_millis(180);

/// What the thread's area shows.
#[derive(Clone, Debug, PartialEq)]
enum Shown {
    Thread(ThreadKey),
    /// In place of its thread.
    Thing(ThreadKey, PanelTab),
}

impl Shown {
    fn host(&self) -> ThreadKey {
        match self {
            Self::Thread(thread) | Self::Thing(thread, _) => *thread,
        }
    }
}

/// What fades in, over what was there.
struct Fade {
    from: Shown,
    started_at: Instant,
}

impl Fade {
    fn progress(&self, now: Instant) -> f32 {
        (now.duration_since(self.started_at).as_secs_f32() / FADE_DURATION.as_secs_f32()).min(1.)
    }

    /// Easing out, as the app's other motion does.
    fn opacity(&self, now: Instant) -> f32 {
        1. - (1. - self.progress(now)).powi(3)
    }
}

#[derive(Default)]
pub(super) struct FullPlace {
    /// What's open, and the thread whose place it has.
    open: Option<(ThreadKey, PanelTab)>,
    /// What the area drew last, for the next thing to fade in over.
    drawn: Option<Shown>,
    fade: Option<Fade>,
    /// The file the explorer beside it was opened to.
    revealed: Option<(ThreadKey, PanelTab)>,
    /// A terminal thread has no panel of its own to share an explorer with.
    explorer: Option<(ThreadKey, Entity<FileExplorer>, Subscription)>,
    /// The column over the content, where there's no room for it beside.
    is_column_floating: bool,
}

impl FullPlace {
    /// Whether what `tab` shows is still to be drawn: open, or fading out.
    pub(super) fn draws(&self, host: ThreadKey, tab: &PanelTab) -> bool {
        let is_it = |shown: &Shown| matches!(shown, Shown::Thing(thread, thing) if *thread == host && thing == tab);
        self.open
            .as_ref()
            .is_some_and(|(thread, open)| *thread == host && open == tab)
            || self.drawn.as_ref().is_some_and(is_it)
            || self.fade.as_ref().is_some_and(|fade| is_it(&fade.from))
    }
}

impl Shell {
    pub(super) fn is_full_screen_mode(&self, cx: &App) -> bool {
        self.mode(cx) == LayoutMode::FullScreen
    }

    /// A thread's tabs as they are now: the one thing open in its place in Full Screen, else
    /// those kept for its panel.
    pub(super) fn tabs_of(&self, thread: ThreadKey, cx: &App) -> PanelTabs {
        if !self.is_full_screen_mode(cx) {
            return PanelLayouts::tabs(thread, cx);
        }
        let mut tabs = PanelTabs::default();
        if let Some((host, tab)) = &self.full_place.open
            && *host == thread
        {
            tabs.open(tab.clone());
        }
        tabs
    }

    /// Changes a thread's tabs. In Full Screen the one it leaves selected is what's open.
    pub(super) fn update_tabs_of<R>(
        &mut self,
        thread: ThreadKey,
        update: impl FnOnce(&mut PanelTabs) -> R,
        cx: &mut Context<Self>,
    ) -> R {
        if !self.is_full_screen_mode(cx) {
            return PanelLayouts::update_tabs(thread, update, cx);
        }
        let mut tabs = self.tabs_of(thread, cx);
        let result = update(&mut tabs);
        let open = tabs
            .group(tabs.focused())
            .and_then(TabGroup::selected_tab)
            .filter(|_| tabs.is_open)
            .cloned();
        let was_open = self
            .full_place
            .open
            .as_ref()
            .filter(|(host, _)| *host == thread)
            .map(|(_, tab)| tab);
        if open.as_ref() != was_open {
            // It covers the composer, so the keys go to it.
            if open.is_some() {
                self.focus_panel_tab = open.clone();
            } else {
                self.full_place.is_column_floating = false;
            }
            self.full_place.open = open.map(|tab| (thread, tab));
        }
        result
    }

    /// What has the active thread's place, in Full Screen.
    pub(super) fn thing_in_place(&self, cx: &App) -> Option<(ThreadKey, PanelTab)> {
        let host = self.panel_thread(cx)?;
        self.full_place
            .open
            .clone()
            .filter(|(thread, _)| *thread == host && self.open_threads.contains_key(thread))
            .filter(|_| self.is_full_screen_mode(cx))
    }

    /// Back to the thread. Returns whether something had its place.
    pub(super) fn leave_full_place(&mut self, cx: &mut Context<Self>) -> bool {
        self.thing_in_place(cx).is_some()
            && self.update_panel(|tabs| tabs.is_open = false, cx).is_some()
    }

    /// A thread was opened: nothing has its place, not even what had it before.
    pub(super) fn clear_full_place(&mut self) {
        self.full_place.open = None;
        self.full_place.is_column_floating = false;
    }

    /// Escape: the floating column closes first, then the thread comes back.
    fn escape_full_place(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        if self.full_place.is_column_floating {
            self.full_place.is_column_floating = false;
            cx.notify();
        } else {
            self.leave_full_place(cx);
        }
    }

    /// Between Full Screen and Side, what's open stays open: in the thread's place, or as a tab
    /// beside it.
    pub(super) fn carry_open_thing(
        &mut self,
        to: LayoutMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = self.active_thread else {
            return;
        };
        match to {
            LayoutMode::Side => {
                if let Some((thread, tab)) = self.full_place.open.take() {
                    PanelLayouts::update_tabs(thread, |tabs| tabs.open(tab), cx);
                }
            }
            LayoutMode::FullScreen => {
                let tabs = PanelLayouts::tabs(host, cx);
                let open = tabs
                    .group(tabs.focused())
                    .and_then(TabGroup::selected_tab)
                    .filter(|_| tabs.is_open)
                    .cloned();
                match open.as_ref().map(|tab| (tab, tab.thread_key())) {
                    // Only one of its own has a way back to it.
                    Some((_, Some(thread))) if self.parent_of(thread, cx) == Some(host) => {
                        self.open_thread(thread, window, cx)
                    }
                    Some((_, Some(_))) | None => {}
                    Some((tab, None)) => {
                        self.full_place.open = Some((host, tab.clone()));
                    }
                }
            }
            LayoutMode::Workspace => {}
        }
    }

    fn parent_of(&self, thread: ThreadKey, cx: &App) -> Option<ThreadKey> {
        let stored = self.thread(thread, cx)?;
        match stored.parent() {
            Some(parent) => Some(ThreadKey {
                machine: thread.machine,
                thread: parent,
            }),
            None => self
                .machines
                .read(cx)
                .remote_thread(&stored.remote_parent()?, cx),
        }
    }

    /// Whether `to` fades in over `from`: what takes a thread's place and gives it back, a
    /// subthread its parent's too. Going through files, or to another thread in the sidebar,
    /// is at once.
    fn fades(&self, from: &Shown, to: &Shown, cx: &App) -> bool {
        match (from, to) {
            (Shown::Thread(from), Shown::Thread(to)) => {
                self.parent_of(*to, cx) == Some(*from) || self.parent_of(*from, cx) == Some(*to)
            }
            (Shown::Thing(host, from), Shown::Thing(other, to)) => {
                host == other && std::mem::discriminant(from) != std::mem::discriminant(to)
            }
            _ => from.host() == to.host(),
        }
    }

    /// Before drawing: starts and ends the fade between what was drawn and what's to be, and
    /// opens the explorer beside a file to it.
    pub(super) fn prepare_full_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self
            .panel_thread(cx)
            .filter(|thread| self.is_full_screen_mode(cx) && self.open_threads.contains_key(thread))
            .map(|thread| match self.thing_in_place(cx) {
                Some((host, tab)) => Shown::Thing(host, tab),
                None => Shown::Thread(thread),
            });
        let now = cx.background_executor().now();
        if self.full_place.drawn != shown {
            let before = std::mem::replace(&mut self.full_place.drawn, shown.clone());
            let last = self.full_place.fade.take();
            self.full_place.fade = before
                .zip(shown.as_ref())
                .filter(|(from, to)| !cx.reduce_motion() && self.fades(from, to, cx))
                .map(|(from, to)| Fade {
                    // Turned back halfway, it goes on from there.
                    started_at: match last {
                        Some(last) if last.from == *to => {
                            let covered = last.opacity(now);
                            now - FADE_DURATION.mul_f32(1. - covered.cbrt())
                        }
                        _ => now,
                    },
                    from,
                });
            if let Some(Shown::Thread(_)) = &shown {
                self.mark_active_thread_viewed(window, cx);
            }
            if self.full_place.fade.is_none() {
                // What isn't drawn anymore goes.
                self.sync_panel(cx);
            }
        }
        if let Some(fade) = &self.full_place.fade {
            if fade.progress(now) >= 1. {
                self.full_place.fade = None;
                self.sync_panel(cx);
            } else {
                window.request_animation_frame();
            }
        }
        self.reveal_open_file(window, cx);
    }

    /// Opens the explorer to the file in the thread's place (topic 14 A), once for each file:
    /// from there it's the user's to scroll and fold.
    fn reveal_open_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self
            .thing_in_place(cx)
            .filter(|(_, tab)| matches!(tab, PanelTab::File { .. }));
        if self.full_place.revealed == open {
            return;
        }
        let was_beside = self.full_place.revealed.as_ref().map(|(host, _)| *host);
        self.full_place.revealed = open.clone();
        if let Some(host) = was_beside
            && open.as_ref().is_none_or(|(thread, _)| *thread != host)
            && let Some(view) = self.agent_view(host)
        {
            view.update(cx, |view, cx| view.set_explorer_beside_file(false, cx));
        }
        let Some((host, tab)) = open else {
            self.full_place.explorer = None;
            return;
        };
        let Some((machine, path)) = tab.file_place() else {
            return;
        };
        let explorer = if was_beside == Some(host) {
            self.place_explorer(host, cx)
        } else {
            self.open_place_explorer(host, window, cx)
        };
        // Another machine's file isn't in this tree.
        if let Some(explorer) = explorer.filter(|_| machine == host.machine) {
            explorer.update(cx, |explorer, cx| explorer.reveal(&path, cx));
        }
    }

    pub(in crate::shell) fn agent_view(
        &self,
        thread: ThreadKey,
    ) -> Option<Entity<crate::agent_view::AgentView>> {
        match &self.open_threads.get(&thread)?.view {
            ThreadView::Agent(view) => Some(view.clone()),
            ThreadView::Terminal(_) => None,
        }
    }

    /// The explorer beside a file: the thread panel's own, so its open folders and search are
    /// the same in both.
    fn place_explorer(&self, host: ThreadKey, cx: &App) -> Option<Entity<FileExplorer>> {
        match self.agent_view(host) {
            Some(view) => view.read(cx).file_explorer(),
            None => self
                .full_place
                .explorer
                .as_ref()
                .filter(|(thread, ..)| *thread == host)
                .map(|(_, explorer, _)| explorer.clone()),
        }
    }

    fn open_place_explorer(
        &mut self,
        host: ThreadKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<FileExplorer>> {
        if let Some(view) = self.agent_view(host) {
            return Some(view.update(cx, |view, cx| {
                view.set_explorer_beside_file(true, cx);
                view.fresh_file_explorer(window, cx)
            }));
        }
        let client = self.machines.read(cx).client(host.machine, cx)?;
        let explorer = cx.new(|cx| FileExplorer::new(client, FilesOf::Thread(host.thread), cx));
        let events = cx.subscribe_in(
            &explorer,
            window,
            move |this, _, event: &FileExplorerEvent, window, cx| match event {
                FileExplorerEvent::Open(path) => {
                    this.open_file_in_panel(host.machine, path, None, window, cx)
                }
                FileExplorerEvent::Back => {
                    this.leave_full_place(cx);
                }
            },
        );
        self.full_place.explorer = Some((host, explorer.clone(), events));
        Some(explorer)
    }
}

#[cfg(test)]
mod tests;
