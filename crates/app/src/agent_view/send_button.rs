//! The composer's primary action buttons (`design/model-picker-3`, topics 6 B & 7 A):
//! - Idle: matched 30 px high-contrast ↑ circle (dimmed when empty or unavailable).
//! - Working: soft-red 30 px circular ■ Stop button while the composer is empty; once
//!   something's typed it's the same ↑ Send, which queues (Enter again steers).

use gpui::{AnyElement, Context, Window};
use ui::{Tooltip, prelude::*};

use super::AgentView;

/// Matched 30 px circular button baseline for Send and Stop
/// (`design/model-picker-3`, topics 6 B, 7 A & 8 A).
pub(super) const SEND_BUTTON_SIZE: gpui::Pixels = gpui::px(30.);
/// Subtle 5% hover scale inside the button's fixed box so the footer never shifts.
const SEND_BUTTON_HOVER_SCALE: f32 = 1.05;

impl AgentView {
    pub(super) fn render_send_controls(
        &self,
        _window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let thread = self.thread.read(cx);
        let is_generating = thread.is_working();
        let is_editor_empty = self.composer.read(cx).text().trim().is_empty();
        let has_failed = matches!(
            thread.status(),
            agentz_protocol::thread::ConnectionStatus::Failed(_)
        );
        let needs_login = self.needs_login(cx);
        let error = cx.theme().status().error;

        if is_generating && is_editor_empty {
            let stop_button = div()
                .id("stop-generation")
                .debug_selector(|| "stop-generation".into())
                .size(SEND_BUTTON_SIZE)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(error.opacity(0.18))
                .border_1()
                .border_color(error.opacity(0.32))
                .cursor_pointer()
                .hover(|style| style.bg(error.opacity(0.28)))
                .tooltip(Tooltip::text("Stop Generation"))
                // Stops the turn itself rather than dispatching Escape's Cancel from the
                // focus: in a browser the press moves focus off the composer first, and the
                // action then never reached it.
                .on_click(cx.listener(|this, _, _, cx| this.stop_turn(cx)))
                .child(
                    div().debug_selector(|| "ICON-Stop".into()).child(
                        Icon::new(IconName::Stop)
                            .size(IconSize::XSmall)
                            .color(Color::Error),
                    ),
                );
            return vec![send_box("send-box", stop_button.into_any_element())];
        }

        // agentZ's one button (Stop, or Send once something's typed), the same ↑ while the
        // agent works: Enter or a click then queues, and Enter again in the empty composer
        // steers (the user's word of December 12, 2026, in place of design/model-picker-3
        // topic 7 A's "Steer ↵" pill beside Stop).
        let can_send = !(is_editor_empty || has_failed || needs_login);
        let tooltip = if needs_login {
            "Log In to Send"
        } else if is_editor_empty {
            "Type to Send"
        } else if self.editing_queued_message(cx).is_some() {
            "Update Queued Message"
        } else if is_generating {
            "Queue and Send"
        } else {
            "Send Message"
        };
        vec![send_box("send-box", send_circle(can_send, tooltip, cx))]
    }
}

/// The 30 px place Send or Stop sits in, so the footer keeps its height while Send grows on
/// hover.
fn send_box(selector: &'static str, button: AnyElement) -> AnyElement {
    div()
        .debug_selector(move || selector.into())
        .size(SEND_BUTTON_SIZE)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(button)
        .into_any_element()
}

/// The high-contrast ↑ circle (design/model-picker-3 topic 7 A), dimmed while it can't send.
fn send_circle(can_send: bool, tooltip: &'static str, cx: &mut Context<AgentView>) -> AnyElement {
    // Sends itself rather than dispatching Enter's Confirm from the focus: in a browser the
    // press moves focus off the composer first, and the action then never reached it.
    let on_send = cx.listener(|this, _, window, cx| this.send(&menu::Confirm, window, cx));
    let colors = cx.theme().colors();
    let (bg, fg) = if can_send {
        (colors.text, colors.background)
    } else {
        (colors.text.opacity(0.10), colors.text_muted.opacity(0.55))
    };
    div()
        .id("send-message")
        .debug_selector(|| "send-message".into())
        .size(SEND_BUTTON_SIZE)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(bg)
        .child(
            div().debug_selector(|| "send-icon-send".into()).child(
                Icon::new(IconName::ArrowUp)
                    .size(IconSize::Small)
                    .color(Color::Custom(fg)),
            ),
        )
        .when(can_send, |button| {
            button
                .cursor_pointer()
                .hover(move |style| {
                    style
                        .bg(colors.text.opacity(0.88))
                        .size(SEND_BUTTON_SIZE * SEND_BUTTON_HOVER_SCALE)
                })
                .on_click(on_send)
        })
        .tooltip(Tooltip::text(tooltip))
        .into_any_element()
}
