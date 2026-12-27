//! The side panel's tabs (`design/panels`, topics 6 to 11): the active thread's
//! (`crate::tabbed_panel`, each thread's own), the views they show (its changes, its terminals,
//! files, threads, each live with its own composer, and the thread itself while the panel is
//! full screen), and what ⌘D, a subthread opened as a tab and a group's buttons do.
//! `side_panel.rs` has the state it's in.
//! `render.rs` draws it, `tab_drag.rs` moves a dragged tab along its bar or to another group,
//! and `file_tabs.rs` keeps the files' viewers.

mod file_tabs;
mod render;
mod tab_drag;

use gpui::{App, Context, Focusable as _, ScrollHandle, Window};
use ui::prelude::*;

use super::{Shell, ThreadView};
use crate::ToggleDiff;
use crate::agent_view::AgentView;
use crate::followed_tab::FollowedTab;
use crate::machines::ThreadKey;
use crate::panel_layouts::{PanelLayouts, ThreadPanel};
use crate::tabbed_panel::layout::Direction;
use crate::tabbed_panel::{PanelState, PanelTab, PanelTabs};

pub(super) use render::{DraggedPanelEdge, PanelPlacement};
pub(super) use tab_drag::{DraggedPanelTab, PanelTabDrag};

/// A group's tab bar: how far it's scrolled, and its thread's selected tab, kept in view.
#[derive(Default)]
pub(super) struct PanelBar {
    pub(super) scroll: ScrollHandle,
    selected: FollowedTab<(ThreadKey, PanelTab)>,
}

/// What a dragged panel leaves of the thread.
pub(super) const MIN_THREAD_WIDTH: Pixels = px(320.);

impl Shell {
    /// The active thread's tabs as they were left, or with the panel closed the one thing open
    /// in its place (`full_place.rs`).
    pub(super) fn panel_tabs(&self, cx: &App) -> Option<(ThreadKey, PanelTabs)> {
        let key = self.active_thread?;
        Some((key, self.tabs_of(key, cx)))
    }

    /// The tabs that show, for a thread that has its view. With nothing opened there are none.
    pub(super) fn shown_panel(&self, cx: &App) -> Option<(ThreadKey, PanelTabs)> {
        self.panel_tabs(cx)
            .filter(|(key, tabs)| !tabs.is_empty() && self.open_threads.contains_key(key))
    }

    /// The panel as it shows, beside the thread or over its place.
    pub(super) fn side_panel(&self, cx: &App) -> Option<(ThreadKey, PanelTabs)> {
        self.shown_panel(cx)
            .filter(|_| self.panel_state(cx) != PanelState::Closed)
    }

    /// The panel's width once its edge was dragged; until then it follows the window's
    /// (`set_widths`).
    pub(super) fn dragged_panel_width(&self, cx: &App) -> Option<Pixels> {
        self.active_thread
            .and_then(|key| PanelLayouts::width(key, ThreadPanel::Tabbed, cx))
    }

    /// `None` has it follow the window again, as a double-click on its edge does.
    pub(super) fn set_panel_width(&mut self, width: Option<Pixels>, cx: &mut Context<Self>) {
        if let Some(key) = self.active_thread {
            PanelLayouts::set_width(key, ThreadPanel::Tabbed, width, cx);
        }
    }

    /// Changes the active thread's tabs, then shows what they show.
    pub(super) fn update_panel<R>(
        &mut self,
        update: impl FnOnce(&mut PanelTabs) -> R,
        cx: &mut Context<Self>,
    ) -> Option<R> {
        let key = self.active_thread?;
        Some(self.change_panel(|this, cx| this.update_tabs_of(key, update, cx), cx))
    }

