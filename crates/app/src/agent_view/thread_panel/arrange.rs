//! The panel's blocks laid out, as t3code's `ThreadDetailsBlocks.tsx`, in their three parts
//! (`design/thread-panel-3`): Top, then Lineage and Chats taking the room left, then Bottom
//! pinned to the foot, each in the saved order; neighbors of one group in one section, a
//! faint line between sections. Each block has a grip in its section's left gutter on hover
//! that drags it to another place, into the part of the block it's dropped on (an accent line
//! marks where it lands), as does the icon its first row leads with. A right-click, or with
//! every block hidden the panel's only row, opens the menu that arranges them (`menu`).

mod menu;

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Context, DismissEvent, DragMoveEvent, Entity, Focusable as _,
    MouseDownEvent, Pixels, Point, Render, Subscription, Window, anchored, canvas, deferred, point,
    px,
};
use ui::{ScrollAxes, prelude::*, utils::has_touch_sizes};

use super::blocks::{self, BlockGroup, BlockInputs, PANEL_BLOCKS, PanelBlock, Part, Place};
use crate::agent_view::{AgentView, with_scrollbar};
use crate::app_settings::AppSettingsStore;
use crate::thread_inspector::rows;
use menu::BlocksMenu;
pub(crate) use menu::MENU_KEY_CONTEXT;

/// A section's left gutter, where its blocks' grips sit clear of their rows (t3code's
/// sections' `px-2`, with its grip's `w-2.5`, which our 12 px grip needs whole).
const GUTTER: Pixels = px(10.);
/// The width of a block's first row's icon, with the row's padding before it and half a gap
/// after: what drags the block from there.
const ICON_HANDLE_WIDTH: Pixels = px(31.);
/// The meters' rows, where a grip centers on a meter's first.
const METER_ROW_HEIGHT: Rems = rems(1.75);
/// Between the menu and the panel's left edge, beside which it opens.
const MENU_GAP: Pixels = px(4.);
/// What the blocks that take the room left keep of it in a docked panel: a heading and two rows.
const MIN_FILLS_HEIGHT: Pixels = px(96.);

