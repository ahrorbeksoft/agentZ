//! How wide the sidebar and Changes draw in the window there is (`design/panels`, topic 4 B):
//! as the window narrows, Changes shrinks toward its minimum first, then the thread panel, then
//! the sidebar, and they grow back as room returns, keeping the widths set. Only once the
//! minimums don't fit does a panel hide or fill the thread's area. Until its edge is dragged,
//! the tabbed panel's width follows the window's (`design/small-and-wide`, topics 24 C and
//! 25 A): on a laptop the thread panel makes way for it, on a wide window it has half the
//! room or more. Also dragging the sidebar's edge and the tabbed panel's, which set their
//! widths (topic 3 A).

use gpui::{AnyElement, App, Context, DragMoveEvent, Pixels, Window, px};
use ui::prelude::*;

use super::tabbed_panel::{DraggedPanelEdge, MIN_THREAD_WIDTH};
use super::title_bar::TITLE_BAR_HEIGHT;
use super::{Shell, ThreadView};
use crate::agent_view::render_resize_edge;
use crate::app_settings::is_sidebar_hidden;
use crate::panel_layouts::MIN_TABBED_PANEL_WIDTH as MIN_DIFF_PANEL_WIDTH;
use crate::panel_layouts::{
    DEFAULT_SIDEBAR_WIDTH, MIN_AGENT_PANEL_WIDTH, MIN_SIDEBAR_WIDTH, PanelLayouts,
};
use crate::view_part::{ViewPart, still};
use crate::window_decorations;

/// The narrowest a conversation gets beside the docked thread panel, as the thread's view
/// keeps it.
pub(super) const MIN_CONVERSATION_BESIDE_PANEL: Pixels = px(560.);

/// The widest the conversation gets beside the tabbed panel until its edge is dragged: a wider
/// window is the panel's.
const MAX_CONVERSATION_BESIDE_TABS: Pixels = px(860.);

/// The room the tabbed panel needs beside the docked thread panel: with less, the thread panel
/// makes way for it.
const ROOM_BESIDE_DOCKED_PANEL: Pixels = px(510.);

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

/// Whether `window` has room for the tabbed panel with the thread panel docked, of
/// `agent_panel` px. It goes by the widths panels have until they're dragged, so dragging an
/// edge never takes the thread panel away.
fn fits_docked_panel(window: Pixels, has_sidebar: bool, agent_panel: Pixels) -> bool {
    let sidebar = if has_sidebar {
        DEFAULT_SIDEBAR_WIDTH
    } else {
        px(0.)
    };
    window >= sidebar + MIN_CONVERSATION_BESIDE_PANEL + agent_panel + ROOM_BESIDE_DOCKED_PANEL
}

/// The tabbed panel's width until it's dragged, in what the sidebar and the docked thread
/// panel leave, `room` px: all but the conversation's 560 px on a laptop, half on a wide
/// window, and what the conversation has no use for on a wider one.
fn default_panel_width(room: Pixels, is_docked: bool) -> Pixels {
    let conversation = if is_docked {
        (room / 2.)
            .round()
            .clamp(MIN_CONVERSATION_BESIDE_PANEL, MAX_CONVERSATION_BESIDE_TABS)
    } else {
        MIN_CONVERSATION_BESIDE_PANEL
    };
    (room - conversation).max(MIN_DIFF_PANEL_WIDTH)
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
    /// The thread panel's, while the thread docks it with nothing open beside it.
    pub(super) agent_panel: Option<Pixels>,
    /// The tabbed panel beside the thread leaves the thread panel no room to dock.
    pub(super) is_agent_panel_undocked: bool,
}

impl SetWidths {
    /// The widths they draw at.
    pub(super) fn fit(self) -> Fitted {
        let changes = self.changes.filter(|_| !self.is_full_screen);
        if !self.undocks_agent_panel() {
            return fit(self.window, self.sidebar, changes, self.agent_panel);
        }
        // The docked panel may have narrowed the sidebar. Opening something in its place keeps
        // it so, or the sidebar would widen just as the thread loses room.
        let sidebar = fit(self.window, self.sidebar, None, self.agent_panel).sidebar;
        fit(self.window, sidebar, changes, None)
    }

    /// Whether the thread panel makes way for the tabbed panel. Full screen, the thread is a tab
    /// of that one, with its panel in it where its own width has room.
    pub(super) fn undocks_agent_panel(self) -> bool {
        self.is_agent_panel_undocked && !self.is_full_screen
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
        !self.is_phone && !is_sidebar_hidden(cx) && !crate::responsive::sidebar_is_drawer(window)
    }

