//! The panel's blocks laid out, as t3code's `ThreadDetailsBlocks.tsx`, in their three parts
//! (`design/thread-panel-3`): Top, then Lineage and Chats taking the room left, then Bottom
//! pinned to the foot, each in the saved order; neighbors of one group in one section, a
//! faint line between sections. A right-click, or with every block hidden the panel's only row,
//! opens the menu that arranges them (`menu`); nothing in the panel itself drags (the user's
//! word of December 31, 2026).

mod menu;

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Context, DismissEvent, Entity, Focusable as _, MouseDownEvent, Pixels,
    Point, Subscription, Window, anchored, canvas, deferred, point, px,
};
use ui::{ScrollAxes, prelude::*};

use super::blocks::{self, BlockGroup, BlockInputs, PANEL_BLOCKS, PanelBlock, Part, Place};
use crate::agent_view::{AgentView, with_scrollbar};
use crate::app_settings::AppSettingsStore;
use crate::thread_inspector::rows;
use menu::BlocksMenu;
pub(crate) use menu::MENU_KEY_CONTEXT;

/// A section's gutter at each side of its rows; the right one has their lists' scrollbars.
pub(super) const GUTTER: Pixels = px(10.);
/// Between the menu and the panel's left edge, beside which it opens.
const MENU_GAP: Pixels = px(4.);
/// What the blocks that take the room left keep of it in a docked panel: a heading and two rows.
const MIN_FILLS_HEIGHT: Pixels = px(96.);

/// The panel's menu, kept by the thread's view.
#[derive(Default)]
pub(crate) struct PanelBlocksState {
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
            let framed = (block, render_block_frame(block, content));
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

fn render_block_frame(block: &'static PanelBlock, content: AnyElement) -> AnyElement {
    let id = block.id;
    div()
        .debug_selector(move || format!("panel-block-{id}"))
        .child(content)
        .into_any_element()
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

/// The accent line where a dragged block lands in the menu, above or below the row it's over.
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

/// A section of the panel, with a faint line above it after the first, and a gutter at each
/// side.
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
