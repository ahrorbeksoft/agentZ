//! The sidebar as a drawer over the content where the window has no room for it beside:
//! a touch tablet held upright, or a narrow desktop window.

use gpui::{AnyElement, App, MouseButton, Window};
use ui::prelude::*;

use crate::sidebar::SIDEBAR_WIDTH;

/// The sidebar over the content, with a dimmed backdrop whose press dismisses it.
pub(crate) fn render_sidebar_drawer(
    name: &'static str,
    top: Pixels,
    sidebar: AnyElement,
    on_dismiss: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(format!("{name}-backdrop"))
        .debug_selector(move || format!("{name}-backdrop"))
        .absolute()
        .inset_0()
        // What's at the window's top left stays over it, its toggle too.
        .top(top)
        .bg(gpui::black().opacity(0.32))
        .occlude()
        .on_mouse_down(MouseButton::Left, on_dismiss)
        .child(
            div()
                .debug_selector(move || name.to_string())
                .h_full()
                .w(SIDEBAR_WIDTH)
                .shadow(vec![
                    gpui::BoxShadow::new(px(8.), px(0.), gpui::black().opacity(0.25))
                        .blur_radius(px(24.)),
                ])
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(sidebar),
        )
}
