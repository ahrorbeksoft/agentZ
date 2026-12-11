//! The composer's primary action buttons (`design/model-picker-3`, topics 6 B & 7 A):
//! - Idle: matched 30 px high-contrast ↑ circle (dimmed when empty or unavailable).
//! - Working: soft-red 30 px circular ■ Stop button; when typing mid-turn, a `"Steer ↵"`
//!   (or `"Queue ↵"`) pill appears beside Stop so you can steer/queue or stop at any time.

use gpui::{AnyElement, Context, Window};
use ui::{Tooltip, prelude::*};

use super::AgentView;

/// Matched 30 px circular button baseline for Send, Stop, and Dictation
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
        let supports_steering = thread.state.supports_steering;
        let is_editor_empty = self.composer.read(cx).text().trim().is_empty();
        let has_failed = matches!(
            thread.status(),
            agentz_protocol::thread::ConnectionStatus::Failed(_)
        );
        let needs_login = self.needs_login(cx);
        let colors = cx.theme().colors();
        let error = cx.theme().status().error;

        if is_generating {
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
                .on_click(|_, window, cx| window.dispatch_action(Box::new(menu::Cancel), cx))
                .child(
                    div().debug_selector(|| "ICON-Stop".into()).child(
                        Icon::new(IconName::Stop)
                            .size(IconSize::XSmall)
                            .color(Color::Error),
                    ),
                );
            let mut controls = vec![
                div()
                    .debug_selector(|| "send-box".into())
                    .size(SEND_BUTTON_SIZE)
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(stop_button)
                    .into_any_element(),
            ];
            if !is_editor_empty {
                let can_send = !(has_failed || needs_login);
                let pill_label = if supports_steering {
                    "Steer ↵"
                } else {
                    "Queue ↵"
                };
                let (bg, fg) = if can_send {
                    (colors.text, colors.background)
                } else {
                    (colors.text.opacity(0.10), colors.text_muted.opacity(0.55))
                };
                let steer_pill = div()
                    .id("send-message")
                    .debug_selector(|| "send-message".into())
                    .h(SEND_BUTTON_SIZE)
                    .px_3()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(bg)
                    .when(can_send, |pill| {
                        pill.cursor_pointer()
                            .hover(|style| style.bg(colors.text.opacity(0.88)))
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(menu::Confirm), cx)
                            })
                    })
                    .tooltip(Tooltip::text(if needs_login {
                        "Log In to Send"
                    } else if supports_steering {
                        "Queue and Steer"
                    } else {
                        "Queue and Send"
                    }))
                    .child(
                        div().debug_selector(|| "send-icon-queue".into()).child(
                            Label::new(pill_label)
                                .size(LabelSize::Small)
                                .color(Color::Custom(fg)),
                        ),
                    )
                    .into_any_element();
                controls.push(steer_pill);
            }
            return controls;
        }

        let can_send = !(is_editor_empty || has_failed || needs_login);
        let (bg, fg) = if can_send {
            (colors.text, colors.background)
        } else {
            (colors.text.opacity(0.10), colors.text_muted.opacity(0.55))
        };
        let button = div()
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
                    .hover(|style| {
                        style
                            .bg(colors.text.opacity(0.88))
                            .size(SEND_BUTTON_SIZE * SEND_BUTTON_HOVER_SCALE)
                    })
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(menu::Confirm), cx))
            })
            .tooltip(Tooltip::text(if needs_login {
                "Log In to Send"
            } else if is_editor_empty {
                "Type to Send"
            } else {
                "Send Message"
            }))
            .into_any_element();

        vec![
            div()
                .debug_selector(|| "send-box".into())
                .size(SEND_BUTTON_SIZE)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(button)
                .into_any_element(),
        ]
    }
}
