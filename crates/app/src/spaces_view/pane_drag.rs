//! Dragging a pane by its header to another place in its tab: which ninth of the pane under
//! the pointer it's aimed at, the tree that makes once the pointer rests, and the stand-in
//! carried at the pointer.

use std::time::Duration;

use agentz_protocol::layout::{NavDirection, Node, PaneId, TileLayout};
use agentz_protocol::spaces::{Pane, PaneContent, SpaceRequest};
use gpui::{Bounds, BoxShadow, Context, Point, Size, Task, Window};
use ui::prelude::*;

use super::{DROPPED_TIMEOUT, PaneKey, SpacesView, TabKey};
use crate::terminal_entity::{self};

/// A pane being dragged by its header. The view draws it (`PaneDrag`), so nothing is drawn
/// for it at the pointer.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct DraggedPane {
    pub(super) tab: TabKey,
    pub(super) pane: PaneId,
}

impl Render for DraggedPane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// Where a dragged pane goes: beside another pane, on the side of the edge, or in its place
/// (`None`, the middle), which swaps the two.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PaneDrop {
    pub(super) target: PaneId,
    pub(super) edge: Option<NavDirection>,
}

impl PaneDrop {
    fn request(self, pane: PaneId) -> SpaceRequest {
        match self.edge {
            Some(edge) => SpaceRequest::MovePane {
                pane,
                target: self.target,
                edge,
            },
            None => SpaceRequest::SwapPanes(pane, self.target),
        }
    }
}

/// The tree dropping `pane` makes from `root`, as the server makes it; `None` where it is.
pub(super) fn tree_after_drop(root: &Node, pane: PaneId, drop: Option<PaneDrop>) -> Option<Node> {
    let mut layout = TileLayout::from_saved(root.clone(), pane);
    let is_made = match drop {
        None => true,
        Some(PaneDrop {
            target,
            edge: Some(edge),
        }) => layout.move_pane(pane, target, edge),
        Some(PaneDrop { target, edge: None }) => layout.swap_panes(pane, target),
    };
    is_made.then(|| layout.into_root())
}

/// Whether two trees split the same panes the same ways, whatever their ratios.
pub(super) fn same_shape(a: &Node, b: &Node) -> bool {
    match (a, b) {
        (Node::Pane(a), Node::Pane(b)) => a == b,
        (
            Node::Split {
                direction: a_direction,
                first: a_first,
                second: a_second,
                ..
            },
            Node::Split {
                direction: b_direction,
                first: b_first,
                second: b_second,
                ..
            },
        ) => {
            a_direction == b_direction
                && same_shape(a_first, b_first)
                && same_shape(a_second, b_second)
        }
        _ => false,
    }
}

/// Where dropping `pane` at `hovered`, a place in the tree the tab shows, puts it: the drop
/// from `root`, the tab's own tree, that makes what `hovered` would make of `shown`, so the
/// tab always shows one move, which is what letting go sends. `Some(None)` is where it is
/// (as when it swaps back with the pane in its old place); `None` is a tree no one move
/// makes.
pub(super) fn find_pane_drop(
    root: &Node,
    shown: &Node,
    pane: PaneId,
    hovered: PaneDrop,
) -> Option<Option<PaneDrop>> {
    let wanted = tree_after_drop(shown, pane, Some(hovered))?;
    if same_shape(root, &wanted) {
        return Some(None);
    }
    let edges = [
        None,
        Some(NavDirection::Left),
        Some(NavDirection::Right),
        Some(NavDirection::Up),
        Some(NavDirection::Down),
    ];
    let others = TileLayout::from_saved(root.clone(), pane)
        .pane_ids()
        .into_iter()
        .filter(|target| *target != pane)
        .flat_map(|target| edges.map(|edge| PaneDrop { target, edge }));
    std::iter::once(hovered)
        .chain(others)
        .find(|drop| {
            tree_after_drop(root, pane, Some(*drop)).is_some_and(|tree| same_shape(&tree, &wanted))
        })
        .map(Some)
}