/// The panel's drag in progress and its menu, kept by the thread's view.
#[derive(Default)]
pub(crate) struct PanelBlocksState {
    /// The block being dragged, and where it would land.
    drop: Option<PanelDrop>,
    /// The menu that arranges the blocks, where it opened and the corner it opened by.
    menu: Option<(
        Entity<BlocksMenu>,
        Point<Pixels>,
        gpui::Anchor,
        Subscription,
    )>,
    /// The panel's bounds as last drawn, so the menu opens beside it rather than over it.
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

#[cfg(test)]
impl PanelBlocksState {
    pub(crate) fn is_menu_open(&self) -> bool {
        self.menu.is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PanelDrop {
    dragged: &'static str,
    /// The block it's over and where beside it it would land; nothing while it's over a block
    /// it can't go beside.
    over: Option<(&'static str, Place)>,
}

/// What a block's grip drags.
#[derive(Clone)]
pub(crate) struct DraggedBlock {
    id: &'static str,
    label: &'static str,
}

/// The block under the pointer while it's dragged: its grip and its name on a raised row, as
/// t3code's `DragOverlay`.
struct DraggedBlockView {
    label: &'static str,
}

impl Render for DraggedBlockView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        rows::row_frame("dragged-panel-block")
            .border_1()
            .border_color(rows::hairline(cx))
            .bg(colors.elevated_surface_background)
            .shadow_md()
            .child(
                Icon::new(IconName::GripVertical)
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            )
            .child(rows::row_label(self.label, cx))
    }
}

/// The panel's blocks, drawn: those above, those at its foot, and whether any takes the room
/// left.
pub(in crate::agent_view) struct ArrangedBlocks {
    pub body: Vec<AnyElement>,
    pub foot: Vec<AnyElement>,
    pub fills: bool,
}

impl AgentView {
    /// Draws the blocks the user shows, in their parts and order.
    pub(in crate::agent_view) fn arrange_panel_blocks(
        &self,
        inputs: &BlockInputs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ArrangedBlocks {
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        let order = blocks::resolve_order(&settings.thread_panel_order);
        let choices = settings.thread_panel_items.clone();
        let parts = settings.thread_panel_parts.clone();
        let (mut top, mut fills, mut bottom) = (Vec::new(), Vec::new(), Vec::new());
        for block in order.iter().copied() {
            if !blocks::is_shown(block, &choices) {
                continue;
            }
            let Some(content) = (block.render)(self, inputs, window, cx) else {
                continue;
            };
            let framed = (block, self.render_block_frame(block, content, cx));
            match blocks::part_of(block, &parts) {
                Part::Top => top.push(framed),
                Part::Fills => fills.push(framed.1),
                Part::Bottom => bottom.push(framed),
            }
        }
        if top.is_empty() && fills.is_empty() && bottom.is_empty() {
            return ArrangedBlocks {
                body: vec![self.render_choose_what_to_show(cx)],
                foot: Vec::new(),
                fills: false,
            };
        }
        let hairline = rows::hairline(cx);
        let mut body: Vec<AnyElement> = group_sections(top)
            .into_iter()
            .enumerate()
            .map(|(index, blocks)| section(blocks, index > 0, hairline).into_any_element())
            .collect();
        let has_fills = !fills.is_empty();
        if has_fills {
            let has_line = !body.is_empty();
            let sections = fills
                .into_iter()
                .enumerate()
                .map(|(index, block)| section(vec![block], index > 0, hairline));
            body.push(
                with_scrollbar(
                    v_flex()
                        .id("thread-panel-lineage")
                        .debug_selector(|| "thread-panel-lineage".into())
                        .flex_auto()
                        .min_h_0()
                        .overflow_y_scroll()
                        .children(sections),
                    // As its content high while it fits; floating, the card's height is its
                    // content's, so a basis of nothing would leave none.
                    v_flex()
                        .flex_auto()
                        // Without room for the blocks above, it scrolls along with them.
                        .min_h(if inputs.is_docked {
                            MIN_FILLS_HEIGHT
                        } else {
                            px(0.)
                        })
                        .when(has_line, |this| this.border_t_1().border_color(hairline)),
                    format!("thread-panel-lineage-{}", self.thread_id.0),
                    ScrollAxes::Vertical,
                    window,
                    cx,
                )
                .into_any_element(),
            );
        }
        // Bottom's blocks part by group too: the account's usage, then the machine's load, a
        // line between them (t3code's ungrouped blocks are a section each).
        let foot = group_sections(bottom)
            .into_iter()
            .enumerate()
            .map(|(index, blocks)| section(blocks, index > 0, hairline).into_any_element())
            .collect();
        ArrangedBlocks {
            body,
            foot,
            fills: has_fills,
        }
    }

    /// Keeps the panel's bounds as it's drawn, for the menu to open beside it.
    pub(super) fn measure_panel(&self) -> impl IntoElement {
        let bounds = self.panel_blocks.bounds.clone();
        canvas(move |frame, _, _| bounds.set(Some(frame)), |_, _, _, _| {})
            .absolute()
            .size_full()
    }

    /// A block with its grip in the left gutter, which shows on hover and drags it, and the
    /// line where a dragged block would land.
    fn render_block_frame(
        &self,
        block: &'static PanelBlock,
        content: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = block.id;
        let group: SharedString = format!("panel-block-{id}").into();
        let drop = self.panel_blocks.drop.filter(|_| cx.has_active_drag());
        let is_dragged = drop.is_some_and(|drop| drop.dragged == id);
        let line = drop
            .and_then(|drop| drop.over)
            .filter(|(over, _)| *over == id)
            .map(|(_, place)| place);
        let dragged = DraggedBlock {
            id,
            label: block.label,
        };
        let grip = div()
            .id(("panel-block-grip", id_index(id)))
            .debug_selector(move || format!("panel-block-grip-{id}"))
            .absolute()
            .top_0()
            .left(-GUTTER)
            .h(if block.is_meter {
                METER_ROW_HEIGHT
            } else {
                rows::ROW_HEIGHT
            })
            .w(GUTTER)
            .flex()
            .items_center()
            .justify_center()
            .rounded_sm()
            .cursor_grab()
            .occlude()
            // Clear rather than hidden until the block is hovered, as t3code's (`opacity-0`), so
            // it takes the press that starts a drag as soon as the pointer is over it.
            .when(!is_dragged, |grip| {
                grip.opacity(0.)
                    .group_hover(group.clone(), |style| style.opacity(1.))
            })
            .child(
                Icon::new(IconName::GripVertical)
                    .size(IconSize::XSmall)
                    .color(Color::Custom(cx.theme().colors().text_muted.opacity(0.7))),
            )
            .on_drag(dragged.clone(), drag_view);
        // The icon a block's first row leads with drags it too. It takes the press, so letting
        // go where it started doesn't click the row (and open the editor), but not the
        // pointer, so the row still lights under it.
        // A finger drags none, and its taps on the icon are the row's.
        let takes_drags = !has_touch_sizes(cx);
        let icon_handle = (block.leads_with_icon && takes_drags).then(|| {
            div()
                .id(("panel-block-icon-handle", id_index(id)))
                .debug_selector(move || format!("panel-block-icon-handle-{id}"))
                .absolute()
                .top_0()
                .left_0()
                .h(rows::ROW_HEIGHT)
                .w(ICON_HANDLE_WIDTH)
                .cursor_grab()
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_drag(dragged, drag_view)
        });
        div()
            .id(("panel-block", id_index(id)))
            .debug_selector(move || format!("panel-block-{id}"))
            .group(group)
            .relative()
            .when(is_dragged, |frame| frame.opacity(0.4))
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DraggedBlock>, _, cx| {
                    if !event.bounds.contains(&event.event.position) {
                        return;
                    }
                    let dragged = event.drag(cx).id;
                    let over_lower_half = event.event.position.y > event.bounds.center().y;
                    let settings = AppSettingsStore::global(cx).read(cx).settings();
                    let place = blocks::drop_place(settings, dragged, id, over_lower_half);
                    let drop = PanelDrop {
                        dragged,
                        over: place.map(|place| (id, place)),
                    };
                    if this.panel_blocks.drop != Some(drop) {
                        this.panel_blocks.drop = Some(drop);
                        cx.notify();
                    }
                }),
            )
            .on_drop(
                cx.listener(move |this, _: &DraggedBlock, _, cx| this.drop_panel_block(id, cx)),
            )
            .child(content)
            .children(icon_handle)
            .when(takes_drags, |frame| frame.child(grip))
            .children(line.map(|place| drop_line(place, cx)))
            .into_any_element()
    }

