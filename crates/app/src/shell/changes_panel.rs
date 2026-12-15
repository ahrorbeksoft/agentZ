//! The Changes tab of the tabbed panel: the one `DiffPanel` kept for the active thread while its
//! tab is open, and what opens it at a file or at the changes against the base branch.

use std::path::PathBuf;

use agentz_protocol::diff::DiffScope;
use gpui::{AppContext as _, Context, Window};

use super::{MainView, Shell};
use crate::diff_panel::{DiffPanel, DiffPanelEvent};
use crate::machines::ThreadKey;
use crate::tabbed_panel::PanelTab;

impl Shell {
    /// Makes the Changes panel for `key`, or drops it with `None`. Only one is kept, so hidden
    /// threads don't reload theirs.
    pub(super) fn sync_diff_panel(&mut self, key: Option<ThreadKey>, cx: &mut Context<Self>) {
        let Some(key) = key else {
            self.diff_panel = None;
            self._diff_panel_events = None;
            return;
        };
        let is_current = self.diff_panel.as_ref().is_some_and(|panel| {
            let panel = panel.read(cx);
            panel.thread_id() == key.thread && panel.client().read(cx).machine() == key.machine
        });
        if is_current {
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

    /// Shows the thread with its Changes tab open at the file's changes.
    pub(super) fn open_diff_file(
        &mut self,
        thread: ThreadKey,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_changes_of(thread, window, cx);
        if let Some(panel) = &self.diff_panel {
            panel.update(cx, |panel, cx| panel.reveal_file(path, cx));
        }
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

    fn show_changes_of(&mut self, thread: ThreadKey, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_thread != Some(thread) || self.view != MainView::Agents {
            self.open_thread(thread, window, cx);
        }
        self.open_in_panel(PanelTab::Changes, window, cx);
    }
}
