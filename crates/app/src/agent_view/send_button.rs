//! The composer's primary action buttons (`design/model-picker-3`, topics 6 B & 7 A):
//! - Idle: matched 30 px high-contrast ↑ circle (dimmed when empty or unavailable).
//! - Working: soft-red 30 px circular ■ Stop button while the composer is empty; once
//!   something's typed it's the same ↑ Send, which queues (Enter again steers). A subthread
//!   that only waits for what its agent left running has it too.
//!   So does a thread whose worktree or pasture is being made for its message.
//! - Dictating: ↑ Send even while the composer is empty, which stops and sends what was heard.
//! On a phone they're bigger (32 px at rest, 36 expanded) and accent-filled
//! (`design/mobile-view`, topic 8), without the tooltips a touch screen can't show.

use agentz_protocol::workspace::WorkspaceSetup;
use gpui::{AnyElement, Context, Pixels, Window};
use ui::{Tooltip, prelude::*};

use super::AgentView;
use crate::dictation::session::DictationSession;

/// Matched 30 px circular button baseline for Send, Stop, and Dictation
/// (`design/model-picker-3`, topics 6 B, 7 A & 8 A).
pub(super) const SEND_BUTTON_SIZE: gpui::Pixels = gpui::px(30.);
/// Subtle 5% hover scale inside the button's fixed box so the footer never shifts.
const SEND_BUTTON_HOVER_SCALE: f32 = 1.05;

/// How Send/Stop is drawn: the desktop's 30 px, or the phone's bigger accent circle.
#[derive(Clone, Copy)]
pub(super) struct SendButtonStyle {
    pub size: Pixels,
    pub phone: bool,
}

impl Default for SendButtonStyle {
    fn default() -> Self {
        Self {
            size: SEND_BUTTON_SIZE,
            phone: false,
        }
    }
}

impl AgentView {
    pub(super) fn render_send_controls(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        self.render_send_controls_styled(SendButtonStyle::default(), window, cx)
    }

    pub(super) fn render_send_controls_styled(
        &self,
        style: SendButtonStyle,
        _window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let thread = self.thread.read(cx);
        let is_generating = thread.is_working()
            || self.is_opening_at_work(cx)
            || thread
                .workspace_setup()
                .is_some_and(WorkspaceSetup::is_being_made);
        // While dictating, words may still come: Send waits for them and sends them.
        let has_nothing_to_send = self.composer.read(cx).text().trim().is_empty()
            && !DictationSession::global(cx)
                .read(cx)
                .takes_send(self.thread_key(cx));
        let has_failed = matches!(
            thread.status(),
            agentz_protocol::thread::ConnectionStatus::Failed(_)
        );
        let needs_login = self.needs_login(cx);
        let error = cx.theme().status().error;

        if (is_generating || self.waits_in_background(cx)) && has_nothing_to_send {
            let stop_button = div()
                .id("stop-generation")
                .debug_selector(|| "stop-generation".into())
                .size(style.size)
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
                .when(!style.phone, |button| {
                    button.tooltip(Tooltip::text("Stop Generation"))
                })
                // Stops the turn itself rather than dispatching Escape's Cancel from the
                // focus: in a browser the press moves focus off the composer first, and the
                // action then never reached it.
                .on_click(cx.listener(|this, _, _, cx| {
                    // Not also the pill's own grow-click on a phone.
                    cx.stop_propagation();
                    this.stop_turn(cx);
                }))
                .child(
                    div().debug_selector(|| "ICON-Stop".into()).child(
                        Icon::new(IconName::Stop)
                            .size(IconSize::XSmall)
                            .color(Color::Error),
                    ),
                );
            return vec![send_box(
                "send-box",
                style.size,
                stop_button.into_any_element(),
            )];
        }

        // agentZ's one button (Stop, or Send once something's typed), the same ↑ while the
        // agent works: Enter or a click then queues, and Enter again in the empty composer
        // steers (the user's word of December 12, 2026, in place of design/model-picker-3
        // topic 7 A's "Steer ↵" pill beside Stop).
        let can_send = !(has_nothing_to_send || has_failed || needs_login);
        let tooltip = if self.send_when_connected {
            // Sent once the machine is back on another route (`design/connections` 6 A).
            "Sending Once Connected…"
        } else if needs_login {
            "Log In to Send"
        } else if has_nothing_to_send {
            "Type to Send"
        } else if self.editing_queued_message(cx).is_some() {
            "Update Queued Message"
        } else if is_generating {
            "Queue and Send"
        } else {
            "Send Message"
        };
        vec![send_box(
            "send-box",
            style.size,
            send_circle(can_send, tooltip, style, cx),
        )]
    }
}

/// The place Send or Stop sits in, so the footer keeps its height while Send grows on hover.
fn send_box(selector: &'static str, size: Pixels, button: AnyElement) -> AnyElement {
    div()
        .debug_selector(move || selector.into())
        .size(size)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(button)
        .into_any_element()
}

/// The high-contrast ↑ circle (design/model-picker-3 topic 7 A), dimmed while it can't send.
/// On a phone it's the accent circle of `design/mobile-view` topic 8, without a tooltip.
fn send_circle(
    can_send: bool,
    tooltip: &'static str,
    style: SendButtonStyle,
    cx: &mut Context<AgentView>,
) -> AnyElement {
    // Sends itself rather than dispatching Enter's Confirm from the focus: in a browser the
    // press moves focus off the composer first, and the action then never reached it.
    let on_send = cx.listener(|this, _, window, cx| {
        cx.stop_propagation();
        this.send(&menu::Confirm, window, cx);
    });
    let colors = cx.theme().colors();
    let (bg, fg) = if style.phone {
        if can_send {
            (colors.border_focused, colors.editor_background)
        } else {
            (colors.element_selected, colors.text_muted)
        }
    } else if can_send {
        (colors.text, colors.background)
    } else {
        (colors.text.opacity(0.10), colors.text_muted.opacity(0.55))
    };
    div()
        .id("send-message")
        .debug_selector(|| "send-message".into())
        .size(style.size)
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
            let button = button.cursor_pointer().on_click(on_send);
            if style.phone {
                button
            } else {
                button.hover(move |style_| {
                    style_
                        .bg(colors.text.opacity(0.88))
                        .size(style.size * SEND_BUTTON_HOVER_SCALE)
                })
            }
        })
        .when(!style.phone, |button| {
            button.tooltip(Tooltip::text(tooltip))
        })
        .into_any_element()
}