    /// Moves the dragged block where its line showed on `target`, into the target's part: the
    /// same settings the menu changes.
    fn drop_panel_block(&mut self, target: &str, cx: &mut Context<Self>) {
        let drop = self.panel_blocks.drop.take();
        if let Some(PanelDrop {
            dragged,
            over: Some((over, place)),
        }) = drop
            && over == target
        {
            AppSettingsStore::global(cx).update(cx, |store, cx| {
                store.update(
                    |settings| blocks::drop_block(settings, dragged, target, place),
                    cx,
                )
            });
        }
        cx.notify();
    }

    /// With every block hidden, the panel's one row, which opens the menu to bring them back.
    fn render_choose_what_to_show(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .p_1()
            .child(
                crate::thread_inspector::ThreadInspector::render_row(
                    "panel-choose-what-to-show",
                    cx,
                )
                .cursor_pointer()
                .on_click(cx.listener(|this, _, window, cx| {
                    let position = window.mouse_position();
                    this.deploy_panel_menu(position, window, cx)
                }))
                .child(rows::row_icon(IconName::Filter))
                .child(rows::row_label("Choose what to show", cx)),
            )
            .into_any_element()
    }

    /// A right-click in the panel opens the menu that arranges its blocks.
    pub(super) fn on_panel_right_click(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.deploy_panel_menu(event.position, window, cx);
        cx.stop_propagation();
    }

