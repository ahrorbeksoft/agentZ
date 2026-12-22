//! How wide the sidebar and Changes draw in the window there is (`design/panels`, topic 4 B):
//! as the window narrows, Changes shrinks toward its minimum first, then the thread panel, then
//! the sidebar, and they grow back as room returns, keeping the widths set. Only once the
//! minimums don't fit does a panel hide or fill the thread's area. Also dragging the sidebar's
//! edge and the tabbed panel's, which set their widths (topic 3 A).

use gpui::{App, ClickEvent, Context, DragMoveEvent, MouseButton, Pixels, Window, px};
use ui::prelude::*;

use super::tabbed_panel::{DraggedPanelEdge, MIN_THREAD_WIDTH};
use super::{MainView, Shell, ThreadView};
use crate::agent_view::RESIZE_EDGE_SIZE;
use crate::app_settings::is_sidebar_hidden;
use crate::panel_layouts::MIN_TABBED_PANEL_WIDTH as MIN_DIFF_PANEL_WIDTH;
use crate::panel_layouts::{
    DEFAULT_SIDEBAR_WIDTH, MIN_AGENT_PANEL_WIDTH, MIN_SIDEBAR_WIDTH, PanelLayouts,
};
use crate::window_decorations;

/// The narrowest a conversation gets beside the docked thread panel, as the thread's view
/// keeps it.
pub(super) const MIN_CONVERSATION_BESIDE_PANEL: Pixels = px(560.);

/// The sidebar's right edge, being dragged to resize it.
pub(super) struct DraggedSidebarEdge;

/// The widths the panels draw at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fitted {
    pub(super) sidebar: Pixels,
    pub(super) changes: Pixels,
}

/// Fits `sidebar`, `changes` (when shown beside the thread) and the thread, with its docked
/// panel of `agent_panel` px when it has one, into `window` px: each panel gives way toward
/// its minimum in turn, Changes first, then the thread panel (which the thread's view narrows
/// itself), then the sidebar.
pub(super) fn fit(
    window: Pixels,
    sidebar: Pixels,
    changes: Option<Pixels>,
    agent_panel: Option<Pixels>,
) -> Fitted {
    let thread = match agent_panel {
        Some(panel) => MIN_CONVERSATION_BESIDE_PANEL + panel,
        None => MIN_THREAD_WIDTH,
    };
    let mut overflow = (sidebar + changes.unwrap_or(px(0.)) + thread - window).max(px(0.));
    let mut give = |width: Pixels, min: Pixels| {
        let given = overflow.min((width - min).max(px(0.)));
        overflow -= given;
        width - given
    };
    let changes = changes.map_or(px(0.), |changes| give(changes, MIN_DIFF_PANEL_WIDTH));
    if let Some(panel) = agent_panel {
        give(panel, MIN_AGENT_PANEL_WIDTH);
    }
    let sidebar = give(sidebar, MIN_SIDEBAR_WIDTH);
    Fitted { sidebar, changes }
}

/// The widths the panels are set to, and the window they share.
#[derive(Clone, Copy, Debug)]
pub(super) struct SetWidths {
    pub(super) window: Pixels,
    /// None at 0, where the sidebar isn't beside the thread.
    pub(super) sidebar: Pixels,
    /// The tabbed panel's beside the thread, while it's open.
    pub(super) changes: Option<Pixels>,
    /// The tabbed panel takes what the sidebar leaves instead.
    pub(super) is_full_screen: bool,
    /// The thread panel's, while the thread docks it.
    pub(super) agent_panel: Option<Pixels>,
}

impl SetWidths {
    /// The widths they draw at.
    pub(super) fn fit(self) -> Fitted {
        let changes = self.changes.filter(|_| !self.is_full_screen);
        fit(self.window, self.sidebar, changes, self.agent_panel)
    }

    /// Whether the tabbed panel fits beside the thread once the panels have given way. Full
    /// screen, the sidebar gives nothing for it, so what it leaves there doesn't say.
    pub(super) fn panel_fits_beside(self) -> bool {
        let beside = SetWidths {
            is_full_screen: false,
            ..self
        };
        self.window - beside.fit().sidebar >= MIN_THREAD_WIDTH + MIN_DIFF_PANEL_WIDTH
    }
}

impl Shell {
    /// Whether the sidebar sits beside the thread, rather than hidden or a drawer over it.
    pub(super) fn shows_inline_sidebar(&self, window: &Window, cx: &App) -> bool {
        self.view(cx) == MainView::Agents
            && !is_sidebar_hidden(cx)
            && !crate::responsive::sidebar_is_drawer(window)
    }

