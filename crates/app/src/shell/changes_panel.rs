//! The Changes panel beside a thread: each thread's own layout (shown, width, full screen),
//! kept on this device by `panel_layouts`, dragging its edge, and the one `DiffPanel` kept for
//! the active thread.

use std::path::PathBuf;

use agentz_protocol::diff::DiffScope;
use gpui::{App, Context, Entity, Window};
use ui::prelude::*;

use super::{MainView, Shell};
use crate::ToggleDiff;
use crate::diff_panel::{DIFF_PANEL_WIDTH, DiffPanel, DiffPanelEvent};
use crate::machines::ThreadKey;
use crate::panel_layouts::{PanelLayouts, ThreadPanel};

pub(super) const MIN_DIFF_PANEL_WIDTH: Pixels = crate::panel_layouts::MIN_TABBED_PANEL_WIDTH;

/// What a dragged Changes panel leaves of the thread.
pub(super) const MIN_THREAD_WIDTH: Pixels = px(320.);

/// The Changes panel's left edge, being dragged to resize it.
pub(super) struct DraggedDiffEdge;

/// How a thread's Changes panel was left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct DiffLayout {
    pub(super) is_shown: bool,
    /// As its left edge was last dragged, or `None` for its default.
    pub(super) set_width: Option<Pixels>,
    /// It fills the thread's area.
    pub(super) is_full_screen: bool,
}

impl DiffLayout {
    pub(super) fn width(&self) -> Pixels {
        self.set_width.unwrap_or(DIFF_PANEL_WIDTH)
    }
}

impl Shell {
    pub(super) fn toggle_diff(&mut self, _: &ToggleDiff, _: &mut Window, cx: &mut Context<Self>) {
        self.update_diff_layout(|layout| layout.is_shown = !layout.is_shown, cx);
        self.sync_diff_panel(cx);
    }

    /// How the active thread's changes were left.
    pub(super) fn diff_layout(&self, cx: &App) -> DiffLayout {
        let Some(key) = self.active_thread else {
            return DiffLayout::default();
        };
        let (is_shown, is_full_screen) = PanelLayouts::changes_state(key, cx);
        DiffLayout {
            is_shown,
            set_width: PanelLayouts::width(key, ThreadPanel::Changes, cx),
            is_full_screen,
        }
    }

    pub(super) fn update_diff_layout(
        &mut self,
        update: impl FnOnce(&mut DiffLayout),
        cx: &mut App,
    ) {
        let Some(key) = self.active_thread else {
            return;
        };
        let before = self.diff_layout(cx);
        let mut layout = before;
        update(&mut layout);
        if layout.set_width != before.set_width {
            PanelLayouts::set_width(key, ThreadPanel::Changes, layout.set_width, cx);
        }
        PanelLayouts::set_changes_state(key, layout.is_shown, layout.is_full_screen, cx);
    }

    /// Shows the active thread's changes when they're wanted, and tells the views. A chat has
    /// none to show.
    pub(super) fn sync_diff_panel(&mut self, cx: &mut Context<Self>) {
        let thread_id = self.active_thread.filter(|key| {
            self.diff_layout(cx).is_shown
                && self.view == MainView::Agents
                && !self.thread(*key, cx).is_some_and(|thread| thread.is_chat())
        });
        match thread_id {
            Some(key) => {
                let is_current = self.diff_panel.as_ref().is_some_and(|panel| {
                    let panel = panel.read(cx);
                    panel.thread_id() == key.thread
                        && panel.client().read(cx).machine() == key.machine
                });
                if !is_current {
                    let panel = self
                        .machines
                        .read(cx)
                        .client(key.machine, cx)
                        .map(|client| cx.new(|cx| DiffPanel::new(client, key.thread, cx)));
                    self._diff_panel_events = panel.as_ref().map(|panel| {
                        vec![
                            cx.subscribe(panel, Self::handle_diff_panel_event),
                            cx.observe(panel, |_, _, cx| cx.notify()),
                        ]
                    });
                    self.diff_panel = panel;
                }
            }
            None => {
                self.diff_panel = None;
                self._diff_panel_events = None;
            }
        }
        let is_full_screen = self.diff_layout(cx).is_full_screen;
        if let Some(panel) = &self.diff_panel {
            panel.update(cx, |panel, cx| panel.set_full_screen(is_full_screen, cx));
        }
        for (open_thread_id, open_thread) in &self.open_threads {
            let is_diff_open = thread_id == Some(*open_thread_id);
            open_thread.view.set_diff_open(is_diff_open, cx);
        }
        cx.notify();
    }

    /// Shows the thread with its diff panel open at the file's changes.
    pub(super) fn open_diff_file(
        &mut self,
        thread: ThreadKey,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_thread != Some(thread) || self.view != MainView::Agents {
            self.open_thread(thread, window, cx);
        }
        self.update_diff_layout(|layout| layout.is_shown = true, cx);
        self.sync_diff_panel(cx);
        if let Some(panel) = &self.diff_panel {
            panel.update(cx, |panel, cx| panel.reveal_file(path, cx));
        }
    }

    /// Shows the thread with its diff panel open at its changes against the base branch, from
    /// the details card.
    pub(super) fn open_diff_against_base(
        &mut self,
        thread: ThreadKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_thread != Some(thread) || self.view != MainView::Agents {
            self.open_thread(thread, window, cx);
        }
        self.update_diff_layout(|layout| layout.is_shown = true, cx);
        self.sync_diff_panel(cx);
        if let Some(panel) = &self.diff_panel {
            panel.update(cx, |panel, cx| panel.set_scope(DiffScope::AgainstBase, cx));
        }
    }

    fn handle_diff_panel_event(
        &mut self,
        _: Entity<DiffPanel>,
        event: &DiffPanelEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            DiffPanelEvent::Close => self.update_diff_layout(
                |layout| {
                    layout.is_shown = false;
                    layout.is_full_screen = false;
                },
                cx,
            ),
            DiffPanelEvent::ToggleFullScreen => {
                self.update_diff_layout(|layout| layout.is_full_screen = !layout.is_full_screen, cx)
            }
        }
        self.sync_diff_panel(cx);
    }
}