    /// Opens the menu at the pointer's height beside the panel's left edge, so the panel
    /// stays in view and redraws as the blocks are arranged (`design/thread-panel-3`, topic 6
    /// B). It stays open until Escape or a click outside it.
    fn deploy_panel_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = cx.new(BlocksMenu::new);
        window.focus(&menu.focus_handle(cx), cx);
        let subscription =
            cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, window, cx| {
                this.panel_blocks.menu = None;
                // Focus goes back under the shell, so its actions still reach it.
                window.focus(&this.focus_handle(cx), cx);
                cx.notify();
            });
        let (position, anchor) = match self.panel_blocks.bounds.get() {
            Some(panel) => (
                point(panel.left() - MENU_GAP, position.y),
                gpui::Anchor::TopRight,
            ),
            None => (position, gpui::Anchor::TopLeft),
        };
        self.panel_blocks.menu = Some((menu, position, anchor, subscription));
        cx.notify();
    }

    /// The open menu, where it opened.
    pub(super) fn render_panel_menu(&self) -> Option<AnyElement> {
        let (menu, position, anchor, _) = self.panel_blocks.menu.as_ref()?;
        Some(
            deferred(
                anchored()
                    .position(*position)
                    .anchor(*anchor)
                    .snap_to_window_with_margin(px(8.))
                    .child(menu.clone()),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

/// Neighbors of one group in a section.
fn group_sections(framed: Vec<(&'static PanelBlock, AnyElement)>) -> Vec<Vec<AnyElement>> {
    let mut sections: Vec<(Option<BlockGroup>, Vec<AnyElement>)> = Vec::new();
    for (block, framed) in framed {
        match sections.last_mut() {
            Some((Some(group), blocks)) if block.group == Some(*group) => blocks.push(framed),
            _ => sections.push((block.group, vec![framed])),
        }
    }
    sections.into_iter().map(|(_, blocks)| blocks).collect()
}

fn drag_view(
    dragged: &DraggedBlock,
    _: Point<Pixels>,
    _: &mut Window,
    cx: &mut App,
) -> Entity<DraggedBlockView> {
    let label = dragged.label;
    cx.new(|_| DraggedBlockView { label })
}

/// The accent line where a dragged block lands, above or below the row it's over, in the
/// panel and in its menu.
fn drop_line(place: Place, cx: &App) -> Div {
    div()
        .debug_selector(|| "panel-block-drop-line".into())
        .absolute()
        .left(px(8.))
        .right(px(8.))
        .h(px(2.))
        .rounded_full()
        .bg(cx.theme().colors().border_focused)
        .map(|line| match place {
            Place::Below => line.bottom(-px(1.)),
            Place::Above => line.top(-px(1.)),
        })
}

/// A section of the panel, with a faint line above it after the first, and a gutter at its
/// left for its blocks' grips.
fn section(blocks: Vec<AnyElement>, has_line: bool, hairline: gpui::Hsla) -> Div {
    v_flex()
        .flex_none()
        .py_1()
        .px(GUTTER)
        .when(has_line, |section| {
            section.border_t_1().border_color(hairline)
        })
        .children(blocks)
}

/// A block's place in the catalog, for its elements' ids.
fn id_index(id: &str) -> usize {
    PANEL_BLOCKS
        .iter()
        .position(|block| block.id == id)
        .unwrap_or(PANEL_BLOCKS.len())
}
