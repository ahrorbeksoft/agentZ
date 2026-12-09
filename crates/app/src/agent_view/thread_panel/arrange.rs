//! The panel's blocks laid out, as t3code's `ThreadDetailsBlocks.tsx`: in the saved order,
//! neighbors of one group in one section, a faint line between sections, each block with a
//! grip in its section's left gutter on hover that drags it to another place (an accent line
//! marks where it lands), as does the icon its first row leads with, and "Choose what to show" (`ThreadDetailsItemsMenu.tsx`) on a right-click
//! or, with every block hidden, as the panel's only row.

use gpui::{
    AnyElement, App, Context, DismissEvent, DragMoveEvent, Entity, Focusable as _, MouseDownEvent,
    Pixels, Point, Render, Subscription, Window, anchored, deferred, px,
};
use ui::{ContextMenu, ContextMenuEntry, ScrollAxes, prelude::*};

use super::blocks::{self, BlockGroup, BlockInputs, PANEL_BLOCKS, PanelBlock};
use crate::agent_view::{AgentView, with_scrollbar};
use crate::app_settings::AppSettingsStore;
use crate::theme_colors::action_colors;
use crate::thread_inspector::rows;

/// A section's left gutter, where its blocks' grips sit clear of their rows (t3code's
/// sections' `px-2`, with its grip's `w-2.5`, which our 12 px grip needs whole).
const GUTTER: Pixels = px(10.);
/// The width of a block's first row's icon, with the row's padding before it and half a gap
/// after: what drags the block from there.
const ICON_HANDLE_WIDTH: Pixels = px(31.);
/// The meters' rows, where a grip centers on a meter's first.
const METER_ROW_HEIGHT: Pixels = px(28.);

