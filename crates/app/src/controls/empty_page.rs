//! A page with nothing to show yet (`design/december-29`, topic 7b): in its middle, what will
//! be there and the buttons that get there, which Tab goes round.

use std::rc::Rc;

use gpui::{AnyElement, App, BoxShadow, ClickEvent, FocusHandle, FontWeight, SharedString, Window};
use ui::{Tooltip, prelude::*};

use super::ActionButton;

const PAGE_WIDTH: Pixels = px(440.);

/// One of the page's buttons, `name` naming it in tests.
pub(crate) struct EmptyPageButton {
    name: &'static str,
    label: &'static str,
    focus_handle: FocusHandle,
    tooltip: Option<SharedString>,
    on_click: Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>,
}

impl EmptyPageButton {
    pub(crate) fn new(
        name: &'static str,
        label: &'static str,
        focus_handle: &FocusHandle,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            name,
            label,
            focus_handle: focus_handle.clone(),
            tooltip: None,
            on_click: Rc::new(on_click),
        }
    }

    pub(crate) fn tooltip(mut self, tooltip: SharedString) -> Self {
        self.tooltip = Some(tooltip);
        self
    }

    fn render(self, cx: &App) -> AnyElement {
        let name = self.name;
        // Around the button, whose own fill would cover a ring inside it.
        let ring = vec![
            BoxShadow::new(px(0.), px(0.), cx.theme().colors().border_focused)
                .spread_radius(px(2.)),
        ];
        let on_key = self.on_click.clone();
        let on_click = self.on_click;
        let mut button = ActionButton::new(name, self.label)
            .touch_on_phone()
            .on_click(move |event, window, cx| on_click(event, window, cx));
        if let Some(tooltip) = self.tooltip {
            button = button.tooltip(Tooltip::text(tooltip));
        }
        // It has the keys, so Enter and Space press it; the button inside takes the mouse's
        // clicks before they get here.
        div()
            .id(SharedString::from(format!("{name}-focus")))
            .debug_selector(move || name.into())
            .track_focus(&self.focus_handle)
            .rounded(px(6.))
            .focus_visible(move |button| button.shadow(ring))
            .on_click(move |event, window, cx| on_key(event, window, cx))
            .child(button)
            .into_any_element()
    }
}

/// The page, centered both ways in the room it's given.
pub(crate) fn empty_page(
    icon: IconName,
    title: &'static str,
    words: &'static str,
    buttons: Vec<EmptyPageButton>,
    cx: &App,
) -> AnyElement {
    let has_buttons = !buttons.is_empty();
    let buttons: Vec<AnyElement> = buttons
        .into_iter()
        .map(|button| button.render(cx))
        .collect();
    v_flex()
        .debug_selector(|| "empty-page".into())
        .size_full()
        .p(px(24.))
        .items_center()
        .justify_center()
        .child(
            v_flex()
                .debug_selector(|| "empty-page-message".into())
                .w_full()
                .max_w(PAGE_WIDTH)
                .items_center()
                .text_center()
                .child(
                    Icon::new(icon)
                        .size(IconSize::Custom(rems_from_px(24_f32)))
                        .color(Color::Custom(cx.theme().colors().icon_placeholder)),
                )
                .child(
                    div()
                        .debug_selector(move || format!("empty-page-title-{title}"))
                        .mt(px(12.))
                        .child(Label::new(title).weight(FontWeight::SEMIBOLD)),
                )
                .child(
                    div()
                        .debug_selector(move || format!("empty-page-words-{words}"))
                        .w_full()
                        .mt(px(4.))
                        .child(Label::new(words).size(LabelSize::Small).color(Color::Muted)),
                )
                .when(has_buttons, |message| {
                    message.child(
                        h_flex()
                            .mt(px(16.))
                            .flex_wrap()
                            .justify_center()
                            .gap_2()
                            .children(buttons),
                    )
                }),
        )
        .into_any_element()
}

/// Tab and Shift-Tab over the page: to the next of its buttons, going round, or to the first
/// or the last while none has the keys.
pub(crate) fn focus_next_button(
    buttons: &[FocusHandle],
    forward: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let count = buttons.len();
    let next = match buttons.iter().position(|button| button.is_focused(window)) {
        Some(current) if forward => (current + 1) % count,
        Some(current) => (current + count - 1) % count,
        None if forward => 0,
        None => count.saturating_sub(1),
    };
    if let Some(button) = buttons.get(next) {
        window.focus(button, cx);
    }
}