    /// Changes what the active thread's tabs or the panel's state are, then shows what they
    /// show. Notes which tabs left their groups, as one of them may have had the focus.
    pub(super) fn change_panel<R>(
        &mut self,
        change: impl FnOnce(&mut Self, &mut Context<Self>) -> R,
        cx: &mut Context<Self>,
    ) -> R {
        let shown = self.shown_panel(cx).map(|(_, tabs)| tabs);
        let result = change(self, cx);
        self.sync_panel(cx);
        let Some(shown) = shown else {
            return result;
        };
        let tabs = self.shown_panel(cx).map(|(_, tabs)| tabs);
        if tabs.is_none() {
            self.refocus_after_panel_close = true;
        }
        let tabs = tabs.unwrap_or_default();
        let now_shown = tabs.shown_tabs();
        for id in shown.visible_groups() {
            let Some(tab) = shown.selected_tab(id) else {
                continue;
            };
            // Beside the panel, the thread shows as itself.
            if now_shown.contains(&tab) || *tab == PanelTab::Own && !self.is_thread_covered(cx) {
                continue;
            }
            if tabs.find(tab).is_none() {
                self.left_panel_tabs.push((id, None));
            } else if !now_shown.is_empty() {
                // Another tab of its group's, or, behind a zoomed group, that one's.
                let next = tabs
                    .selected_tab(id)
                    .filter(|next| now_shown.contains(next))
                    .or(now_shown.first().copied());
                self.left_panel_tabs.push((id, next.cloned()));
            }
        }
        result
    }

    /// The last of `host`'s terminals ended, in its own panel, whichever thread is active.
    pub(super) fn close_terminal_tab_of(&mut self, host: ThreadKey, cx: &mut Context<Self>) {
        if self.active_thread == Some(host) {
            self.update_panel(|tabs| tabs.remove(&PanelTab::Terminal), cx);
        }
        // Also the tab kept for the panel while it's closed.
        PanelLayouts::update_tabs(host, |tabs| tabs.remove(&PanelTab::Terminal), cx);
        self.sync_panel(cx);
    }

    /// Whether the thread has changes to show: a chat has none.
    pub(super) fn has_changes(&self, key: ThreadKey, cx: &App) -> bool {
        !self.thread(key, cx).is_some_and(|thread| thread.is_chat())
    }

    /// Whether a tab no longer belongs in `host`'s panel: its thread was deleted (as its
    /// machine says once it has loaded), or it's `host` itself.
    fn is_gone(&self, host: ThreadKey, tab: &PanelTab, cx: &App) -> bool {
        match tab {
            PanelTab::Own => return false,
            PanelTab::Changes => return !self.has_changes(host, cx),
            // A chat's folder is never shown, and a terminal thread is a terminal already.
            PanelTab::Terminal => {
                return !self.has_changes(host, cx)
                    || self
                        .thread(host, cx)
                        .is_some_and(|thread| thread.terminal.is_some());
            }
            PanelTab::File { .. } => return tab.file_place().is_none(),
            PanelTab::Thread { .. } => {}
        }
        let Some(key) = tab.thread_key() else {
            return true;
        };
        key == host || self.is_deleted(key, cx)
    }

    /// ⌘D and the thread panel's Changes row: the changes open, or are selected, or, shown
    /// already, close. The panel stays as it is. A chat has no changes.
    pub(super) fn toggle_diff(&mut self, _: &ToggleDiff, _: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.active_thread else {
            return;
        };
        if self.has_changes(key, cx) {
            self.update_panel(|tabs| tabs.toggle(PanelTab::Changes), cx);
        }
    }

    /// Opens a tab beside the active thread, focused, or with the panel closed in its place. A
    /// thread this machine doesn't know yet, or the active thread itself, opens in the main
    /// view instead.
    pub(super) fn open_in_panel(
        &mut self,
        tab: PanelTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = match tab.thread_key() {
            Some(key) => {
                // A task delegated to another machine works there.
                let key = self.machines.read(cx).working_thread(key, cx);
                // With the panel closed, and on a phone, it takes the thread's place as any
                // thread does.
                if self.panel_state(cx) == PanelState::Closed
                    || self.active_thread.is_none_or(|host| host == key)
                    || self.thread(key, cx).is_none()
                {
                    self.open_thread(key, window, cx);
                    return;
                }
                PanelTab::thread(key)
            }
            None => tab,
        };
        let Some(host) = self.active_thread else {
            return;
        };
        if self.is_gone(host, &tab, cx) {
            return;
        }
        self.update_panel(|tabs| tabs.open(tab.clone()), cx);
        self.focus_panel_tab = Some(tab);
        cx.notify();
    }

    /// A thread doesn't open beside itself: `open_in_panel` only goes to it in the main view.
    pub(super) fn opens_beside(&self, thread: ThreadKey, cx: &App) -> bool {
        let thread = self.machines.read(cx).working_thread(thread, cx);
        self.active_thread.is_some_and(|host| host != thread)
    }

