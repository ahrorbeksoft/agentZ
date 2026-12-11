//! The composer's Stop and send button (`design/composer-subthreads`, topic 2 B): while the
//! agent works, Stop stays and the send button says what Enter does, "Steer ↵", or "Queue ⌘↵"
//! while ⌘ (Ctrl on Linux) is held, and ⌘-click queues; "Update queued message" while one is
//! edited (topic 3 A). An agent that can't take a message into its turn keeps the queue's
//! round button, as before.

use gpui::{AnyElement, App, ClickEvent, Context, Window};
use ui::{Tooltip, prelude::*};

use super::{AgentView, QueueMessage};

/// t3code's Send is `h-9 w-9` (36 px) beside its 14 px text, and agentZ's UI text is 14 px too
/// (`ComposerPrimaryActions.tsx`, PR #24865).
pub(super) const SEND_BUTTON_SIZE: gpui::Pixels = gpui::px(36.);
/// t3code's Send grows 5% under the pointer (`hover:scale-105`).
const SEND_BUTTON_HOVER_SCALE: f32 = 1.05;
/// The worded button's height, inside Send's box.
const WORDED_BUTTON_HEIGHT: gpui::Pixels = gpui::px(30.);

/// What sending the composer's message does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SendAction {
    /// It goes to the agent.
    Send,
    /// It waits in the queue for the turn to end.
    Queue,
    /// It goes into the turn the agent is working on.
    Steer,
    /// It replaces the queued message being edited, in its place.
    Update,
}

impl AgentView {
    /// What sending does: Steer while an agent that takes messages mid-turn works, unless
    /// `queue` (⌘ held, or ⌘↵), and Queue while it waits on anything else.
    pub(super) fn send_action(&self, queue: bool, cx: &App) -> SendAction {
        if self.editing_queued.is_some() {
            return SendAction::Update;
        }
        let thread = self.thread.read(cx);
        let waits = thread.is_working()
            || !thread.state.queued_messages.is_empty()
            || !thread.state.steering_messages.is_empty()
            || thread.workspace_setup().is_some();
        if !waits {
            SendAction::Send
        } else if !queue && self.steers_from_composer(cx) {
            SendAction::Steer
        } else {
            SendAction::Queue
        }
    }

    /// Whether the composer's Enter goes into the running turn: the agent takes messages
    /// there (ACP v2, or `agy acp`'s prompts), and the turn has started.
    pub(super) fn steers_from_composer(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        thread.is_working() && thread.state.supports_steering && thread.workspace_setup().is_none()
    }