    /// That a change was refused as its machine is offline, at the bottom of the window while
    /// the sidebar, which says it above its foot, is out of sight.
    pub(super) fn render_refusal_notice(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        let shows_sidebar = if self.is_phone {
            !self.mobile_showing_thread
        } else {
            self.shows_inline_sidebar(window, cx) || self.tablet_drawer_open
        };
        if shows_sidebar {
            return None;
        }
        let notice = self.sidebar.read(cx).render_refusal_notice(cx)?;
        let insets = crate::responsive::SafeAreaInsets::current();
        // Over a phone's message box rather than on it.
        let gap = if self.is_phone { px(72.) } else { px(8.) };
        Some(
            h_flex()
                .absolute()
                .left_0()
                .right_0()
                .bottom(insets.bottom + gap)
                .justify_center()
                .child(notice)
                .into_any_element(),
        )
    }

    pub(super) fn set_widths(&self, window: &Window, cx: &App) -> SetWidths {
        let panel = self.side_panel(cx);
        SetWidths {
            is_full_screen: panel.is_some() && self.is_panel_full(cx),
            ..self.set_widths_with(panel.is_some(), window, cx)
        }
    }

    /// The widths with the tabbed panel open beside the thread or not, as opening or closing it
    /// would leave them.
    pub(super) fn set_widths_with(&self, has_panel: bool, window: &Window, cx: &App) -> SetWidths {
        let active_view = self
            .active_thread
            .and_then(|thread| self.open_threads.get(&thread))
            .and_then(|open_thread| match &open_thread.view {
                ThreadView::Agent(view) => Some(view.read(cx)),
                ThreadView::Terminal(_) => None,
            });
        let has_sidebar = self.shows_inline_sidebar(window, cx);
        let sidebar = if has_sidebar {
            PanelLayouts::sidebar_width(cx)
        } else {
            px(0.)
        };
        let window_width = window_decorations::content_width(window);
        let agent_room = active_view.and_then(|view| view.panel_room(window, cx));
        let fits_docked =
            fits_docked_panel(window_width, has_sidebar, agent_room.unwrap_or(px(0.)));
        let is_agent_panel_undocked = has_panel && agent_room.is_some() && !fits_docked;
        SetWidths {
            window: window_width,
            sidebar,
            changes: has_panel.then(|| {
                self.dragged_panel_width(cx).unwrap_or_else(|| {
                    let agent_room = agent_room.filter(|_| fits_docked).unwrap_or(px(0.));
                    default_panel_width(window_width - sidebar - agent_room, fits_docked)
                })
            }),
            is_full_screen: false,
            agent_panel: active_view.and_then(|view| view.docked_panel_width(cx)),
            is_agent_panel_undocked,
        }
    }

    /// The 6 px strip over the sidebar's right border: dragging sets its width, a double-click
    /// puts it back.
    pub(super) fn render_sidebar_edge(&self, cx: &mut Context<Self>) -> impl IntoElement {
        render_resize_edge(
            "sidebar-resize-edge",
            true,
            DraggedSidebarEdge,
            cx.listener(|_, _, _, cx| PanelLayouts::set_sidebar_width(None, cx)),
        )
    }

    /// The sidebar beside the content, as wide as `width`.
    pub(super) fn render_inline_sidebar(
        &self,
        width: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_touch = crate::responsive::is_touch_layout(window);
        div()
            .debug_selector(|| "sidebar".into())
            .relative()
            .flex_none()
            .h_full()
            .w(width)
            .child(
                v_flex()
                    .size_full()
                    .child(
                        div()
                            .flex_none()
                            .w_full()
                            .h(TITLE_BAR_HEIGHT)
                            .border_b_1()
                            .border_r_1()
                            .border_color(cx.theme().colors().border)
                            .bg(cx.theme().colors().title_bar_background)
                            .rounded_tl(window_decorations::top_corners(window).0)
                            .child(ViewPart::draw(&self.title_bar, window.is_fullscreen(), cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .child(self.draw_sidebar(cx)),
                    )
                    .child(self.render_sidebar_foot(cx)),
            )
            .when(!is_touch, |sidebar| {
                sidebar.child(self.render_sidebar_edge(cx))
            })
            .into_any_element()
    }

    /// The sidebar, which stays as it was drawn while its list does. It's told what a thread
    /// held from it would do where it is as the window is drawn, which is too late to tell it
    /// that way, so while one is held it's drawn on each frame.
    pub(super) fn draw_sidebar(&self, cx: &App) -> AnyElement {
        if self.sidebar.read(cx).carried_thread(cx).is_some() || cx.has_active_drag() {
            self.sidebar.clone().into_any_element()
        } else {
            still(&self.sidebar)
        }
    }

    /// The sidebar over the content, where the window has no room for it beside.
    pub(super) fn render_sidebar_drawer(&self, cx: &mut Context<Self>) -> AnyElement {
        crate::sidebar_drawer::render_sidebar_drawer(
            "sidebar-drawer",
            TITLE_BAR_HEIGHT,
            v_flex()
                .size_full()
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .child(self.draw_sidebar(cx)),
                )
                .child(self.render_sidebar_foot(cx))
                .into_any_element(),
            cx.listener(|this, _, _, cx| {
                this.tablet_drawer_open = false;
                cx.notify();
            }),
        )
        .into_any_element()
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