/// The panel's drag in progress and its menu, kept by the thread's view.
#[derive(Default)]
pub(crate) struct PanelBlocksState {
    /// The block being dragged and the one it's over.
    drop: Option<PanelDrop>,
    /// "Choose what to show", where it was opened.
    menu: Option<(Entity<ContextMenu>, Point<Pixels>, Subscription)>,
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
    over: &'static str,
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

/// How the blocks shown sit in the panel.
enum Unit {
    /// One block, or neighbors of a group, in a section.
    Section(Option<BlockGroup>, Vec<AnyElement>),
    /// Blocks that take the room left, scrolling together.
    Fills(Vec<AnyElement>),
}

/// The panel's blocks, drawn: those above, those at its foot, and whether any takes the room
/// left.
pub(super) struct ArrangedBlocks {
    pub body: Vec<AnyElement>,
    pub foot: Vec<AnyElement>,
    pub fills: bool,
}

impl AgentView {
    /// Draws the blocks the user shows, in their order.
    pub(super) fn arrange_panel_blocks(
        &self,
        inputs: &BlockInputs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ArrangedBlocks {
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        let order = blocks::resolve_order(&settings.thread_panel_order);
        let choices = settings.thread_panel_items.clone();
        let mut drawn: Vec<(&'static PanelBlock, AnyElement)> = Vec::new();
        for block in order.iter().copied() {
            if !blocks::is_shown(block, &choices) {
                continue;
            }
            if let Some(content) = (block.render)(self, inputs, window, cx) {
                drawn.push((block, content));
            }
        }
        if drawn.is_empty() {
            return ArrangedBlocks {
                body: vec![self.render_choose_what_to_show(cx)],
                foot: Vec::new(),
                fills: false,
            };
        }
        // The meters that end the order sit at the foot, as the panel has had them.
        let foot_start = drawn
            .iter()
            .rposition(|(block, _)| !block.at_foot)
            .map_or(0, |last| last + 1);
        let foot = drawn.split_off(foot_start);
        let position = |id: &str| order.iter().position(|block| block.id == id);
        let frame = |this: &Self,
                     (block, content): (&'static PanelBlock, AnyElement),
                     cx: &mut Context<Self>| {
            this.render_block_frame(block, content, &position, cx)
        };
        let units = group_units(
            drawn
                .into_iter()
                .map(|drawn| (drawn.0, frame(self, drawn, cx)))
                .collect(),
        );
        let fills = units.iter().any(|unit| matches!(unit, Unit::Fills(_)));
        let hairline = rows::hairline(cx);
        let body = units
            .into_iter()
            .enumerate()
            .map(|(index, unit)| match unit {
                Unit::Section(_, blocks) => section(blocks, index > 0, hairline).into_any_element(),
                Unit::Fills(blocks) => {
                    let sections = blocks
                        .into_iter()
                        .enumerate()
                        .map(|(index, block)| section(vec![block], index > 0, hairline));
                    with_scrollbar(
                        v_flex()
                            .id(("thread-panel-lineage", index))
                            .debug_selector(|| "thread-panel-lineage".into())
                            .flex_auto()
                            .min_h_0()
                            .overflow_y_scroll()
                            .children(sections),
                        // As its content high while it fits; floating, the card's height is
                        // its content's, so a basis of nothing would leave none.
                        v_flex()
                            .flex_auto()
                            .min_h_0()
                            .when(index > 0, |this| this.border_t_1().border_color(hairline)),
                        format!("thread-panel-lineage-{}-{index}", self.thread_id.0),
                        ScrollAxes::Vertical,
                        window,
                        cx,
                    )
                    .into_any_element()
                }
            })
            .collect();
        // The foot's meters part by group too: the thread's Context and usage, then the
        // machine's load, a line between them (t3code's ungrouped blocks are a section each).
        let foot = group_units(
            foot.into_iter()
                .map(|drawn| (drawn.0, frame(self, drawn, cx)))
                .collect(),
        )
        .into_iter()
        .enumerate()
        .map(|(index, unit)| match unit {
            Unit::Section(_, blocks) | Unit::Fills(blocks) => {
                section(blocks, index > 0, hairline).into_any_element()
            }
        })
        .collect();
        ArrangedBlocks { body, foot, fills }
    }

    /// A block with its grip in the left gutter, which shows on hover and drags it, and the
    /// line where a dragged block would land.
    fn render_block_frame(
        &self,
        block: &'static PanelBlock,
        content: AnyElement,
        position: &dyn Fn(&str) -> Option<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = block.id;
        let group: SharedString = format!("panel-block-{id}").into();
        let drop = self.panel_blocks.drop.filter(|_| cx.has_active_drag());
        let is_dragged = drop.is_some_and(|drop| drop.dragged == id);
        // A block moved down lands below its target, and one moved up above it.
        let line = drop
            .filter(|drop| drop.over == id && drop.dragged != id)
            .map(|drop| position(drop.dragged) < position(id));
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
            .h(if block.at_foot {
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
        let icon_handle = block.leads_with_icon.then(|| {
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
        let accent = action_colors(cx).background;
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
                    let drop = PanelDrop {
                        dragged: event.drag(cx).id,
                        over: id,
                    };
                    if this.panel_blocks.drop != Some(drop) {
                        this.panel_blocks.drop = Some(drop);
                        cx.notify();
                    }
                }),
            )
            .on_drop(cx.listener(move |this, dragged: &DraggedBlock, _, cx| {
                this.drop_panel_block(dragged.id, id, cx)
            }))
            .child(content)
            .children(icon_handle)
            .child(grip)
            .children(line.map(|below| {
                div()
                    .debug_selector(|| "panel-block-drop-line".into())
                    .absolute()
                    .left(px(8.))
                    .right(px(8.))
                    .h(px(2.))
                    .rounded_full()
                    .bg(accent)
                    .map(|line| {
                        if below {
                            line.bottom(-px(1.))
                        } else {
                            line.top(-px(1.))
                        }
                    })
            }))
            .into_any_element()
    }

    /// Moves the dragged block to where it was dropped, and keeps the order.
    fn drop_panel_block(&mut self, dragged: &str, target: &str, cx: &mut Context<Self>) {
        self.panel_blocks.drop = None;
        if dragged != target {
            AppSettingsStore::global(cx).update(cx, |store, cx| {
                store.update(
                    |settings| {
                        let order = blocks::resolve_order(&settings.thread_panel_order);
                        settings.thread_panel_order = blocks::move_block(&order, dragged, target);
                    },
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

    /// A right-click in the panel opens "Choose what to show" where it was.
    pub(super) fn on_panel_right_click(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.deploy_panel_menu(event.position, window, cx);
        cx.stop_propagation();
    }

    /// "Choose what to show" (t3code's `ThreadDetailsItemsMenuItems`): a check for each block,
    /// and Reset to default.
    fn deploy_panel_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = ContextMenu::build(window, cx, |mut menu, _, cx| {
            let settings = AppSettingsStore::global(cx).read(cx).settings();
            let choices = settings.thread_panel_items.clone();
            let is_default = blocks::is_default(&settings.thread_panel_order, &choices);
            menu = menu.header("Show in thread details");
            for block in PANEL_BLOCKS {
                let shown = blocks::is_shown(block, &choices);
                menu = menu.toggleable_entry(
                    block.label,
                    shown,
                    IconPosition::Start,
                    None,
                    move |_, cx| set_block_shown(block, !shown, cx),
                );
            }
            menu.separator().item(
                ContextMenuEntry::new("Reset to default")
                    .disabled(is_default)
                    .handler(|_, cx| reset_blocks(cx)),
            )
        });
        window.focus(&menu.focus_handle(cx), cx);
        let subscription =
            cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, window, cx| {
                this.panel_blocks.menu = None;
                // Focus goes back under the shell, so its actions still reach it.
                window.focus(&this.focus_handle(cx), cx);
                cx.notify();
            });
        self.panel_blocks.menu = Some((menu, position, subscription));
        cx.notify();
    }

    /// The open menu, where it was opened.
    pub(super) fn render_panel_menu(&self) -> Option<AnyElement> {
        let (menu, position, _) = self.panel_blocks.menu.as_ref()?;
        Some(
            deferred(
                anchored()
                    .position(*position)
                    .anchor(gpui::Anchor::TopLeft)
                    .snap_to_window_with_margin(px(8.))
                    .child(menu.clone()),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

/// Neighbors of one group in a section, and blocks that take the room left together.
fn group_units(framed: Vec<(&'static PanelBlock, AnyElement)>) -> Vec<Unit> {
    let mut units: Vec<Unit> = Vec::new();
    for (block, framed) in framed {
        match units.last_mut() {
            Some(Unit::Fills(blocks)) if block.fills => blocks.push(framed),
            Some(Unit::Section(Some(group), blocks)) if block.group == Some(*group) => {
                blocks.push(framed)
            }
            _ if block.fills => units.push(Unit::Fills(vec![framed])),
            _ => units.push(Unit::Section(block.group, vec![framed])),
        }
    }
    units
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

fn set_block_shown(block: &'static PanelBlock, shown: bool, cx: &mut App) {
    AppSettingsStore::global(cx).update(cx, |store, cx| {
        store.update(
            |settings| blocks::set_shown(&mut settings.thread_panel_items, block, shown),
            cx,
        )
    });
}

fn reset_blocks(cx: &mut App) {
    AppSettingsStore::global(cx).update(cx, |store, cx| {
        store.update(
            |settings| {
                settings.thread_panel_items.clear();
                settings.thread_panel_order.clear();
            },
            cx,
        )
    });
}
