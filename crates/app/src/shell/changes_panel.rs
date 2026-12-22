//! The Changes tab of the tabbed panel: the active thread's `DiffPanel` while its tab is open,
//! those of hidden panels and kept threads as they were left, and what opens it at a file or at
//! the changes against the base branch.

use agentz_protocol::diff::DiffScope;
use gpui::{App, AppContext as _, Context, Entity, Window};

use super::{MainView, Shell};
use crate::diff_panel::{DiffPanel, DiffPanelEvent};
use crate::machines::ThreadKey;
use crate::panel_layouts::PanelLayouts;
use crate::tabbed_panel::PanelTab;

impl Shell {
    /// Shows the Changes panel for `key`, as it was left or a new one, or none. The one shown
    /// before is kept hidden while its thread is open and has its tab, so its place, scope and
    /// viewed files are there on coming back.
    pub(super) fn sync_diff_panel(&mut self, key: Option<ThreadKey>, cx: &mut Context<Self>) {
        let current = self.diff_panel.as_ref().map(|panel| {
            let panel = panel.read(cx);
            ThreadKey {
                machine: panel.client().read(cx).machine(),
                thread: panel.thread_id(),
            }
        });
        if current != key {
            if let (Some(current), Some(panel)) = (current, self.diff_panel.take()) {
                panel.update(cx, |panel, cx| panel.set_hidden(true, cx));
                let events = self._diff_panel_events.take().unwrap_or_default();
                self.hidden_diff_panels.insert(current, (panel, events));
            }
            if let Some(key) = key {
                self.show_diff_panel(key, cx);
            }
        }
        let open_threads = &self.open_threads;
        // In Full Screen they have no tab to stand for them between two looks.
        let is_in_place = self.is_full_screen_mode(cx);
        self.hidden_diff_panels.retain(|key, _| {
            open_threads.contains_key(key)
                && (is_in_place
                    || PanelLayouts::tabs(*key, cx)
                        .find(&PanelTab::Changes)
                        .is_some())
        });
    }

    /// A thread's Changes, shown or as they were left.
    pub(super) fn changes_panel_of(&self, key: ThreadKey, cx: &App) -> Option<Entity<DiffPanel>> {
        self.diff_panel
            .as_ref()
            .filter(|panel| {
                let panel = panel.read(cx);
                panel.thread_id() == key.thread && panel.client().read(cx).machine() == key.machine
            })
            .or_else(|| self.hidden_diff_panels.get(&key).map(|(panel, _)| panel))
            .cloned()
    }

    fn show_diff_panel(&mut self, key: ThreadKey, cx: &mut Context<Self>) {
        if let Some((panel, events)) = self.hidden_diff_panels.remove(&key) {
            panel.update(cx, |panel, cx| panel.set_hidden(false, cx));
            self.diff_panel = Some(panel);
            self._diff_panel_events = Some(events);
            return;
        }
        let panel = self
            .machines
            .read(cx)
            .client(key.machine, cx)
            .map(|client| cx.new(|cx| DiffPanel::new(client, key.thread, cx)));
        self._diff_panel_events = panel.as_ref().map(|panel| {
            vec![
                cx.observe(panel, |_, _, cx| cx.notify()),
                // Opened when the panel next draws, where the window is.
                cx.subscribe(
                    panel,
                    move |this, _, event: &DiffPanelEvent, cx| match event {
                        DiffPanelEvent::OpenFile { path, line } => {
                            this.pending_file_open = Some((key.machine, path.clone(), *line));
                            cx.notify();
                        }
                    },
                ),
            ]
        });
        self.diff_panel = panel;
    }

    /// Shows the thread with its Changes tab open at its changes against the base branch, from
    /// the details card.
    pub(super) fn open_diff_against_base(
        &mut self,
        thread: ThreadKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_changes_of(thread, window, cx);
        if let Some(panel) = &self.diff_panel {
            panel.update(cx, |panel, cx| panel.set_scope(DiffScope::AgainstBase, cx));
        }
    }

    /// A subthread's result's Changes: everything it changed, beside it in the main view.
    pub(super) fn open_all_changes(
        &mut self,
        thread: ThreadKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_changes_of(thread, window, cx);
        if let Some(panel) = &self.diff_panel {
            panel.update(cx, |panel, cx| panel.set_scope(DiffScope::All, cx));
        }
    }

    fn show_changes_of(&mut self, thread: ThreadKey, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_thread != Some(thread) || self.view(cx) != MainView::Agents {
            self.open_thread(thread, window, cx);
        }
        self.open_in_panel(PanelTab::Changes, window, cx);
    }
}
