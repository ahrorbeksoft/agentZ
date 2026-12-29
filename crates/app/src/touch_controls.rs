//! Touch-sized controls shared by the phone's docks and sheets (`design/mobile-view`): a 44 px
//! button with no icons, key bindings or tooltips, which a small screen can reach with a thumb.

use gpui::{App, ClickEvent, Div, ElementId, Entity, SharedString, Stateful, Window, px};
use text_input::TextInput;
use ui::prelude::*;

use crate::responsive::TOUCH_TARGET_MIN;

/// A phone list's search field (`top-nav-B`): 16 px text, so iOS doesn't zoom into it, and a
/// Clear big enough to touch while there's something to clear. `id` names it, and its Clear
/// `{id}-clear`.
pub(crate) fn phone_search_field(
    id: &'static str,
    input: Entity<TextInput>,
    clear: Option<impl Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
    cx: &App,
) -> Stateful<Div> {
    let clear_id = SharedString::from(format!("{id}-clear"));
    h_flex()
        .id(id)
        .debug_selector(move || id.into())
        .flex_1()
        .min_w_0()
        .h(px(38.))
        .px_3()
        .gap_2()
        .items_center()
        .rounded(px(10.))
        .bg(cx.theme().colors().editor_background)
        .child(
            Icon::new(IconName::MagnifyingGlass)
                .size(IconSize::Small)
                .color(Color::Placeholder),
        )
        .child(div().flex_1().min_w_0().text_size(px(16.)).child(input))
        .children(clear.map(|clear| {
            div()
                .id(clear_id.clone())
                .debug_selector(move || clear_id.to_string())
                .size(TOUCH_TARGET_MIN)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_click(clear)
                .child(
                    Icon::new(IconName::Close)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
        }))
}

/// A touch target's button: 44 px high, rounded 12, the label centered at 16 px. The primary
/// action is the accent's fill; the rest are the hover fill's quiet buttons.
pub(crate) fn touch_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    cx: &App,
) -> Stateful<Div> {
    touch_button_impl(id, label, primary, false, None, cx)
}

/// The same button for a label too long for one line (a permission option in the agent's own
/// words): at least 44 px high and growing, the label wrapping to centered lines inside it.
/// The label carries a `{id}-label` debug selector.
pub(crate) fn wrapping_touch_button(
    id: SharedString,
    label: impl Into<SharedString>,
    primary: bool,
    cx: &App,
) -> Stateful<Div> {
    let label_selector = format!("{id}-label");
    touch_button_impl(id, label, primary, true, Some(label_selector), cx)
}

fn touch_button_impl(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    wrap: bool,
    label_selector: Option<String>,
    cx: &App,
) -> Stateful<Div> {
    let colors = cx.theme().colors();
    let (fill, border, text, semibold) = if primary {
        (
            colors.text_accent,
            colors.text_accent,
            colors.editor_background,
            true,
        )
    } else {
        (colors.element_hover, colors.border, colors.text, false)
    };
    let active_fill = if primary {
        colors.text_accent.opacity(0.85)
    } else {
        colors.element_active
    };
    let button = h_flex()
        .id(id)
        .px(px(16.))
        .rounded(px(12.))
        .border_1()
        .border_color(border)
        .bg(fill)
        .justify_center()
        .cursor_pointer()
        .active(move |style| style.bg(active_fill));
    let button = if wrap {
        button.min_h(px(44.)).h_auto().py(px(10.))
    } else {
        button.h(px(44.))
    };
    let label_div = div()
        .text_size(px(16.))
        .text_color(text)
        .when(semibold, |this| {
            this.font_weight(gpui::FontWeight::SEMIBOLD)
        });
    let label_div = if wrap {
        label_div.w_full().min_w_0().text_center()
    } else {
        label_div
    };
    let label_div = match label_selector {
        Some(selector) => label_div.debug_selector(|| selector),
        None => label_div,
    };
    button.child(label_div.child(label.into()))
}