    /// Drops the tabs of threads that are gone, makes or drops the Changes panel, drops the
    /// views of thread tabs no longer in the panel, and tells the views what shows.
    pub(super) fn sync_panel(&mut self, cx: &mut Context<Self>) {
        let is_in_place = self.opens_in_place(cx);
        let is_full = self.is_panel_full(cx);
        let panel = self.active_thread.map(|key| {
            let gone: Vec<PanelTab> = self
                .tabs_of(key, cx)
                .tabs()
                .map(|(_, tab)| tab.clone())
                .filter(|tab| self.is_gone(key, tab, cx))
                .collect();
            let tabs = self.update_tabs_of(
                key,
                |tabs| {
                    tabs.retain(|tab| !gone.contains(tab));
                    tabs.clone()
                },
                cx,
            );
            (key, tabs)
        });
        let open = panel
            .as_ref()
            .filter(|(key, _)| self.open_threads.contains_key(key));
        // The Changes panel shows while its tab is there, so switching tabs doesn't reload it.
        let changes = open
            .filter(|(_, tabs)| tabs.find(&PanelTab::Changes).is_some())
            .map(|(key, _)| *key);
        self.sync_diff_panel(changes, cx);
        let wanted: Vec<ThreadKey> = open
            .map(|(_, tabs)| {
                tabs.tabs()
                    .filter_map(|(_, tab)| tab.thread_key())
                    .collect()
            })
            .unwrap_or_default();
        let before = self.panel_views.len();
        self.panel_views.retain(|key, _| wanted.contains(key));
        let dropped_files = self.sync_panel_files(cx);
        if self.panel_views.len() < before || dropped_files {
            // A closed tab may have had focus, which goes back to the thread.
            self.refocus_after_panel_close = true;
        }
        let shown_terminal = open.filter(|(_, tabs)| tabs.shows(&PanelTab::Terminal));
        for (key, open_thread) in &self.open_threads {
            if let ThreadView::Agent(view) = &open_thread.view {
                // The terminals' tab, open or not, has the drawer, also while its thread is
                // hidden, so it closes as its last shell ends then.
                let has_tab = self.tabs_of(*key, cx).find(&PanelTab::Terminal).is_some();
                let shown = shown_terminal
                    .filter(|(host, _)| host == key)
                    .map(|(_, tabs)| tabs);
                view.update(cx, |view, cx| {
                    // Only on a phone is there a drawer under a thread.
                    view.set_terminal_in_panel(!self.is_phone, has_tab, cx);
                    view.set_terminal_tab(shown.is_some(), is_full, is_in_place, cx);
                });
            }
        }
        let shows_changes = open
            .filter(|(_, tabs)| tabs.shows(&PanelTab::Changes))
            .map(|(key, _)| *key);
        // A thread that's a tab has its name there, and no header.
        let own_tab = open
            .filter(|(_, tabs)| is_full && !tabs.is_empty())
            .map(|(key, _)| *key);
        for (key, open_thread) in &self.open_threads {
            open_thread
                .view
                .set_diff_open(shows_changes == Some(*key), cx);
            open_thread.view.set_own_tab(own_tab == Some(*key), cx);
            if let ThreadView::Agent(view) = &open_thread.view {
                let open_beside = open
                    .filter(|(host, _)| host == key)
                    .map(|(_, tabs)| {
                        tabs.shown_tabs()
                            .into_iter()
                            .filter_map(PanelTab::thread_key)
                            .filter(|thread| thread.machine == key.machine)
                            .map(|thread| thread.thread)
                            .collect()
                    })
                    .unwrap_or_default();
                view.update(cx, |view, cx| view.set_open_beside(open_beside, cx));
            }
        }
        cx.notify();
    }

