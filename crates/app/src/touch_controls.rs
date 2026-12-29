//! Touch-sized controls shared by the phone's docks and sheets (`design/mobile-view`): a 44 px
//! button with no icons, key bindings or tooltips, which a small screen can reach with a thumb.

use gpui::{App, Div, ElementId, SharedString, Stateful, px};
use ui::prelude::*;

use crate::controls::{ActionStyle, TOUCH_RADIUS};

/// A touch target's button: 44 px high, the label centered at 16 px, larger and smaller with the
/// Text size setting, in the main button's look or the gray one's, as a sheet's own
/// (`controls::ActionSize::Sheet`).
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
    let (look, border) = if primary {
        let look = ActionStyle::Primary.look(cx);
        (look, look.border)
    } else {
        (ActionStyle::Outline.look(cx), cx.theme().colors().border)
    };
    let button = h_flex()
        .id(id)
        .px(px(16.))
        .rounded(TOUCH_RADIUS)
        .border_1()
        .border_color(border)
        .bg(look.background)
        .justify_center()
        .cursor_pointer()
        .active(move |style| style.bg(look.pressed));
    let button = if wrap {
        button.min_h(px(44.)).h_auto().py(px(10.))
    } else {
        button.min_h(px(44.))
    };
    let label_div = div()
        .text_size(rems_from_px(16_f32))
        .text_color(look.text)
        .font_weight(if primary {
            gpui::FontWeight::SEMIBOLD
        } else {
            gpui::FontWeight::MEDIUM
        });
    let label_div = if wrap {
        label_div.w_full().min_w_0().text_center()
    } else {
        label_div.min_w_0().truncate()
    };
    let label_div = match label_selector {
        Some(selector) => label_div.debug_selector(|| selector),
        None => label_div,
    };
    button.child(label_div.child(label.into()))
}
