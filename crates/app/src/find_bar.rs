//! What the find bars of a thread, an opened file and a terminal share (`design/thread-search`,
//! 1 B): after the query, ‹ ›, the count and ×.

use gpui::{Action, Div, FocusHandle};
use ui::{IconButtonShape, Tooltip, prelude::*};

/// A button of a find bar. As in Zed, a click puts the cursor in the query and acts as the key
/// would there.
pub(crate) fn find_button(
    id: impl Into<SharedString>,
    icon: IconName,
    tooltip: &'static str,
    action: &'static dyn Action,
    is_on: bool,
    is_enabled: bool,
    query: &FocusHandle,
) -> Div {
    let id = id.into();
    let selector = id.clone();
    let clicked = query.clone();
    let query = query.clone();
    div()
        .flex_none()
        .debug_selector(move || selector.to_string())
        .child(
            IconButton::new(id, icon)
                .shape(IconButtonShape::Square)
                .toggle_state(is_on)
                .disabled(!is_enabled)
                .on_click(move |_, window, cx| {
                    if !clicked.is_focused(window) {
                        window.focus(&clicked, cx);
                    }
                    window.dispatch_action(action.boxed_clone(), cx);
                })
                .tooltip(move |_, cx| Tooltip::for_action_in(tooltip, action, &query, cx)),
        )
}

/// ‹ › and the count ("2/9"), for the bar whose elements' ids start with `name`.
pub(crate) fn find_steps(
    name: &'static str,
    count: String,
    has_matches: bool,
    previous: &'static dyn Action,
    next: &'static dyn Action,
    query: &FocusHandle,
) -> Div {
    let step = |id: &str, icon: IconName, tooltip: &'static str, action: &'static dyn Action| {
        find_button(
            format!("{name}-{id}"),
            icon,
            tooltip,
            action,
            false,
            has_matches,
            query,
        )
    };
    h_flex()
        .flex_none()
        .gap_1()
        .child(step(
            "previous",
            IconName::ChevronLeft,
            "Previous Match",
            previous,
        ))
        .child(step("next", IconName::ChevronRight, "Next Match", next))
        .child(
            div()
                .debug_selector(move || format!("{name}-count"))
                .ml_1()
                .min_w(rems(2.5))
                .child(
                    Label::new(count)
                        .size(LabelSize::Small)
                        .when(!has_matches, |this| this.color(Color::Muted)),
                ),
        )
}

/// The ×, for the bar whose elements' ids start with `name`.
pub(crate) fn find_close(
    name: &'static str,
    close: &'static dyn Action,
    query: &FocusHandle,
) -> Div {
    find_button(
        format!("{name}-close"),
        IconName::Close,
        "Close Search",
        close,
        false,
        true,
        query,
    )
}