/// A pane dragged around its tab. Once the pointer rests on a place, the tab shows the tree
/// dropping it there would make, with the pane dimmed in its place there.
pub(super) struct PaneDrag {
    pub(super) tab: TabKey,
    pub(super) pane: PaneId,
    /// Where letting go puts the pane: the place it's aimed at in the tree the tab shows.
    drop: Option<PaneDrop>,
    /// The drop the tab shows, which catches up with `drop` when the pointer rests.
    pub(super) shown: Option<PaneDrop>,
    _show: Option<Task<()>>,
    /// Where the pointer last moved to, which the wait to show the drop starts from.
    resting_at: Option<Point<Pixels>>,
    /// The tab shows the drop the pointer rested on, and the pointer hasn't moved since: the
    /// places under it moved instead, so letting go keeps what the tab shows.
    is_shown_at_rest: bool,
    /// The tree changed and isn't drawn yet, so the panes' bounds are the old tree's.
    pub(super) is_settling: bool,
}

/// The tree a dropped pane made, shown until the server has it.
pub(super) struct DroppedPaneTree {
    pub(super) tab: TabKey,
    pub(super) root: Node,
    _expire: Task<()>,
}

/// How strongly a dragged pane shows in the place it would go.
pub(super) const DRAGGED_PANE_OPACITY: f32 = 0.45;
/// The stand-in for a dragged pane at the pointer.
pub(super) const CARRIED_PANE_SIZE: Size<Pixels> = Size {
    width: px(192.),
    height: px(128.),
};
/// How long the pointer rests on a place before the tab shows the pane there. Until then
/// nothing moves, so the place it's over stays put.
pub(super) const PANE_DROP_PREVIEW_DELAY: Duration = Duration::from_millis(250);
/// How far the pointer can stray and still be resting.
const PANE_DRAG_REST_SLOP: Pixels = px(3.);