    /// Stop while the agent works, and the send button.
    pub(super) fn render_send_controls(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let thread = self.thread.read(cx);
        let is_generating = thread.is_working();
        let is_editor_empty = self.composer.read(cx).text().trim().is_empty();
        let action = self.send_action(window.modifiers().secondary(cx), cx);
        let worded = matches!(action, SendAction::Steer | SendAction::Update)
            || (action == SendAction::Queue && self.steers_from_composer(cx));
        let mut controls = Vec::new();
        // Stop stays beside the worded button; the queue's round button takes its place, as
        // before, for an agent that can't take a message mid-turn.
        if is_generating && (is_editor_empty || worded) {
            controls.push(
                div()
                    .debug_selector(|| "stop-box".into())
                    .size(SEND_BUTTON_SIZE)
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        IconButton::new("stop-generation", IconName::Stop)
                            .icon_color(Color::Error)
                            .style(ButtonStyle::Tinted(ui::TintColor::Error))
                            .tooltip(Tooltip::text("Stop Generation"))
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(menu::Cancel), cx)
                            }),
                    )
                    .into_any_element(),
            );
            if is_editor_empty && action != SendAction::Update {
                return controls;
            }
        }
        let button = if worded {
            self.render_worded_button(action, is_editor_empty, cx)
        } else {
            self.render_round_button(action, is_editor_empty, cx)
        };
        controls.push(
            div()
                .debug_selector(|| "send-box".into())
                .h(SEND_BUTTON_SIZE)
                .min_w(SEND_BUTTON_SIZE)
                // A round Send's box stays 36 px while it grows under the pointer; the
                // worded button's follows its words.
                .when(!worded, |this| this.w(SEND_BUTTON_SIZE))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(button)
                .into_any_element(),
        );
        controls
    }

    /// Send, and the queue's button: t3code's round button in the theme's action color
    /// (`design/t3-colors`, topic 3), with its soft shadow in that color and its 5% grow under
    /// the pointer, over its box's edges without moving anything.
    fn render_round_button(
        &self,
        action: SendAction,
        is_editor_empty: bool,
        cx: &App,
    ) -> AnyElement {
        let thread = self.thread.read(cx);
        let needs_login = self.needs_login(cx);
        let has_failed = matches!(
            thread.status(),
            agentz_protocol::thread::ConnectionStatus::Failed(_)
        );
        let can_send = !(is_editor_empty || has_failed || needs_login);
        let action_colors = if can_send {
            crate::theme_colors::action_colors(cx)
        } else {
            crate::theme_colors::disabled_action_colors(cx)
        };
        let icon = if thread.is_working() {
            IconName::QueueMessage
        } else {
            IconName::Send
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
                Icon::new(icon)
                    .size(IconSize::Small)
                    .color(Color::Custom(action_colors.foreground)),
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
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(menu::Confirm), cx))
            })
            .tooltip(Tooltip::text(if needs_login {
                "Log In to Send"
            } else if is_editor_empty {
                "Type to Send"
            } else if action == SendAction::Queue {
                "Queue and Send"
            } else {
                "Send Message"
            }))
            .into_any_element()
    }

    /// The button that says what Enter does: "Steer ↵", "Queue ⌘↵" while ⌘ is held, or
    /// "Update queued message". A ⌘-click queues.
    fn render_worded_button(
        &self,
        action: SendAction,
        is_editor_empty: bool,
        cx: &App,
    ) -> AnyElement {
        let can_send = !is_editor_empty && !self.needs_login(cx);
        let action_colors = if can_send {
            crate::theme_colors::action_colors(cx)
        } else {
            crate::theme_colors::disabled_action_colors(cx)
        };
        let modifier_sends = crate::app_settings::AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .use_modifier_to_send;
        let (icon, label, key, tooltip, selector) = match action {
            SendAction::Steer => (
                Some(IconName::ArrowUp),
                "Steer",
                Some(key_text(modifier_sends, false)),
                "Send into the Current Turn",
                "send-message-steer",
            ),
            SendAction::Update => (
                None,
                "Update queued message",
                None,
                "Update Queued Message",
                "send-message-update",
            ),
            _ => (
                Some(IconName::QueueMessage),
                "Queue",
                Some(key_text(true, modifier_sends)),
                "Send Once This Turn Ends",
                "send-message-queue",
            ),
        };
        let foreground = action_colors.foreground;
        h_flex()
            .id("send-message")
            .debug_selector(move || selector.into())
            .h(WORDED_BUTTON_HEIGHT)
            .px_3()
            .gap_1()
            .flex_none()
            .rounded_full()
            .bg(action_colors.background)
            .text_ui_sm(cx)
            .text_color(foreground)
            .children(icon.map(|icon| {
                Icon::new(icon)
                    .size(IconSize::XSmall)
                    .color(Color::Custom(foreground))
            }))
            .child(label)
            .children(key.map(|key| div().opacity(0.7).child(key)))
            .when(can_send, |button| {
                button
                    .shadow(crate::theme_colors::action_shadow(&action_colors))
                    .cursor_pointer()
                    .hover(|style| style.bg(action_colors.hover))
                    .on_click(|event: &ClickEvent, window, cx| {
                        if event.modifiers().secondary(cx) {
                            window.dispatch_action(Box::new(QueueMessage), cx)
                        } else {
                            window.dispatch_action(Box::new(menu::Confirm), cx)
                        }
                    })
            })
            .tooltip(Tooltip::text(tooltip))
            .into_any_element()
    }
}

/// Enter as the composer's keys send it: with ⌘ (Ctrl on Linux) when `secondary`, and Shift.
fn key_text(secondary: bool, shift: bool) -> String {
    let mac = cfg!(target_os = "macos");
    let mut text = String::new();
    if secondary {
        text.push_str(if mac { "⌘" } else { "Ctrl+" });
    }
    if shift {
        text.push_str(if mac { "⇧" } else { "Shift+" });
    }
    text.push('↵');
    text
}