    /// Before drawing: a view for each thread tab that shows, focus for a tab just opened, and
    /// focus back on the thread once a focused tab closed. A terminal thread's tab streams
    /// only while it shows.
    pub(super) fn prepare_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel_tab_drag.is_some() && !cx.has_active_drag() {
            self.panel_tab_drag = None;
        }
        if let Some((machine, path, line)) = self.pending_file_open.take() {
            self.open_file_in_panel(machine, &path, line, window, cx);
        }
        let panel = self.shown_panel(cx);
        // Each group's bar keeps its handle, where a dragged tab finds its tabs.
        let groups = panel
            .as_ref()
            .map(|(_, tabs)| tabs.visible_groups())
            .unwrap_or_default();
        self.panel_bars.retain(|id, _| groups.contains(id));
        for id in &groups {
            self.panel_group_focus
                .entry(*id)
                .or_insert_with(|| cx.focus_handle());
            let bar = self.panel_bars.entry(*id).or_default();
            // A dragged tab slides over the bar as it is.
            if self.panel_tab_drag.is_none()
                && let Some((host, tabs)) = &panel
                && let Some(tab) = tabs.selected_tab(*id)
            {
                let selected = tabs.selected(*id);
                let place = tabs
                    .drawn_tabs(*id)
                    .iter()
                    .position(|index| Some(*index) == selected)
                    .unwrap_or_default();
                bar.selected
                    .follow(&bar.scroll, (*host, tab.clone()), place);
            }
        }
        let shown: Vec<PanelTab> = panel
            .map(|(_, tabs)| tabs.shown_tabs().into_iter().cloned().collect())
            .unwrap_or_default();
        for key in shown.iter().filter_map(PanelTab::thread_key) {
            if !self.panel_views.contains_key(&key)
                && let Some(open_thread) = self.start_thread(key, true, window, cx)
            {
                self.panel_views.insert(key, open_thread);
            }
        }
        for tab in shown
            .iter()
            .filter(|tab| matches!(tab, PanelTab::File { .. }))
        {
            self.file_viewer(tab, window, cx);
        }
        self.show_panel_files(&shown, cx);
        for (key, open_thread) in &self.panel_views {
            if let ThreadView::Terminal(view) = &open_thread.view {
                let hidden = !shown.contains(&PanelTab::thread(*key));
                view.update(cx, |view, cx| view.set_hidden(hidden, cx));
            }
        }
        // The last frame drew what had the focus in the group its tab has left.
        let left = std::mem::take(&mut self.left_panel_tabs)
            .into_iter()
            .find(|(group, _)| {
                self.panel_group_focus
                    .get(group)
                    .is_some_and(|focus| focus.contains_focused(window, cx))
            })
            .map(|(_, next)| next);
        let had_focus = self.focus_panel_tab.is_none() && left == Some(None);
        if let Some(tab) = self.focus_panel_tab.take().or(left.flatten()) {
            self.focus_tab(&tab, window, cx);
        }
        // Focus was in what closed, went with its view, or is on something no longer drawn at
        // all, where no key would reach the shell.
        let is_refocusing = std::mem::take(&mut self.refocus_after_panel_close);
        if had_focus
            || is_refocusing
                && (window.focused(cx).is_none()
                    || !self.focus_handle.contains_focused(window, cx)
                    || (self.shown_panel(cx).is_none()
                        && self.panel_focus.contains_focused(window, cx)))
        {
            self.focus_main(window, cx);
        }
        self.panel_group_focus.retain(|id, _| groups.contains(id));
        // Back in sight, what the thread did meanwhile is seen.
        let is_covered = self.is_thread_covered(cx);
        let was_covered = std::mem::replace(&mut self.was_thread_covered, is_covered);
        if was_covered && !is_covered {
            self.mark_active_thread_viewed(window, cx);
        }
        // The thread may have had the focus as it was covered, which shows once it's no longer
        // drawn. On a phone it's the message box's to keep.
        if is_covered && !was_covered && !self.is_phone {
            cx.defer_in(window, |this, _, cx| {
                this.refocus_after_panel_close = true;
                cx.notify();
            });
        }
    }

    /// Focuses what `tab` shows, once it has a view.
    pub(super) fn focus_tab(&self, tab: &PanelTab, window: &mut Window, cx: &mut Context<Self>) {
        let focus = match tab {
            PanelTab::Own => self
                .active_thread
                .and_then(|key| self.open_threads.get(&key))
                .map(|open_thread| open_thread.view.focus_handle(cx)),
            PanelTab::Thread { .. } => tab
                .thread_key()
                .and_then(|key| self.panel_views.get(&key))
                .map(|open_thread| open_thread.view.focus_handle(cx)),
            PanelTab::Changes => self.diff_panel.as_ref().map(|panel| panel.focus_handle(cx)),
            PanelTab::Terminal => self
                .terminal_drawer(cx)
                .map(|drawer| drawer.focus_handle(cx)),
            PanelTab::File { .. } => self.panel_file(tab).map(|viewer| viewer.focus_handle(cx)),
        };
        if let Some(focus) = focus {
            window.focus(&focus, cx);
        }
    }

    /// The terminals the Terminal tab shows: the main view's drawer.
    pub(super) fn terminal_drawer(
        &self,
        cx: &App,
    ) -> Option<gpui::Entity<crate::terminal_drawer::TerminalDrawer>> {
        self.active_agent_view()?.read(cx).terminal_drawer()
    }

    /// ⌘J: the terminals show, focused, or, shown already, they close, running on.
    pub(super) fn toggle_terminal_tab(&mut self, cx: &mut Context<Self>) {
        let shows = self.update_panel(
            |tabs| {
                tabs.toggle(PanelTab::Terminal);
                tabs.shows(&PanelTab::Terminal)
            },
            cx,
        );
        if shows == Some(true) {
            self.focus_panel_tab = Some(PanelTab::Terminal);
        }
    }

    /// The main view's thread, for the panel's New Subchat and the lines a file's tab sends.
    pub(super) fn active_agent_view(&self) -> Option<gpui::Entity<AgentView>> {
        match &self.open_threads.get(&self.active_thread?)?.view {
            ThreadView::Agent(view) => Some(view.clone()),
            ThreadView::Terminal(_) => None,
        }
    }

    /// A tab's click: it shows in its group, focused.
    pub(super) fn select_panel_tab(&mut self, group: u64, index: usize, cx: &mut Context<Self>) {
        self.focus_panel_tab = self
            .update_panel(
                |tabs| {
                    tabs.select(group, index);
                    tabs.group(group)
                        .and_then(|group| group.tabs.get(index).cloned())
                },
                cx,
            )
            .flatten();
        // A click on the file already showing reads it again, as showing another does.
        if let Some(viewer) = self
            .focus_panel_tab
            .as_ref()
            .and_then(|tab| self.panel_file(tab))
            .filter(|viewer| viewer.read(cx).is_shown())
            .cloned()
        {
            viewer.update(cx, |viewer, cx| viewer.reload(cx));
        }
    }

    pub(super) fn close_panel_tab(&mut self, group: u64, index: usize, cx: &mut Context<Self>) {
        self.update_panel(|tabs| tabs.close_tab(group, index), cx);
    }

    /// A group's Close: its tabs, and the group with them unless the thread's own is there.
    pub(super) fn close_panel_group(&mut self, group: u64, cx: &mut Context<Self>) {
        self.update_panel(|tabs| tabs.close_group(group), cx);
    }

    /// Split Right or Split Down in a tab's menu: the tab moves to a new group beside.
    pub(super) fn split_panel_tab(
        &mut self,
        group: u64,
        index: usize,
        direction: Direction,
        cx: &mut Context<Self>,
    ) {
        self.update_panel(|tabs| tabs.split(group, index, direction), cx);
    }

    pub(super) fn toggle_panel_zoom(&mut self, group: u64, cx: &mut Context<Self>) {
        self.update_panel(|tabs| tabs.toggle_zoom(group), cx);
    }

    pub(super) fn focus_panel_group(&mut self, group: u64, cx: &mut Context<Self>) {
        if let Some((key, tabs)) = self.panel_tabs(cx)
            && tabs.focused() != group
        {
            self.update_tabs_of(key, |tabs| tabs.focus_group(group), cx);
            cx.notify();
        }
    }

    /// The + menu's New Subchat: a subchat of the thread, which opens where subchats open.
    pub(super) fn new_subchat_in_panel(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.active_agent_view() {
            view.update(cx, |view, cx| view.new_subchat_beside(cx));
        }
    }

    pub(super) fn can_start_subchat_in_panel(&self, cx: &App) -> bool {
        self.active_agent_view()
            .is_some_and(|view| view.read(cx).can_start_subchat_beside(cx))
    }
}

#[cfg(test)]
impl Shell {
    /// Whether the active thread's Changes tab shows.
    pub(super) fn shows_changes_for_test(&self, cx: &App) -> bool {
        self.panel_tabs(cx)
            .is_some_and(|(_, tabs)| tabs.shows(&PanelTab::Changes))
    }
}