/// Which of the pane's ninths `position` is in, as a 3×3 grid: the top row puts the dragged
/// pane above it, the bottom row below, the middle row's sides beside it, and the middle swaps
/// the two.
pub(super) fn pane_drop_edge(
    bounds: Bounds<Pixels>,
    position: Point<Pixels>,
) -> Option<NavDirection> {
    let x = (position.x - bounds.left()) / bounds.size.width;
    let y = (position.y - bounds.top()) / bounds.size.height;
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

impl SpacesView {
    pub(super) fn start_pane_drag(&mut self, dragged: DraggedPane, cx: &mut Context<Self>) {
        self.dropped_pane_tree = None;
        self.pane_drag = Some(PaneDrag {
            tab: dragged.tab,
            pane: dragged.pane,
            drop: None,
            shown: None,
            _show: None,
            resting_at: None,
            is_shown_at_rest: false,
            is_settling: false,
        });
        terminal_entity::hold_sizes(true, cx);
        cx.notify();
    }

    /// The pointer moved over the dragged pane, as the tab shows it: there, it would stay
    /// where it's shown.
    pub(super) fn move_over_dragged_pane(&mut self) {
        let Some(drag) = self.pane_drag.as_mut() else {
            return;
        };
        if !drag.is_settling && !drag.is_shown_at_rest {
            drag.drop = drag.shown;
        }
    }

    /// The dragged pane is aimed at `hovered`, a place beside or instead of another pane as
    /// the tab shows them.
    pub(super) fn hover_pane_drop(&mut self, hovered: PaneDrop) {
        let Some(drag) = self.pane_drag.as_mut() else {
            return;
        };
        if drag.is_settling || drag.is_shown_at_rest {
            return;
        }
        let Some(root) = self.layouts.get(&drag.tab).map(TileLayout::root) else {
            return;
        };
        if let Some(drop) = tree_after_drop(root, drag.pane, drag.shown)
            .and_then(|shown| find_pane_drop(root, &shown, drag.pane, hovered))
        {
            drag.drop = drop;
        }
    }

    /// The pointer is at `position` over the tab: once it rests, the tab shows the pane where
    /// it's aimed.
    pub(super) fn wait_for_pane_drag_to_rest(
        &mut self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.pane_drag.as_mut() else {
            return;
        };
        // While the button is held, the platform repeats the last move, so only a move away
        // starts the wait over.
        if let Some(at) = drag.resting_at
            && (position.x - at.x).abs() <= PANE_DRAG_REST_SLOP
            && (position.y - at.y).abs() <= PANE_DRAG_REST_SLOP
        {
            return;
        }
        drag.resting_at = Some(position);
        drag.is_shown_at_rest = false;
        drag._show = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(PANE_DROP_PREVIEW_DELAY)
                .await;
            this.update(cx, |this, cx| {
                let Some(drag) = this.pane_drag.as_mut() else {
                    return;
                };
                drag.is_shown_at_rest = true;
                if drag.shown != drag.drop {
                    drag.shown = drag.drop;
                    drag.is_settling = true;
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// Out of its tab, the pane goes back where it was, and letting go leaves it there.
    pub(super) fn leave_pane_drop(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.pane_drag.as_mut() else {
            return;
        };
        drag.drop = None;
        drag._show = None;
        drag.resting_at = None;
        drag.is_shown_at_rest = false;
        if drag.shown.take().is_some() {
            drag.is_settling = true;
            cx.notify();
        }
    }

    /// Letting go puts the pane in the place under the pointer, shown yet or not.
    pub(super) fn drop_pane(&mut self, dragged: DraggedPane, cx: &mut Context<Self>) {
        let Some(drag) = self
            .pane_drag
            .take()
            .filter(|drag| drag.tab == dragged.tab && drag.pane == dragged.pane)
        else {
            return;
        };
        cx.notify();
        let Some(drop) = drag.drop else {
            return;
        };
        let Some(root) = self
            .layouts
            .get(&drag.tab)
            .and_then(|layout| tree_after_drop(layout.root(), drag.pane, Some(drop)))
        else {
            return;
        };
        self.send(drag.tab.machine, drop.request(drag.pane), cx);
        let expire = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DROPPED_TIMEOUT).await;
            this.update(cx, |this, cx| {
                this.dropped_pane_tree = None;
                cx.notify();
            })
            .ok();
        });
        self.dropped_pane_tree = Some(DroppedPaneTree {
            tab: drag.tab,
            root,
            _expire: expire,
        });
    }

    /// The stand-in for a dragged pane at the pointer: its icon and title over an empty body.
    pub(super) fn render_carried_pane(
        &self,
        key: PaneKey,
        pane: &Pane,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        let (icon, title, _) = self.pane_title(key, pane, Color::Default, cx);
        let body = match pane.content {
            PaneContent::Terminal(_) => colors.terminal_background,
            PaneContent::Thread(_) | PaneContent::Unknown(_) => colors.editor_background,
        };
        v_flex()
            .debug_selector(|| "carried-pane".into())
            .w(CARRIED_PANE_SIZE.width)
            .h(CARRIED_PANE_SIZE.height)
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .overflow_hidden()
            .bg(body)
            .shadow(vec![
                BoxShadow::new(px(0.), px(8.), gpui::black().opacity(0.5)).blur_radius(px(20.)),
            ])
            .child(
                h_flex()
                    .flex_none()
                    .px_1p5()
                    .py_0p5()
                    .gap_1()
                    .bg(colors.editor_background)
                    .border_b_1()
                    .border_color(colors.border)
                    .child(icon.size(IconSize::XSmall))
                    .child(
                        div()
                            .min_w_0()
                            .child(Label::new(title).size(LabelSize::XSmall).truncate()),
                    ),
            )
    }
}
