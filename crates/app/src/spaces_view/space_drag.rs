//! Dragging a workspace's row up and down the sidebar: the row slides among its machine's
//! rows, a group's parent takes its worktrees along, and the order it's dropped in shows until
//! the server has moved the workspaces.

use agentz_protocol::spaces::{Space, SpaceId, SpaceRequest};
use collections::HashMap;
use gpui::{Bounds, Context, Task, Window};
use ui::prelude::*;

use super::{DROPPED_TIMEOUT, SpaceKey, SpacesView};
use crate::machines::MachineId;
use crate::slide_drag::{DRAG_SCROLL_STEP, SlideDrag, drag_scroll_direction, scroll_while_held};

/// A workspace row being dragged. The view draws it raised (`SpaceDrag`), so nothing is drawn
/// for it at the pointer.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct DraggedSpace(pub(super) SpaceKey);

impl Render for DraggedSpace {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// A workspace row sliding up and down its machine's rows while dragged. A group's parent
/// takes its worktrees along, and they don't drag themselves (herdr's).
pub(super) struct SpaceDrag {
    pub(super) machine: MachineId,
    /// The machine's workspaces in the order the list showed them when the drag started.
    spaces: Vec<SpaceId>,
    /// The rows that move together, by the workspace leading them: a row, or a group's, with
    /// every workspace in it, folded or not, in `spaces`' order.
    pub(super) blocks: HashMap<SpaceId, Vec<SpaceId>>,
    /// Where the dragged rows' place was in `slide.order` when the drag started.
    start: usize,
    /// The top of the machine's first row in the list, scrolled to its top.
    top: Pixels,
    pub(super) left: Pixels,
    pub(super) width: Pixels,
    pub(super) slide: SlideDrag<SpaceId>,
}

impl SpaceDrag {
    fn block(&self) -> &[SpaceId] {
        self.blocks
            .get(&self.slide.item)
            .map_or(&[], |block| block.as_slice())
    }

    /// The first workspace of the rows after the dragged ones, which the dragged ones go
    /// before; none when they're last.
    fn before(&self) -> Option<SpaceId> {
        let index = self
            .slide
            .order
            .iter()
            .position(|lead| *lead == self.slide.item)?;
        let next = self.slide.order.get(index + 1)?;
        self.blocks.get(next)?.first().copied()
    }

    /// The machine's workspaces in the order the list shows them.
    pub(super) fn shown(&self) -> Vec<SpaceId> {
        let mut spaces = self.spaces.clone();
        move_block(&mut spaces, self.block(), self.before());
        spaces
    }

    /// The dragged rows' top: held where they were grabbed, among the machine's rows and in
    /// the list as it's scrolled.
    pub(super) fn held_top(&self, list: Bounds<Pixels>, offset: Pixels) -> Pixels {
        let first = self.top + offset;
        let length = self
            .slide
            .order
            .iter()
            .fold(px(0.), |length, lead| length + self.slide.length(*lead));
        self.slide
            .start(list.top().max(first), list.bottom().min(first + length))
    }
}

/// Moves `block`'s workspaces, in their order, to just before `before` (after the others
/// without it), as the server does with each move this returns.
pub(super) fn move_block(
    spaces: &mut Vec<SpaceId>,
    block: &[SpaceId],
    before: Option<SpaceId>,
) -> Vec<SpaceRequest> {
    let mut moves = Vec::new();
    for space in block {
        let Some(from) = spaces.iter().position(|id| id == space) else {
            continue;
        };
        spaces.remove(from);
        let index = before
            .and_then(|before| spaces.iter().position(|id| *id == before))
            .unwrap_or(spaces.len());
        spaces.insert(index, *space);
        if index != from {
            moves.push(SpaceRequest::MoveSpace {
                space: *space,
                index,
            });
        }
    }
    moves
}

/// The order a dropped row left its machine's workspaces in, shown until the server moves
/// them.
pub(super) struct DroppedSpaceOrder {
    pub(super) machine: MachineId,
    pub(super) spaces: Vec<SpaceId>,
    _expire: Task<()>,
}

impl SpacesView {
    /// Picks up the workspace's row, with its group's when it leads one, as the list last
    /// drew them.
    pub(super) fn start_space_drag(
        &mut self,
        space: SpaceKey,
        pointer: Pixels,
        cx: &mut Context<Self>,
    ) {
        let machine = space.machine;
        let entries = self.sidebar_entries(cx);
        let shown: Vec<Space> = self
            .shown_spaces(cx)
            .into_iter()
            .filter(|(candidate, _)| *candidate == machine)
            .map(|(_, space)| space)
            .collect();
        let spaces: Vec<SpaceId> = shown.iter().map(|space| space.id).collect();
        // The rows that move together: each with the rows under it, and a group's parents.
        let mut order = Vec::new();
        let mut blocks: HashMap<SpaceId, Vec<SpaceId>> = HashMap::default();
        let mut rows: Vec<(SpaceId, usize, usize)> = Vec::new();
        let mut group = None;
        for (index, entry) in entries.iter().enumerate() {
            if entry.machine != machine {
                continue;
            }
            let joins = entry.child.is_some() || (entry.group.is_some() && entry.group == group);
            if joins && let Some(last) = rows.last_mut() {
                last.2 = index;
                continue;
            }
            group = entry.group.clone();
            let block = match &entry.group {
                Some((_, main)) => shown
                    .iter()
                    .filter(|space| {
                        self.group_membership(machine, space, cx)
                            .is_some_and(|(candidate, _)| candidate == *main)
                    })
                    .map(|space| space.id)
                    .collect(),
                None => vec![entry.space.id],
            };
            order.push(entry.space.id);
            blocks.insert(entry.space.id, block);
            rows.push((entry.space.id, index, index));
        }
        let Some(start) = rows.iter().position(|(_, first, last)| {
            entries[*first..=*last]
                .iter()
                .any(|entry| entry.space.id == space.space)
        }) else {
            return;
        };
        let bounds = |index: usize| self.sidebar_scroll.bounds_for_item(index);
        let gap = match (bounds(0), bounds(1)) {
            (Some(first), Some(second)) => second.top() - first.bottom(),
            _ => px(0.),
        };
        let mut lengths = HashMap::default();
        for (lead, first, last) in &rows {
            let (Some(top), Some(bottom)) = (bounds(*first), bounds(*last)) else {
                return;
            };
            let end = bounds(last + 1).map_or(bottom.bottom() + gap, |next| next.top());
            lengths.insert(*lead, end - top.top());
        }
        let (Some(first), Some(dragged)) = (bounds(rows[0].1), bounds(rows[start].1)) else {
            return;
        };
        let offset = self.sidebar_scroll.offset().y;
        let grab = pointer - (dragged.top() + offset);
        self.dropped_space_order = None;
        self.hide_details(cx);
        self.space_drag = Some(SpaceDrag {
            machine,
            spaces,
            blocks,
            start,
            top: first.top(),
            left: first.left(),
            width: first.size.width,
            slide: SlideDrag::new(rows[start].0, order, lengths, grab, pointer),
        });
        cx.notify();
    }

