//! The tabbed panel beside the Threads view's thread (`design/panels`, topics 6 to 11): the
//! active thread's tabs (`crate::tabbed_panel`, each thread's own), the views they show (its
//! changes, its terminals, files, and threads, each live with its own composer), and what ⌘D,
//! a subthread opened as a tab and a group's buttons do.
//! `render.rs` draws it, `tab_drag.rs` moves a dragged tab along its bar or to another group,
//! and `file_tabs.rs` keeps the files' viewers.

mod file_tabs;
mod render;
mod tab_drag;

use gpui::{App, Context, Focusable as _, ScrollHandle, Window};
use ui::prelude::*;

use super::{MainView, Shell, ThreadView};
use crate::ToggleDiff;
use crate::agent_view::AgentView;
use crate::followed_tab::FollowedTab;
use crate::machines::ThreadKey;
use crate::panel_layouts::{PanelLayouts, ThreadPanel};
use crate::tabbed_panel::{PanelTab, PanelTabs, TabGroup};
use agentz_protocol::layout::Direction;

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
    /// The thread whose panel shows: the Threads view's.
    pub(super) fn panel_thread(&self, cx: &App) -> Option<ThreadKey> {
        self.active_thread
            .filter(|_| self.view(cx) == MainView::Agents)
    }

    /// The active thread's tabs as they were left, or in Full Screen the one thing open in its
    /// place (`full_place.rs`).
    pub(super) fn panel_tabs(&self, cx: &App) -> Option<(ThreadKey, PanelTabs)> {
        let key = self.panel_thread(cx)?;
        Some((key, self.tabs_of(key, cx)))
    }

    /// The panel as it shows: open, with tabs, for a thread that has its view.
    pub(super) fn shown_panel(&self, cx: &App) -> Option<(ThreadKey, PanelTabs)> {
        self.panel_tabs(cx).filter(|(key, tabs)| {
            tabs.is_open && !tabs.is_empty() && self.open_threads.contains_key(key)
        })
    }

    /// The panel as it shows beside the thread: in Full Screen there's none.
    pub(super) fn side_panel(&self, cx: &App) -> Option<(ThreadKey, PanelTabs)> {
        self.shown_panel(cx)
            .filter(|_| !self.is_full_screen_mode(cx))
    }

    /// The panel's width once its edge was dragged; until then it follows the window's
    /// (`set_widths`).
    pub(super) fn dragged_panel_width(&self, cx: &App) -> Option<Pixels> {
        self.panel_thread(cx)
            .and_then(|key| PanelLayouts::width(key, ThreadPanel::Tabbed, cx))
    }

    /// `None` has it follow the window again, as a double-click on its edge does.
    pub(super) fn set_panel_width(&mut self, width: Option<Pixels>, cx: &mut Context<Self>) {
        if let Some(key) = self.panel_thread(cx) {
            PanelLayouts::set_width(key, ThreadPanel::Tabbed, width, cx);
        }
    }

    /// Changes the active thread's tabs, then shows what they show.
    pub(super) fn update_panel<R>(
        &mut self,
        update: impl FnOnce(&mut PanelTabs) -> R,
        cx: &mut Context<Self>,
    ) -> Option<R> {
        let key = self.panel_thread(cx)?;
        let shown = self.shown_panel(cx).map(|(_, tabs)| tabs);
        let result = self.update_tabs_of(key, update, cx);
        self.sync_panel(cx);
        if let Some(shown) = shown {
            if self.shown_panel(cx).is_none() {
                self.refocus_after_panel_close = true;
            }
            let tabs = self.tabs_of(key, cx);
            let now_shown = tabs.shown_tabs();
            for id in shown.visible_groups() {
                let Some(tab) = shown.group(id).and_then(TabGroup::selected_tab) else {
                    continue;
                };
                if tabs.find(tab).is_none() {
                    self.left_panel_tabs.push((id, None));
                } else if !now_shown.is_empty() && !now_shown.contains(&tab) {
                    // Another tab of its group's, or, behind a zoomed group, that one's.
                    let next = tabs
                        .group(id)
                        .and_then(TabGroup::selected_tab)
                        .filter(|next| now_shown.contains(next))
                        .or(now_shown.first().copied());
                    self.left_panel_tabs.push((id, next.cloned()));
                }
            }
        }
        Some(result)
    }

    /// The last of `host`'s terminals ended, in its own panel, whichever thread is active.
    pub(super) fn close_terminal_tab_of(&mut self, host: ThreadKey, cx: &mut Context<Self>) {
        if self.panel_thread(cx) == Some(host) {
            self.update_panel(|tabs| tabs.remove(&PanelTab::Terminal), cx);
        }
        // Also the tab kept for the panel while they had the thread's place in Full Screen.
        PanelLayouts::update_tabs(host, |tabs| tabs.remove(&PanelTab::Terminal), cx);
        self.sync_panel(cx);
    }

    /// Whether the thread has changes to show: a chat has none.
    fn has_changes(&self, key: ThreadKey, cx: &App) -> bool {
        !self.thread(key, cx).is_some_and(|thread| thread.is_chat())
    }

    /// Whether a tab no longer belongs in `host`'s panel: its thread was deleted (as its
    /// machine says once it has loaded), or it's `host` itself.
    fn is_gone(&self, host: ThreadKey, tab: &PanelTab, cx: &App) -> bool {
        match tab {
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
        if key == host {
            return true;
        }
        let Some(store) = self.machines.read(cx).projects(key.machine, cx) else {
            return false;
        };
        let store = store.read(cx);
        store.has_snapshot() && store.thread(key.thread).is_none()
    }

    /// ⌘D and the thread panel's Changes row: the Changes tab opens, or is selected, or,
    /// shown already, the panel closes. A chat has no changes.
    pub(super) fn toggle_diff(&mut self, _: &ToggleDiff, _: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.panel_thread(cx) else {
            return;
        };
        if self.has_changes(key, cx) {
            self.update_panel(|tabs| tabs.toggle(PanelTab::Changes), cx);
        }
    }

    /// The thread header's panel button: the tabbed panel hides, or shows as it was left, or
    /// opens at Changes. A chat has none, so its button shows only once it has tabs.
    pub(super) fn toggle_panel(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.panel_thread(cx) else {
            return;
        };
        let first = self.has_changes(key, cx).then_some(PanelTab::Changes);
        self.update_panel(|tabs| tabs.toggle_shown(first), cx);
    }

    /// Opens a tab beside the active thread, focused. A thread this machine doesn't know yet,
    /// or the active thread itself, opens in the main view instead.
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
                // A phone has no panel: threads open full screen there.
                // In Full Screen it takes the thread's place as any thread does.
                if self.is_full_screen_mode(cx)
                    || self.panel_thread(cx).is_none_or(|host| host == key)
                    || self.thread(key, cx).is_none()
                    || crate::responsive::has_phone_chrome(window)
                {
                    self.open_thread(key, window, cx);
                    return;
                }
                PanelTab::thread(key)
            }
            None => tab,
        };
        let Some(host) = self.panel_thread(cx) else {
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
        self.panel_thread(cx).is_some_and(|host| host != thread)
    }

    /// Drops the tabs of threads that are gone, makes or drops the Changes panel, drops the
    /// views of thread tabs no longer in the panel, and tells the views what shows.
    pub(super) fn sync_panel(&mut self, cx: &mut Context<Self>) {
        let is_in_place = self.is_full_screen_mode(cx);
        let panel = self.panel_thread(cx).map(|key| {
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
            .filter(|(key, tabs)| tabs.is_open && self.open_threads.contains_key(key));
        // The Changes panel shows while its tab is open, so switching tabs doesn't reload it.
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
                    // In Full Screen there's no drawer under a thread.
                    view.set_terminal_in_panel(is_in_place || has_tab, has_tab, cx);
                    view.set_terminal_tab(
                        shown.is_some(),
                        shown.is_some_and(|tabs| tabs.is_full_screen),
                        is_in_place,
                        cx,
                    );
                });
            }
        }
        let shows_changes = open
            .filter(|(_, tabs)| tabs.shows(&PanelTab::Changes))
            .map(|(key, _)| *key);
        let shown = open
            .filter(|(_, tabs)| !tabs.is_empty())
            .map(|(key, _)| *key);
        // Only the Threads view's thread has the panel, in Side; a chat's button waits for tabs.
        let can_show = panel.as_ref().and_then(|(key, tabs)| {
            (!is_in_place && (!tabs.is_empty() || self.has_changes(*key, cx))).then_some(*key)
        });
        for (key, open_thread) in &self.open_threads {
            open_thread
                .view
                .set_diff_open(shows_changes == Some(*key), cx);
            if let ThreadView::Agent(view) = &open_thread.view {
                let tabbed_panel = (can_show == Some(*key)).then_some(shown == Some(*key));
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
                view.update(cx, |view, cx| {
                    view.set_tabbed_panel(tabbed_panel, cx);
                    view.set_open_beside(open_beside, cx);
                });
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
                && let Some(group) = tabs.group(*id)
                && let Some(tab) = group.selected_tab()
            {
                bar.selected
                    .follow(&bar.scroll, (*host, tab.clone()), group.selected);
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
    }

    /// Focuses what `tab` shows, once it has a view.
    pub(super) fn focus_tab(&self, tab: &PanelTab, window: &mut Window, cx: &mut Context<Self>) {
        let focus = match tab {
            PanelTab::Thread { .. } => tab
                .thread_key()
                .and_then(|key| self.panel_views.get(&key))
                .map(|open_thread| open_thread.view.focus_handle(cx)),
            PanelTab::Changes => self.diff_panel.as_ref().map(|panel| panel.focus_handle(cx)),
            PanelTab::Terminal => self
                .terminal_drawer(cx)
                .map(|drawer| drawer.focus_handle(cx)),
            PanelTab::File { .. } => self
                .panel_file(tab, cx)
                .map(|viewer| viewer.focus_handle(cx)),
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

    /// ⌘J with the terminals in the panel: their tab shows, focused, or the panel hides.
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
            .and_then(|tab| self.panel_file(tab, cx))
            .filter(|viewer| viewer.read(cx).is_shown())
            .cloned()
        {
            viewer.update(cx, |viewer, cx| viewer.reload(cx));
        }
    }

    pub(super) fn close_panel_tab(&mut self, group: u64, index: usize, cx: &mut Context<Self>) {
        self.update_panel(|tabs| tabs.close_tab(group, index), cx);
    }

    /// A group's Close: the group with its tabs, or, the last one, the panel, keeping its
    /// tabs for ⌘D.
    pub(super) fn close_panel_group(&mut self, group: u64, cx: &mut Context<Self>) {
        self.update_panel(
            |tabs| {
                if tabs.group_count() > 1 {
                    tabs.close_group(group);
                } else {
                    tabs.is_open = false;
                    tabs.is_full_screen = false;
                }
            },
            cx,
        );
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

    pub(super) fn toggle_panel_full_screen(&mut self, cx: &mut Context<Self>) {
        self.update_panel(|tabs| tabs.is_full_screen = !tabs.is_full_screen, cx);
    }

    /// Leaves full screen, which hides the thread, as something of the thread's takes the focus:
    /// what's typed next would go nowhere otherwise. Returns whether the panel was full screen.
    /// In Full Screen, what has the thread's place goes instead.
    pub(super) fn leave_panel_full_screen(&mut self, cx: &mut Context<Self>) -> bool {
        if self.is_full_screen_mode(cx) {
            return self.leave_full_place(cx);
        }
        self.shown_panel(cx)
            .is_some_and(|(_, tabs)| tabs.is_full_screen)
            && self
                .update_panel(|tabs| tabs.is_full_screen = false, cx)
                .is_some()
    }

    pub(super) fn focus_panel_group(&mut self, group: u64, cx: &mut Context<Self>) {
        let key = self.panel_thread(cx);
        if let Some(key) = key
            && PanelLayouts::tabs(key, cx).focused() != group
        {
            PanelLayouts::update_tabs(key, |tabs| tabs.focus_group(group), cx);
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
