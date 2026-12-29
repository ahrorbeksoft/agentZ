//! The menu that arranges the panel's blocks (`design/thread-panel-3`): Zed's context menu laid
//! out as the panel is, a header for each part (Top, "Fills the rest" with Lineage and Chats,
//! Bottom) over its blocks in their order, then Reset to Default (topics 1 A, 3 A, 4 B and 6).
//! Each row has an always-shown grip, the block's icon, its name and an eye at its right,
//! crossed out while the block is hidden, when the row stays in place, dimmed (topic 2 C). A
//! click on a row hides or shows its block, and dragging it moves the block, into the part of
//! the row it's dropped on or an empty part's "Drag a block here". Each change saves at once,
//! so the panel beside it redraws, and the menu stays open until Escape or a click outside.

use gpui::{
    App, Context, DismissEvent, DragMoveEvent, EventEmitter, FocusHandle, Focusable, Pixels, Point,
    Render, Subscription, Window, px, relative,
};
use theme::BufferLineHeight;
use ui::utils::WithRemSize;
use ui::{ListItem, ListSeparator, ListSubHeader, prelude::*};

use super::{drop_line, id_index};
use crate::agent_view::thread_panel::blocks::{self, PanelBlock, Part, Place};
use crate::app_settings::AppSettingsStore;
use crate::theme_colors::action_colors;

/// The menu's key context, where Escape closes it. "menu" too, as Zed's menus have it, so the
/// shell leaves Escape to it.
pub(crate) const MENU_KEY_CONTEXT: &str = "ThreadPanelMenu";
const KEY_CONTEXT_WITH_MENU: &str = "menu ThreadPanelMenu";
/// Wide enough for the longest name, "Machine and folder", with its grip, icon and eye.
const MENU_WIDTH: Pixels = px(236.);
/// Zed's menu entries' height.
const ROW_HEIGHT: Pixels = px(26.);

pub(crate) struct BlocksMenu {
    focus_handle: FocusHandle,
    /// The row being dragged, and where it would land.
    drop: Option<ListDrop>,
    /// Redraws as the settings change, from here or from a drag in the panel.
    _settings: Subscription,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ListDrop {
    dragged: &'static str,
    over: Option<Over>,
}

/// What a dragged row is over: a block's row, with where beside it it would land, or an empty
/// part's slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Over {
    Row(&'static str, Place),
    Slot(Part),
}

/// What a row of the menu drags.
#[derive(Clone)]
struct DraggedRow {
    block: &'static PanelBlock,
}

/// The row under the pointer while it's dragged: raised, with its grip, icon and name.
struct DraggedRowView {
    block: &'static PanelBlock,
}

impl Render for DraggedRowView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let row = row_content(self.block, true)
            .w(MENU_WIDTH - px(8.))
            .h(ROW_HEIGHT)
            .px_1p5()
            .rounded_sm()
            .border_1()
            .border_color(colors.border)
            .bg(colors.elevated_surface_background)
            .shadow_md();
        with_menu_text(row, cx)
    }
}

impl EventEmitter<DismissEvent> for BlocksMenu {}

impl Focusable for BlocksMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BlocksMenu {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        let settings = AppSettingsStore::global(cx);
        Self {
            focus_handle: cx.focus_handle(),
            drop: None,
            _settings: cx.observe(&settings, |_, _, cx| cx.notify()),
        }
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn set_drop(&mut self, drop: ListDrop, cx: &mut Context<Self>) {
        if self.drop != Some(drop) {
            self.drop = Some(drop);
            cx.notify();
        }
    }

