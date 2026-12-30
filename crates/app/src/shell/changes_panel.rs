//! The Changes tab of the tabbed panel: the active thread's `DiffPanel` while its tab is open,
//! those of hidden panels and kept threads as they were left, and what opens it at a file or at
//! the changes against the base branch.

use agentz_protocol::diff::DiffScope;
use gpui::{App, AppContext as _, Context, Entity, Window};

use super::{Shell, ThreadView};
use crate::diff_panel::{DiffPanel, DiffPanelEvent};
use crate::machines::ThreadKey;
use crate::tabbed_panel::PanelTab;

impl Shell {
    /// Shows the Changes panel for `key`, as it was left or a new one, or none. The one shown
    /// before is kept hidden while its thread is open, so its place, scope and viewed files are
    /// there on coming back, after ⌘D closed it too.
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
        let (open_threads, panel_views) = (&self.open_threads, &self.panel_views);
        self.hidden_diff_panels
            .retain(|key, _| open_threads.contains_key(key) || panel_views.contains_key(key));
        self.tell_changes_scope(cx);
    }

    /// Tells the thread's view whether its Changes are those against the base, which its Details
    /// row then hides rather than shows.
    fn tell_changes_scope(&self, cx: &mut App) {
        let Some(panel) = &self.diff_panel else {
            return;
        };
        let panel = panel.read(cx);
        let key = ThreadKey {
            machine: panel.client().read(cx).machine(),
            thread: panel.thread_id(),
        };
        let is_against_base = panel.scope() == DiffScope::AgainstBase;
        if let Some(ThreadView::Agent(view)) = self.open_threads.get(&key).map(|open| &open.view) {
            view.update(cx, |view, cx| {
                view.set_diff_against_base(is_against_base, cx)
            });
        }
    }

    /// The Changes panel while it can be seen, where it says what its key would undo.
    pub(super) fn changes_in_sight(&self, cx: &App) -> Option<&Entity<DiffPanel>> {
        let (_, tabs) = self.shown_panel(cx)?;
        self.diff_panel
            .as_ref()
            .filter(|_| self.settings_page.is_none() && tabs.shows(&PanelTab::Changes))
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
                cx.observe(panel, |this, _, cx| {
                    this.tell_changes_scope(cx);
                    cx.notify();
                }),
                // Opened when the panel next draws, where the window is.
                cx.subscribe(
                    panel,
                    move |this, _, event: &DiffPanelEvent, cx| match event {
                        DiffPanelEvent::OpenFile { path, line } => {
                            this.pending_file_open = Some((key.machine, path.clone(), *line));
                            cx.notify();
                        }
                        // Details counts the thread's changes, which no turn's end tells it of.
                        DiffPanelEvent::Reverted => {
                            if let Some(ThreadView::Agent(view)) =
                                this.open_threads.get(&key).map(|open| &open.view)
                            {
                                view.update(cx, |view, cx| view.reload_base_changes(cx));
                            }
                        }
                    },
                ),
            ]
        });
        self.diff_panel = panel;
    }

    /// Shows the thread with its Changes tab open at `scope`: its changes against the base
    /// branch from the details card, or all its turns' from the count in a terminal's header.
    pub(super) fn open_changes_at(
        &mut self,
        thread: ThreadKey,
        scope: DiffScope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_changes_of(thread, window, cx);
        if let Some(panel) = &self.diff_panel {
            panel.update(cx, |panel, cx| panel.set_scope(scope, cx));
        }
    }

    fn show_changes_of(&mut self, thread: ThreadKey, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_thread != Some(thread) {
            self.open_thread(thread, window, cx);
        }
        self.open_in_panel(PanelTab::Changes, window, cx);
    }
}
