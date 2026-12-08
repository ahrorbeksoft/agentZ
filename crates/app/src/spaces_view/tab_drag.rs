//! Dragging a tab along its bar: the tab slides among the others, the bar scrolls while it's
//! held at an end, and the order it's dropped in shows until the server has moved it.

use agentz_protocol::spaces::{Space, SpaceRequest, Tab, TabId};
use gpui::{Bounds, Context, Task, Window};
use ui::prelude::*;

use super::{DROPPED_TIMEOUT, SpaceKey, SpacesView};
use crate::slide_drag::{DRAG_SCROLL_STEP, SlideDrag, drag_scroll_direction, scroll_while_held};

/// A tab being dragged along its bar. The view draws it (`TabDrag`), so nothing is drawn for it
/// at the pointer.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct DraggedTab {
    pub(super) space: SpaceKey,
    pub(super) tab: TabId,
}

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// A tab sliding along its bar while dragged.
pub(super) struct TabDrag {
    pub(super) space: SpaceKey,
    pub(super) slide: SlideDrag<TabId>,
}

impl TabDrag {
    /// The dragged tab's left edge: held where it was grabbed, within the bar.
    pub(super) fn left(&self, bar: Bounds<Pixels>) -> Pixels {
        self.slide.start(bar.left(), bar.right())
    }
}

/// The order a dropped tab left the bar in, shown until the server moves the tab.
pub(super) struct DroppedTabOrder {
    pub(super) space: SpaceKey,
    pub(super) order: Vec<TabId>,
    _expire: Task<()>,
}

impl SpacesView {
    /// The tabs in the order the bar shows them: while one is dragged, or after it's dropped
    /// until the server has moved it, in that order.
    pub(super) fn shown_tabs<'a>(&self, space_key: SpaceKey, space: &'a Space) -> Vec<&'a Tab> {
        let order = match (&self.tab_drag, &self.dropped_tab_order) {
            (Some(drag), _) if drag.space == space_key => &drag.slide.order,
            (_, Some(dropped)) if dropped.space == space_key => &dropped.order,
            _ => return space.tabs.iter().collect(),
        };
        let mut tabs: Vec<&Tab> = order
            .iter()
            .filter_map(|id| space.tabs.iter().find(|tab| tab.id == *id))
            .collect();
        tabs.extend(space.tabs.iter().filter(|tab| !order.contains(&tab.id)));
        tabs
    }

    pub(super) fn start_tab_drag(
        &mut self,
        dragged: DraggedTab,
        grab: Pixels,
        pointer: Pixels,
        cx: &mut Context<Self>,
    ) {
        let Some(space) = self.space(dragged.space, cx) else {
            return;
        };
        let order: Vec<TabId> = self
            .shown_tabs(dragged.space, &space)
            .iter()
            .map(|tab| tab.id)
            .collect();
        // The bar last drew the tabs in this order.
        let widths = order
            .iter()
            .enumerate()
            .filter_map(|(index, tab)| {
                Some((*tab, self.tab_scroll.bounds_for_item(index)?.size.width))
            })
            .collect();
        self.dropped_tab_order = None;
        self.tab_drag = Some(TabDrag {
            space: dragged.space,
            slide: SlideDrag::new(dragged.tab, order, widths, grab, pointer),
        });
        cx.notify();
    }

    /// The dragged tab follows the pointer along the bar, and the others make room for it.
    pub(super) fn drag_tab(&mut self, pointer: Pixels, cx: &mut Context<Self>) {
        let bar = self.tab_scroll.bounds();
        let first_tab = bar.left() + self.tab_scroll.offset().x;
        let Some(drag) = self.tab_drag.as_mut() else {
            return;
        };
        drag.slide.pointer = pointer;
        let left = drag.left(bar);
        drag.slide.reorder(left - first_tab);
        if !drag.slide.is_scrolling && self.tab_scroll_direction().is_some() {
            let task = scroll_while_held(Self::scroll_tabs_step, cx);
            if let Some(drag) = self.tab_drag.as_mut() {
                drag.slide.is_scrolling = true;
                drag.slide._scroll = task;
            }
        }
        cx.notify();
    }

    fn tab_scroll_direction(&self) -> Option<f32> {
        let drag = self.tab_drag.as_ref()?;
        let bar = self.tab_scroll.bounds();
        let left = drag.slide.held_start();
        drag_scroll_direction(
            (left, left + drag.slide.length(drag.slide.item)),
            (bar.left(), bar.right()),
            self.tab_scroll.offset().x,
            self.tab_scroll.max_offset().x,
        )
    }

    fn scroll_tabs_step(&mut self, cx: &mut Context<Self>) -> bool {
        let direction = self.tab_scroll_direction();
        let Some(drag) = self.tab_drag.as_mut() else {
            return false;
        };
        let Some(direction) = direction else {
            drag.slide.is_scrolling = false;
            return false;
        };
        let pointer = drag.slide.pointer;
        let offset = self.tab_scroll.offset();
        let max = self.tab_scroll.max_offset().x;
        self.tab_scroll.set_offset(gpui::point(
            (offset.x + DRAG_SCROLL_STEP * direction).clamp(-max, px(0.)),
            offset.y,
        ));
        // The tabs pass under the held one.
        self.drag_tab(pointer, cx);
        true
    }

    /// Letting go leaves the tab where it is.
    pub(super) fn drop_tab(&mut self, dragged: DraggedTab, cx: &mut Context<Self>) {
        let Some(drag) = self
            .tab_drag
            .take()
            .filter(|drag| drag.space == dragged.space && drag.slide.item == dragged.tab)
        else {
            return;
        };
        cx.notify();
        let tab = drag.slide.item;
        let Some(index) = drag.slide.order.iter().position(|id| *id == tab) else {
            return;
        };
        let Some(space) = self.space(drag.space, cx) else {
            return;
        };
        if space.tabs.get(index).map(|tab| tab.id) == Some(tab) {
            return;
        }
        self.send(drag.space.machine, SpaceRequest::MoveTab { tab, index }, cx);
        let expire = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DROPPED_TIMEOUT).await;
            this.update(cx, |this, cx| {
                this.dropped_tab_order = None;
                cx.notify();
            })
            .ok();
        });
        self.dropped_tab_order = Some(DroppedTabOrder {
            space: drag.space,
            order: drag.slide.order,
            _expire: expire,
        });
    }
}
