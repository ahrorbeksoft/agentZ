//! The composer's one send button: Stop while the agent works and there's nothing to send,
//! Queue while it works and there's text, and Send otherwise. Stop and Send sit in the same
//! box, so the row keeps its height as one replaces the other.

use gpui::{AnyElement, Context, Window};
use ui::{Tooltip, prelude::*};

use super::AgentView;

/// t3code's Send is `h-9 w-9` (36 px) beside its 14 px text, and agentZ's UI text is 14 px too
/// (`ComposerPrimaryActions.tsx`, PR #24865).
pub(super) const SEND_BUTTON_SIZE: gpui::Pixels = gpui::px(36.);
/// t3code's Send grows 5% under the pointer (`hover:scale-105`).
const SEND_BUTTON_HOVER_SCALE: f32 = 1.05;

impl AgentView {
    /// Stop is Zed's, tinted red (`design/theme-colors`, topic 3); Send is t3code's round
    /// button in the theme's action color (`design/t3-colors`, topic 3), with its soft shadow
    /// in that color and its 5% grow under the pointer, over the box's edges without moving
    /// anything.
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
        let button = if is_generating && is_editor_empty {
            IconButton::new("stop-generation", IconName::Stop)
                .icon_color(Color::Error)
                .style(ButtonStyle::Tinted(ui::TintColor::Error))
                .tooltip(Tooltip::text("Stop Generation"))
                .on_click(|_, window, cx| window.dispatch_action(Box::new(menu::Cancel), cx))
                .into_any_element()
        } else {
            let icon = if is_generating {
                IconName::QueueMessage
            } else {
                IconName::Send
            };
            let can_send = !(is_editor_empty || has_failed || needs_login);
            let action_colors = if can_send {
                crate::theme_colors::action_colors(cx)
            } else {
                crate::theme_colors::disabled_action_colors(cx)
            };
            let icon_selector = if is_generating {
                "send-icon-queue"
            } else {
                "send-icon-send"
            };
            div()
                .id("send-message")
                .debug_selector(|| "send-message".into())
                .size(SEND_BUTTON_SIZE)
                // Its box doesn't squeeze it back as it grows.
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(action_colors.background)
                .child(
                    div().debug_selector(move || icon_selector.into()).child(
                        Icon::new(icon)
                            .size(IconSize::Small)
                            .color(Color::Custom(action_colors.foreground)),
                    ),
                )
                .when(can_send, |button| {
                    button
                        .shadow(crate::theme_colors::action_shadow(&action_colors))
                        .cursor_pointer()
                        .hover(|style| {
                            style
                                .bg(action_colors.hover)
                                .size(SEND_BUTTON_SIZE * SEND_BUTTON_HOVER_SCALE)
                        })
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(menu::Confirm), cx)
                        })
                })
                .tooltip(Tooltip::text(if needs_login {
                    "Log In to Send"
                } else if is_editor_empty {
                    "Type to Send"
                } else if is_generating {
                    "Queue and Send"
                } else {
                    "Send Message"
                }))
                .into_any_element()
        };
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
