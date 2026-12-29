//! The side panel's tabs (`design/panels`, topics 6 to 11): the active thread's
//! (`crate::tabbed_panel`, each thread's own), the views they show (its changes, files, threads,
//! each live with its own composer, and the thread itself while the panel is full screen), and
//! what ⌘D, a subthread opened as a tab and a group's buttons do. `side_panel.rs` has the state
//! it's in, and `terminals.rs` the terminals' tabs.
//! `render.rs` draws it, `menus.rs` has a tab's menu, the + and the list of tabs, `keys.rs` what
//! its keys do, `tab_drag.rs` moves a dragged tab along its bar or to another group,
//! and `file_tabs.rs` keeps the files' viewers.

mod file_tabs;
mod keys;
mod menus;
mod render;
mod tab_drag;

use gpui::{App, Context, Focusable as _, ScrollHandle, Window};
use ui::prelude::*;

use super::{Shell, ThreadView};
use crate::ToggleDiff;
use crate::agent_view::AgentView;
use crate::followed_tab::{Follow, FollowedTab};
use crate::machines::ThreadKey;
use crate::panel_layouts::{PanelLayouts, ThreadPanel};
use crate::tab_line::LineFit;
use crate::tabbed_panel::layout::Direction;
use crate::tabbed_panel::{PanelState, PanelTab, PanelTabs};

pub use keys::{KEY_CONTEXT, init as init_keys};
pub(super) use render::{DraggedPanelEdge, PanelPlacement};
pub(super) use tab_drag::{DraggedPanelTab, PanelTabDrag};

