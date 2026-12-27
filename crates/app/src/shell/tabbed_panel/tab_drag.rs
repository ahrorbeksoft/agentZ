//! Dragging a tab of the side panel (`design/panels`, topics 8 A and 11 A;
//! `design/december-26`, topic 17), the thread's own too while that's one: over its own bar it
//! slides among the others; over another group's bar it goes in among its tabs, and over a
//! group's area to the edge it's nearest, as a new group there, or into its bar in the middle.

use gpui::{Bounds, Context, DragMoveEvent, Point, Window};
use ui::prelude::*;

use super::super::Shell;
use crate::machines::ThreadKey;
use crate::slide_drag::SlideDrag;
use crate::tab_line::TAB_LINE_HEIGHT;
use crate::tabbed_panel::layout::NavDirection;
use crate::tabbed_panel::{PanelTab, PanelTabs, TabDrop};

/// A tab being dragged. The shell draws it (`PanelTabDrag`), so nothing is drawn at the
/// pointer.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct DraggedPanelTab {
    pub(super) group: u64,
    pub(super) index: usize,
}

impl Render for DraggedPanelTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// The tab being dragged, and where letting go puts it.
pub(crate) struct PanelTabDrag {
    /// Whose panel it's in, and its group's tabs, by whose places it and the others are known.
    thread: ThreadKey,
    tabs: Vec<PanelTab>,
    pub(super) group: u64,
    pub(super) index: usize,
    /// Its bar's tabs by their index, sliding while it's held over its bar.
    pub(super) slide: SlideDrag<usize>,
    pub(super) pointer: Point<Pixels>,
    /// Where in the tab it's held.
    pub(super) grab: Point<Pixels>,
    /// Over its own bar, where it slides.
    pub(super) in_bar: bool,
    /// Another group's bar or a group's edge, where it would go.
    pub(super) target: Option<(u64, TabDrop)>,
}

impl PanelTabDrag {
    /// The raised tab's top-left: along its bar while over it, or else under the pointer.
    pub(super) fn origin(&self, bar: Bounds<Pixels>) -> Point<Pixels> {
        if self.in_bar {
            gpui::point(self.slide.start(bar.left(), bar.right()), bar.top())
        } else {
            self.pointer - self.grab
        }
    }
}

/// The side of a group's area `position` is nearest, or none in its middle: herdr's thirds.
fn drop_edge(area: Bounds<Pixels>, position: Point<Pixels>) -> Option<NavDirection> {
    let x = (position.x - area.left()) / area.size.width;
    let y = (position.y - area.top()) / area.size.height;
    if y < 1. / 3. {
        Some(NavDirection::Up)
    } else if y >= 2. / 3. {
        Some(NavDirection::Down)
    } else if x < 1. / 3. {
        Some(NavDirection::Left)
    } else if x >= 2. / 3. {
        Some(NavDirection::Right)
    } else {
        None
    }
}

impl Shell {
    pub(super) fn start_panel_tab_drag(
        &mut self,
        dragged: DraggedPanelTab,
        grab: Point<Pixels>,
        pointer: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(scroll) = self.panel_bars.get(&dragged.group).map(|bar| &bar.scroll) else {
            return;
        };
        let Some((thread, panel)) = self.panel_tabs(cx) else {
            return;
        };
        let Some(group) = panel.group(dragged.group) else {
            return;
        };
        let order = panel.drawn_tabs(dragged.group);
        // The bar last drew the tabs in this order.
        let widths = order
            .iter()
            .enumerate()
            .filter_map(|(place, index)| Some((*index, scroll.bounds_for_item(place)?.size.width)))
            .collect();
        self.panel_tab_drag = Some(PanelTabDrag {
            thread,
            tabs: group.tabs.clone(),
            group: dragged.group,
            index: dragged.index,
            slide: SlideDrag::new(dragged.index, order, widths, grab.x, pointer.x),
            pointer,
            grab,
            in_bar: true,
            target: None,
        });
        cx.notify();
    }