    /// The dragged rows follow the pointer up and down the list, and the others make room
    /// for them.
    pub(super) fn drag_space(&mut self, pointer: Pixels, cx: &mut Context<Self>) {
        let list = self.sidebar_scroll.bounds();
        let offset = self.sidebar_scroll.offset().y;
        let Some(drag) = self.space_drag.as_mut() else {
            return;
        };
        drag.slide.pointer = pointer;
        let top = drag.held_top(list, offset);
        drag.slide.reorder(top - (drag.top + offset));
        if !drag.slide.is_scrolling && self.space_scroll_direction().is_some() {
            let task = scroll_while_held(Self::scroll_spaces_step, cx);
            if let Some(drag) = self.space_drag.as_mut() {
                drag.slide.is_scrolling = true;
                drag.slide._scroll = task;
            }
        }
        cx.notify();
    }

    fn space_scroll_direction(&self) -> Option<f32> {
        let drag = self.space_drag.as_ref()?;
        let list = self.sidebar_scroll.bounds();
        let top = drag.slide.held_start();
        drag_scroll_direction(
            (top, top + drag.slide.length(drag.slide.item)),
            (list.top(), list.bottom()),
            self.sidebar_scroll.offset().y,
            self.sidebar_scroll.max_offset().y,
        )
    }

    fn scroll_spaces_step(&mut self, cx: &mut Context<Self>) -> bool {
        let direction = self.space_scroll_direction();
        let Some(drag) = self.space_drag.as_mut() else {
            return false;
        };
        let Some(direction) = direction else {
            drag.slide.is_scrolling = false;
            return false;
        };
        let pointer = drag.slide.pointer;
        let offset = self.sidebar_scroll.offset();
        let max = self.sidebar_scroll.max_offset().y;
        self.sidebar_scroll.set_offset(gpui::point(
            offset.x,
            (offset.y + DRAG_SCROLL_STEP * direction).clamp(-max, px(0.)),
        ));
        // The rows pass under the held ones.
        self.drag_space(pointer, cx);
        true
    }

    /// Letting go leaves the rows where they are.
    pub(super) fn drop_space(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.space_drag.take() else {
            return;
        };
        cx.notify();
        if drag.slide.order.get(drag.start) == Some(&drag.slide.item) {
            return;
        }
        let mut spaces = drag.spaces.clone();
        for request in move_block(&mut spaces, drag.block(), drag.before()) {
            self.send(drag.machine, request, cx);
        }
        let expire = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DROPPED_TIMEOUT).await;
            this.update(cx, |this, cx| {
                this.dropped_space_order = None;
                cx.notify();
            })
            .ok();
        });
        self.dropped_space_order = Some(DroppedSpaceOrder {
            machine: drag.machine,
            spaces,
            _expire: expire,
        });
    }
}
