//! Settings as a large sheet over the dimmed window, as Zed's settings window laid out inside
//! this one (`design/planned-ui`, topic 1): a click on the dimmed app closes it.

use gpui::{BoxShadow, Context, Entity, MouseButton};
use ui::prelude::*;

use super::Shell;
use super::title_bar::TITLE_BAR_HEIGHT;
use crate::settings_page::{SETTINGS_CORNER_RADIUS, SettingsPage};

const SHEET_WIDTH: Pixels = px(980.);
const SHEET_HEIGHT: Pixels = px(620.);

impl Shell {
    pub(super) fn render_settings_sheet(
        &self,
        page: Entity<SettingsPage>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id("settings-backdrop")
            .debug_selector(|| "settings-backdrop".into())
            .absolute()
            .top(TITLE_BAR_HEIGHT)
            .left_0()
            .right_0()
            .bottom_0()
            .flex()
            .items_center()
            .justify_center()
            .p_4()
            .bg(gpui::black().opacity(0.45))
            // As the modal layer: nothing under it gets the mouse, and pressing on it closes.
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_settings(window, cx)),
            )
            .child(
                div()
                    .id("settings-sheet")
                    .debug_selector(|| "settings-sheet".into())
                    .w(SHEET_WIDTH)
                    .h(SHEET_HEIGHT)
                    .max_w_full()
                    .max_h_full()
                    .rounded(SETTINGS_CORNER_RADIUS)
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(24.), gpui::black().opacity(0.55))
                            .blur_radius(px(64.)),
                    ])
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(page),
            )
    }
}