    /// The panel shows `shown` now: with a tab of the dragged one's group come or gone, as by a
    /// key or a terminal's end, or another thread's panel, its place is another tab's.
    pub(super) fn end_lost_tab_drag(&mut self, shown: Option<&(ThreadKey, PanelTabs)>) {
        let is_lost = self.panel_tab_drag.as_ref().is_some_and(|drag| {
            shown
                .filter(|(thread, _)| *thread == drag.thread)
                .and_then(|(_, tabs)| tabs.group(drag.group))
                .is_none_or(|group| group.tabs != drag.tabs)
        });
        if is_lost {
            self.panel_tab_drag = None;
        }
    }

    /// A group hears every move of a dragged tab, and answers only while it's over it: its
    /// bar, or its area's edges and middle.
    pub(super) fn drag_panel_tab_over_group(
        &mut self,
        group: u64,
        event: &DragMoveEvent<DraggedPanelTab>,
        cx: &mut Context<Self>,
    ) {
        let position = event.event.position;
        let drawn = self
            .panel_tabs(cx)
            .map(|(_, tabs)| tabs.drawn_tabs(group))
            .unwrap_or_default();
        // Past the last one drawn: with the thread's own tab after it, that one stays there.
        let end = drawn.last().map_or(0, |last| last + 1);
        let bar = self.panel_bars.get(&group).map(|bar| bar.scroll.clone());
        let Some(drag) = self.panel_tab_drag.as_mut() else {
            return;
        };
        drag.pointer = position;
        if !event.bounds.contains(&position) {
            if drag.target.is_some_and(|(target, _)| target == group) {
                drag.target = None;
            }
            if drag.group == group {
                drag.in_bar = false;
            }
            cx.notify();
            return;
        }
        let bar_bottom = event.bounds.top() + TAB_LINE_HEIGHT;
        if position.y < bar_bottom {
            if drag.group == group {
                drag.in_bar = true;
                drag.target = None;
                if let Some(bar) = bar {
                    let bounds = bar.bounds();
                    let first_tab = bounds.left() + bar.offset().x;
                    drag.slide.pointer = position.x;
                    let left = drag.slide.start(bounds.left(), bounds.right());
                    drag.slide.reorder(left - first_tab);
                }
            } else {
                // Before the first tab whose middle is past the pointer.
                let next = bar.and_then(|bar| {
                    (0..drawn.len()).find(|place| {
                        bar.bounds_for_item(*place)
                            .is_some_and(|tab| tab.center().x + bar.offset().x >= position.x)
                    })
                });
                let index = next.map_or(end, |place| drawn[place]);
                drag.in_bar = false;
                drag.target = Some((group, TabDrop::Bar(index)));
            }
        } else {
            drag.in_bar = false;
            let area = Bounds::from_corners(
                gpui::point(event.bounds.left(), bar_bottom),
                event.bounds.bottom_right(),
            );
            let alone = drag.group == group && drawn.len() < 2;
            drag.target = match drop_edge(area, position) {
                Some(edge) if !alone => Some((group, TabDrop::Edge(edge))),
                // Its middle takes it into the group's bar.
                None if drag.group != group => Some((group, TabDrop::Bar(end))),
                _ => None,
            };
        }
        cx.notify();
    }

    /// Letting go: it stays where it slid to along its bar, or goes where it was aimed.
    pub(in crate::shell) fn drop_panel_tab(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.panel_tab_drag.take() else {
            return;
        };
        cx.notify();
        let (to, drop) = if drag.in_bar {
            let Some(place) = drag
                .slide
                .order
                .iter()
                .position(|index| *index == drag.index)
            else {
                return;
            };
            // Dropped where it was, it isn't moved.
            if drag.slide.order.is_sorted() {
                return;
            }
            // Before the tab it's now in front of, or after the last one.
            let at = match drag.slide.order.get(place + 1) {
                Some(next) => *next,
                None => drag.slide.order.iter().max().map_or(0, |last| last + 1),
            };
            (drag.group, TabDrop::Bar(at))
        } else {
            match drag.target {
                Some(target) => target,
                None => return,
            }
        };
        self.move_panel_tab(
            drag.group,
            drag.index,
            |tabs| tabs.move_tab(drag.group, drag.index, to, drop),
            cx,
        );
    }
}