    pub(super) fn set_widths(&self, window: &Window, cx: &App) -> SetWidths {
        let active_view = self
            .active_thread
            .and_then(|thread| self.open_threads.get(&thread))
            .map(|open_thread| &open_thread.view);
        let panel = self.shown_panel(cx);
        SetWidths {
            window: window_decorations::content_width(window),
            sidebar: if self.shows_inline_sidebar(window, cx) {
                PanelLayouts::sidebar_width(cx)
            } else {
                px(0.)
            },
            changes: panel.as_ref().map(|_| self.panel_width(cx)),
            is_full_screen: panel.is_some_and(|(_, tabs)| tabs.is_full_screen),
            agent_panel: match active_view {
                Some(ThreadView::Agent(view)) => view.read(cx).docked_panel_width(cx),
                _ => None,
            },
        }
    }

    /// The 6 px strip over the sidebar's right border: dragging sets its width, a double-click
    /// puts it back.
    pub(super) fn render_sidebar_edge(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("sidebar-resize-edge")
            .debug_selector(|| "sidebar-resize-edge".into())
            .absolute()
            .right(-RESIZE_EDGE_SIZE / 2.)
            .top_0()
            .h_full()
            .w(RESIZE_EDGE_SIZE)
            .cursor_col_resize()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|_, event: &ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    PanelLayouts::set_sidebar_width(None, cx);
                }
            }))
            .on_drag(DraggedSidebarEdge, |_, _, _, cx| cx.new(|_| gpui::Empty))
    }

    /// The sidebar's edge follows the pointer, from its minimum up to what leaves the thread
    /// and the panels beside it their own. Past that the edge stops, and so does the width
    /// kept: a wider one would show only once a panel closed, as a jump.
    pub(super) fn drag_sidebar_edge(
        &mut self,
        event: &DragMoveEvent<DraggedSidebarEdge>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let widths = self.set_widths(window, cx);
        let sidebar = (event.event.position.x - event.bounds.left())
            .max(MIN_SIDEBAR_WIDTH)
            .round();
        let width = SetWidths { sidebar, ..widths }.fit().sidebar;
        // Unmoved, it may be drawn narrower than set, which it keeps.
        if width != widths.fit().sidebar {
            let width = (width != DEFAULT_SIDEBAR_WIDTH).then_some(width);
            PanelLayouts::set_sidebar_width(width, cx);
        }
    }

    /// The tabbed panel's left edge follows the pointer, as the sidebar's does.
    pub(super) fn drag_tabbed_panel_edge(
        &mut self,
        event: &DragMoveEvent<DraggedPanelEdge>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let widths = self.set_widths(window, cx);
        let changes = (event.bounds.right() - event.event.position.x)
            .max(MIN_DIFF_PANEL_WIDTH)
            .round();
        let width = SetWidths {
            changes: Some(changes),
            ..widths
        }
        .fit()
        .changes;
        if width != widths.fit().changes {
            self.set_panel_width(Some(width), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_gives_way_first_then_the_thread_panel_then_the_sidebar() {
        let sidebar = px(290.);
        let changes = Some(px(520.));
        let panel = Some(px(280.));
        // Room for all: as set.
        let all = px(290. + 520. + 560. + 280.);
        assert_eq!(
            fit(all, sidebar, changes, panel),
            Fitted {
                sidebar,
                changes: px(520.)
            }
        );
        // 100 px short: Changes alone gives.
        assert_eq!(
            fit(all - px(100.), sidebar, changes, panel).changes,
            px(420.)
        );
        // Changes at its 360: the thread panel's 40 px, then the sidebar.
        let fitted = fit(all - px(160. + 40. + 30.), sidebar, changes, panel);
        assert_eq!(fitted.changes, px(360.));
        assert_eq!(fitted.sidebar, px(260.));
        // Past every minimum, each stays at its own.
        let fitted = fit(px(800.), sidebar, changes, panel);
        assert_eq!(
            fitted,
            Fitted {
                sidebar: MIN_SIDEBAR_WIDTH,
                changes: MIN_DIFF_PANEL_WIDTH
            }
        );
        // Without Changes or the thread panel, only the sidebar has to give.
        assert_eq!(fit(px(560.), sidebar, None, None).sidebar, px(240.));
    }
}