    /// A block's row: a click hides or shows it, a drag moves it.
    fn render_row(
        &self,
        block: &'static PanelBlock,
        is_shown: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = block.id;
        let drop = self.drop.filter(|_| cx.has_active_drag());
        let is_dragged = drop.is_some_and(|drop| drop.dragged == id);
        let line = drop.and_then(|drop| match drop.over {
            Some(Over::Row(over, place)) if over == id => Some(place),
            _ => None,
        });
        let row = row_content(block, is_shown)
            .id(("panel-menu-row", id_index(id)))
            .debug_selector(move || format!("panel-menu-row-{id}"))
            .relative()
            .h(ROW_HEIGHT)
            .px_1p5()
            .rounded_sm()
            .cursor_pointer()
            .hover(|style| style.bg(cx.theme().colors().ghost_element_hover))
            .when(is_dragged, |row| row.opacity(0.4))
            .child(
                Icon::new(if is_shown {
                    IconName::Eye
                } else {
                    IconName::EyeOff
                })
                .size(IconSize::Small)
                .color(if is_shown {
                    Color::Muted
                } else {
                    Color::Placeholder
                }),
            )
            .on_click(move |_, _, cx| set_shown(block, !is_shown, cx))
            .on_drag(DraggedRow { block }, |dragged, _: Point<Pixels>, _, cx| {
                let block = dragged.block;
                cx.new(|_| DraggedRowView { block })
            })
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DraggedRow>, _, cx| {
                    if !event.bounds.contains(&event.event.position) {
                        return;
                    }
                    let dragged = event.drag(cx).block.id;
                    let over_lower_half = event.event.position.y > event.bounds.center().y;
                    let settings = AppSettingsStore::global(cx).read(cx).settings();
                    let place = blocks::drop_place(settings, dragged, id, over_lower_half);
                    let over = place.map(|place| Over::Row(id, place));
                    this.set_drop(ListDrop { dragged, over }, cx);
                }),
            )
            .on_drop(cx.listener(move |this, _: &DraggedRow, _, cx| {
                if let Some(ListDrop {
                    dragged,
                    over: Some(Over::Row(over, place)),
                }) = this.drop.take()
                    && over == id
                {
                    update_settings(cx, |settings| {
                        blocks::drop_block(settings, dragged, id, place)
                    });
                }
                cx.notify();
            }))
            .children(line.map(|place| drop_line(place, cx)));
        div().px_1().child(row)
    }

    /// An empty part's slot, where a dragged row joins the part.
    fn render_slot(&self, part: Part, cx: &mut Context<Self>) -> impl IntoElement {
        let is_over = self
            .drop
            .filter(|_| cx.has_active_drag())
            .is_some_and(|drop| drop.over == Some(Over::Slot(part)));
        let colors = cx.theme().colors();
        div().px_1().child(
            div()
                .id(("panel-menu-slot", part as usize))
                .debug_selector(move || format!("panel-menu-slot-{}", part.label()))
                .h(ROW_HEIGHT)
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .border_1()
                .border_dashed()
                .border_color(if is_over {
                    action_colors(cx).background
                } else {
                    colors.border
                })
                .child(
                    Label::new("Drag a block here")
                        .size(LabelSize::XSmall)
                        .color(Color::Placeholder),
                )
                .on_drag_move(
                    cx.listener(move |this, event: &DragMoveEvent<DraggedRow>, _, cx| {
                        if !event.bounds.contains(&event.event.position) {
                            return;
                        }
                        let block = event.drag(cx).block;
                        // Lineage and Chats stay in their part, and only they go there.
                        let over =
                            (!block.fills && part != Part::Fills).then_some(Over::Slot(part));
                        this.set_drop(
                            ListDrop {
                                dragged: block.id,
                                over,
                            },
                            cx,
                        );
                    }),
                )
                .on_drop(cx.listener(move |this, dragged: &DraggedRow, _, cx| {
                    if this.drop.take().and_then(|drop| drop.over) == Some(Over::Slot(part)) {
                        let id = dragged.block.id;
                        update_settings(cx, |settings| blocks::drop_in_part(settings, id, part));
                    }
                    cx.notify();
                })),
        )
    }
}

impl Render for BlocksMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        let order = blocks::resolve_order(&settings.thread_panel_order);
        let choices = settings.thread_panel_items.clone();
        let parts = settings.thread_panel_parts.clone();
        let is_default = blocks::is_default(settings);
        let mut list = v_flex()
            .id("panel-menu")
            .debug_selector(|| "panel-menu".into())
            .key_context(KEY_CONTEXT_WITH_MENU)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::cancel))
            .on_mouse_down_out(
                cx.listener(|this, _, window, cx| this.cancel(&menu::Cancel, window, cx)),
            )
            .occlude()
            .elevation_2(cx)
            .w(MENU_WIDTH)
            .py_1();
        for part in Part::ALL {
            list = list.child(ListSubHeader::new(part.label()).inset(true));
            let mut rows = order
                .iter()
                .copied()
                .filter(|block| blocks::part_of(block, &parts) == part)
                .peekable();
            if rows.peek().is_none() {
                list = list.child(self.render_slot(part, cx));
            }
            for block in rows {
                let is_shown = blocks::is_shown(block, &choices);
                list = list.child(self.render_row(block, is_shown, cx));
            }
        }
        let list = list.child(ListSeparator).child(
            div().debug_selector(|| "panel-menu-reset".into()).child(
                ListItem::new("panel-menu-reset")
                    .inset(true)
                    .disabled(is_default)
                    .on_click(|_, _, cx| update_settings(cx, blocks::reset))
                    .child(Label::new("Reset to Default").color(if is_default {
                        Color::Disabled
                    } else {
                        Color::Default
                    })),
            ),
        );
        with_menu_text(list, cx)
    }
}

/// Zed's context menu's text around `content`, which sets its own size and line height whatever
/// it opened from.
fn with_menu_text(content: impl IntoElement, cx: &App) -> WithRemSize {
    let settings = theme::theme_settings(cx);
    WithRemSize::new(settings.ui_font_size(cx))
        .font_family(settings.ui_font(cx).family.clone())
        .line_height(relative(BufferLineHeight::Comfortable.value()))
        .child(content)
}

/// A row's grip, icon and name, the icon and name dimmed while the block is hidden.
fn row_content(block: &'static PanelBlock, is_shown: bool) -> Div {
    let dimmed = if is_shown {
        Color::Muted
    } else {
        Color::Placeholder
    };
    h_flex()
        .gap_1p5()
        .child(
            Icon::new(IconName::GripVertical)
                .size(IconSize::XSmall)
                .color(Color::Placeholder),
        )
        .child(Icon::new(block.icon).size(IconSize::Small).color(dimmed))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Label::new(block.label).truncate().color(if is_shown {
                    Color::Default
                } else {
                    Color::Placeholder
                })),
        )
}

fn set_shown(block: &'static PanelBlock, shown: bool, cx: &mut App) {
    update_settings(cx, |settings| {
        blocks::set_shown(&mut settings.thread_panel_items, block, shown)
    });
}

fn update_settings(cx: &mut App, change: impl FnOnce(&mut crate::app_settings::AppSettings)) {
    AppSettingsStore::global(cx).update(cx, |store, cx| store.update(change, cx));
}