/// A group's tab bar: how far it's scrolled, and its thread's selected tab, kept in view.
#[derive(Default)]
pub(super) struct PanelBar {
    pub(super) scroll: ScrollHandle,
    selected: FollowedTab<(ThreadKey, PanelTab)>,
    follow: Follow,
    fit: LineFit,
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
            PanelTab::Terminal { .. } => {
                return tab
                    .terminal_place()
                    .is_none_or(|(thread, number)| self.is_terminal_gone(thread, number, cx));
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
        // Under Settings they would take the keys out of sight.
        if self.has_sheet() {
            return;
        }
        let Some(key) = self.active_thread else {
            return;
        };
        if self.has_changes(key, cx) {
            self.close_phone_sheet(cx);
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

    /// Closes the tabs of `thread`'s that no longer belong there, and gives the rest.
    pub(super) fn drop_gone_tabs(
        &mut self,
        thread: ThreadKey,
        cx: &mut Context<Self>,
    ) -> PanelTabs {
        let gone: Vec<PanelTab> = self
            .tabs_of(thread, cx)
            .tabs()
            .map(|(_, tab)| tab.clone())
            .filter(|tab| self.is_gone(thread, tab, cx))
            .collect();
        self.update_tabs_of(
            thread,
            |tabs| {
                tabs.retain(|tab| !gone.contains(tab));
                tabs.clone()
            },
            cx,
        )
    }

    /// Drops the tabs of threads that are gone, makes or drops the Changes panel, hides the
    /// views of thread tabs no longer in the panel, and tells the views what shows.
    pub(super) fn sync_panel(&mut self, cx: &mut Context<Self>) {
        let is_full = self.is_panel_full(cx);
        let panel = self
            .active_thread
            .map(|key| (key, self.drop_gone_tabs(key, cx)));
        self.end_lost_tab_drag(panel.as_ref());
        let open = panel
            .as_ref()
            .filter(|(key, _)| self.open_threads.contains_key(key));
        // The Changes panel stays while its tab is there, as it was left (`prepare_panel` tells
        // it whether it shows).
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
        let gone: Vec<ThreadKey> = self
            .panel_views
            .keys()
            .filter(|key| !wanted.contains(key))
            .copied()
            .collect();
        let dropped_files = self.sync_panel_files(cx);
        if !gone.is_empty() || dropped_files {
            // A closed tab may have had focus, which goes back to the thread.
            self.refocus_after_panel_close = true;
        }
        if !gone.is_empty() {
            self.keep_tab_views(gone, cx);
        }
        self.drop_terminal_views(cx);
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
            if let ThreadView::Terminal(view) = &open_thread.view {
                view.update(cx, |view, cx| view.set_panel_tab(false, cx));
            }
            if let ThreadView::Agent(view) = &open_thread.view {
                let shown = open
                    .filter(|(host, _)| host == key)
                    .map(|(_, tabs)| tabs.shown_tabs())
                    .unwrap_or_default();
                let open_beside = shown
                    .iter()
                    .filter_map(|tab| tab.thread_key())
                    .filter(|thread| thread.machine == key.machine)
                    .map(|thread| thread.thread)
                    .collect();
                let terminals = shown
                    .iter()
                    .filter_map(|tab| tab.terminal_place())
                    .filter(|(thread, _)| thread == key)
                    .map(|(_, number)| number)
                    .collect();
                view.update(cx, |view, cx| {
                    view.set_open_beside(open_beside, cx);
                    view.set_shown_terminals(terminals, cx);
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
        self.follow_panel_focus(window, cx);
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
            bar.follow = Follow::Not;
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
                bar.follow = bar
                    .selected
                    .follow(&bar.scroll, (*host, tab.clone()), place);
            }
        }
        let shown: Vec<PanelTab> = panel
            .map(|(_, tabs)| tabs.shown_tabs().into_iter().cloned().collect())
            .unwrap_or_default();
        for key in shown.iter().filter_map(PanelTab::thread_key) {
            self.view_in_tab(key, window, cx);
        }
        for tab in shown
            .iter()
            .filter(|tab| matches!(tab, PanelTab::File { .. }))
        {
            self.file_viewer(tab, window, cx);
        }
        if let Some(changes) = &self.diff_panel {
            let is_shown = shown.contains(&PanelTab::Changes) && !self.has_sheet();
            changes.update(cx, |changes, cx| changes.set_shown(is_shown, cx));
        }
        self.show_panel_files(&shown, cx);
        self.prepare_terminals(&shown, cx);
        for (key, open_thread) in &self.panel_views {
            if let ThreadView::Terminal(view) = &open_thread.view {
                let hidden = !shown.contains(&PanelTab::thread(*key));
                view.update(cx, |view, cx| {
                    view.set_hidden(hidden, cx);
                    view.set_panel_tab(true, cx);
                });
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
        // A modal has the keys, and Go To opened as a file goes would lose them to the thread
        // behind it: what's to have them waits until it closes.
        let has_modal = self.shown_modal(cx).is_some();
        if !has_modal && let Some(tab) = self.focus_panel_tab.take().or(left.flatten()) {
            self.focus_tab(&tab, window, cx);
            // Something new is known to be in its group, for the outline, only once drawn.
            cx.defer_in(window, |_, _, cx| cx.notify());
        }
        // Focus was in what closed, went with its view, or is on something no longer drawn at
        // all, where no key would reach the shell.
        let is_refocusing = !has_modal && std::mem::take(&mut self.refocus_after_panel_close);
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
        // Back in sight, what a thread did meanwhile is seen.
        let threads = self.shown_threads(cx);
        let before = std::mem::replace(&mut self.drawn_threads, threads);
        if self
            .drawn_threads
            .iter()
            .any(|thread| !before.contains(thread))
        {
            self.mark_shown_threads_viewed(window, cx);
        }
        // A login that comes back with its thread takes the keys from the message box under it.
        let login_is_back = self
            .login_dialog
            .as_ref()
            .is_some_and(|(thread, ..)| !before.contains(thread) && self.shown_login().is_some());
        if login_is_back && let Some(shown) = self.shown_modal(cx) {
            window.focus(&shown.focus_handle, cx);
        }
        let is_covered = self.is_thread_covered(cx);
        let was_covered = std::mem::replace(&mut self.was_thread_covered, is_covered);
        // The thread may have had the focus as it was covered, which shows once it's no longer
        // drawn. On a phone it's the message box's to keep.
        if is_covered && !was_covered && !self.is_phone {
            cx.defer_in(window, |this, _, cx| {
                this.refocus_after_panel_close = true;
                cx.notify();
            });
        }
    }

    /// The group with the keys is the focused one, also where they moved without a press in
    /// it, as another group's tab closes. A press on a bar, which is nothing to type in, gives
    /// them to what its group shows.
    fn follow_panel_focus(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.focus_panel_tab.is_some()
            || !self.left_panel_tabs.is_empty()
            || self.panel_tab_drag.is_some()
        {
            return;
        }
        let Some((host, tabs)) = self.shown_panel(cx) else {
            return;
        };
        if self.panel_focus.is_focused(window) {
            self.focus_panel_tab = tabs.selected_tab(tabs.focused()).cloned();
            return;
        }
        let focused = tabs.visible_groups().into_iter().find(|id| {
            self.panel_group_focus
                .get(id)
                .is_some_and(|focus| focus.contains_focused(window, cx))
        });
        if let Some(id) = focused.filter(|id| *id != tabs.focused()) {
            self.update_tabs_of(host, |tabs| tabs.focus_group(id), cx);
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
            PanelTab::Terminal { .. } => {
                self.terminal_view_of(tab).map(|view| view.focus_handle(cx))
            }
            PanelTab::File { .. } => self.panel_file(tab).map(|viewer| viewer.focus_handle(cx)),
        };
        if let Some(focus) = focus {
            window.focus(&focus, cx);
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
        self.note_terminal_shown(self.focus_panel_tab.clone().as_ref());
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

    /// A tab's Close Others: the thread's own stays too.
    pub(super) fn close_other_panel_tabs(
        &mut self,
        group: u64,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        self.update_panel(|tabs| tabs.close_others(group, index), cx);
    }

    /// A group's Close, and Close All in a tab's menu: its tabs, and the group with them unless the thread's own is there.
    pub(super) fn close_panel_group(&mut self, group: u64, cx: &mut Context<Self>) {
        self.update_panel(|tabs| tabs.close_group(group), cx);
    }

    /// Moves a tab of the open thread's panel, which has the keys where it lands.
    fn move_panel_tab(
        &mut self,
        group: u64,
        index: usize,
        move_tab: impl FnOnce(&mut PanelTabs) -> bool,
        cx: &mut Context<Self>,
    ) {
        let moved = self.update_panel(
            |tabs| {
                let tab = tabs.group(group)?.tabs.get(index)?.clone();
                move_tab(tabs).then_some(tab)
            },
            cx,
        );
        if let Some(tab) = moved.flatten() {
            self.note_terminal_shown(Some(&tab));
            self.focus_panel_tab = Some(tab);
        }
    }

    /// Split Right or Split Down in a tab's menu: the tab moves to a new group beside.
    pub(super) fn split_panel_tab(
        &mut self,
        group: u64,
        index: usize,
        direction: Direction,
        cx: &mut Context<Self>,
    ) {
        self.move_panel_tab(group, index, |tabs| tabs.split(group, index, direction), cx);
    }

    pub(super) fn toggle_panel_zoom(&mut self, group: u64, cx: &mut Context<Self>) {
        self.focus_panel_tab = self
            .update_panel(
                |tabs| {
                    tabs.toggle_zoom(group);
                    tabs.selected_tab(group).cloned()
                },
                cx,
            )
            .flatten();
    }

    pub(super) fn focus_panel_group(&mut self, group: u64, cx: &mut Context<Self>) {
        if let Some((key, tabs)) = self.panel_tabs(cx)
            && tabs.focused() != group
        {
            self.update_tabs_of(key, |tabs| tabs.focus_group(group), cx);
            self.note_terminal_shown(tabs.selected_tab(group));
            cx.notify();
        }
    }

    /// A group's + opens in it, though the keys were in another group, which its menu gives
    /// them back to.
    pub(super) fn go_to_panel_group(&mut self, group: u64, cx: &mut Context<Self>) {
        self.focus_panel_group(group, cx);
        self.focus_panel_tab = self
            .panel_tabs(cx)
            .and_then(|(_, tabs)| tabs.selected_tab(group).cloned());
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
