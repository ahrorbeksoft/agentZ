//! The head of the sidebar: a search field in its toolbar with New Thread beside it. The
//! threads have it, and in Workspace mode the files do (`shell/files_face.rs`).

use gpui::{App, Entity, Focusable as _, Stateful, Window};
use text_input::TextInput;
use ui::{Tooltip, prelude::*};

use crate::NewThread;
use crate::agent_view::TOOLBAR_HEIGHT;
use crate::machines::{Machines, Scope};

/// t3code's search field: the row's hover fill, and while it has the keyboard its focus ring
/// (`focus-within:ring-1 ring-inset ring-ring/70`, t3code#25251). The border is always there,
/// so focus doesn't move the field.
pub(crate) fn render_search_field(
    id: &'static str,
    input: &Entity<TextInput>,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let is_focused = input.focus_handle(cx).is_focused(window);
    let colors = cx.theme().colors();
    let field_background = colors.ghost_element_hover;
    let ring = if is_focused {
        colors.border_focused.opacity(0.7)
    } else {
        gpui::transparent_black()
    };
    h_flex()
        .id(id)
        .debug_selector(move || {
            if is_focused {
                "sidebar-search-ring".into()
            } else {
                id.into()
            }
        })
        .flex_1()
        .min_w_0()
        .h_7()
        .px_1p5()
        .gap_1()
        .rounded_md()
        .border_1()
        .border_color(ring)
        .when(is_focused, |this| this.bg(field_background))
        .hover(|this| this.bg(field_background))
        .child(
            Icon::new(IconName::MagnifyingGlass)
                .size(IconSize::Small)
                .color(Color::Muted),
        )
        .child(div().flex_1().min_w_0().child(input.clone()))
}

/// The toolbar around the field.
pub(crate) fn search_toolbar(cx: &App) -> Div {
    h_flex()
        .h(TOOLBAR_HEIGHT)
        .flex_none()
        // The field's own padding and border keep the glass where it was.
        .pl(px(5.))
        .pr_2()
        .gap_1()
        .border_b_1()
        .border_color(cx.theme().colors().border)
}

pub(crate) fn render_new_thread_button(cx: &App) -> IconButton {
    let title = if Machines::global(cx).read(cx).scope(cx) == Scope::Chats {
        "New Chat"
    } else {
        "New Thread"
    };
    IconButton::new("sidebar-new-thread", IconName::Plus)
        .icon_size(IconSize::Small)
        .tooltip(move |_, cx| Tooltip::for_action(title, &NewThread, cx))
        .on_click(|_, window, cx| window.dispatch_action(Box::new(NewThread), cx))
}
