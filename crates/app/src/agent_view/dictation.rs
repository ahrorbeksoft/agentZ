//! The composer's side of dictation: its mic button before Send (t3code's place for it,
//! `ComposerSpeechButton.tsx`), ⌘⇧D and Escape, and the thin hooks the app-wide session in
//! `crate::dictation::session` needs to write into this composer. The session owns the helper,
//! so dictation keeps running when this view leaves the screen.

use gpui::{AnyElement, App, Context, Entity, Focusable, KeyBinding, Window, px};
use ui::{SpinnerLabel, Tooltip, prelude::*};

use crate::dictation::insertion::Placement;
use crate::dictation::models::DictationModels;
use crate::dictation::session::{DictationPhase, DictationSession, ThreadDictationStart};
use crate::dictation::{self, Support};
use crate::machines::ThreadKey;

use super::{AgentView, KEY_CONTEXT};

gpui::actions!(
    agent,
    [
        /// Starts dictating into the message, or stops and puts the final words in.
        ToggleDictation
    ]
);

/// t3code's shortcut (`mod+shift+d`); only the Mac has a microphone here.
pub(super) fn bind_keys(cx: &mut App) {
    if cfg!(target_os = "macos") {
        cx.bind_keys([KeyBinding::new(
            "cmd-shift-d",
            ToggleDictation,
            Some(KEY_CONTEXT),
        )]);
    }
}

impl AgentView {
    pub(crate) fn dictation_composer(&self) -> Entity<text_input::TextInput> {
        self.composer.clone()
    }

    pub(crate) fn dictation_thread_key(&self, cx: &App) -> ThreadKey {
        ThreadKey {
            machine: self.client.read(cx).machine(),
            thread: self.thread_id,
        }
    }

    pub(crate) fn dictation_available(&self, cx: &App) -> bool {
        dictation::support(cx) == Support::Available
            && !self.is_archived
            && self.dictation_permission_blocker(cx).is_none()
    }

    /// Why the mic can't start: macOS has already refused or restricted the microphone
    /// (`not determined` isn't here: starting dictation is what asks), or no language's pack
    /// is downloaded yet.
    fn dictation_permission_blocker(&self, cx: &App) -> Option<&'static str> {
        if dictation::microphone_permission(cx).is_blocked() {
            Some("The microphone is not allowed for agentZ")
        } else if !DictationModels::is_ready(cx) {
            Some("Pick a language in Settings › Dictation")
        } else {
            None
        }
    }

    /// What the session needs to start in this composer: where its words go, and which
    /// thread the composer is.
    fn thread_dictation_start(&self, cx: &App) -> ThreadDictationStart {
        let composer = self.composer.read(cx);
        ThreadDictationStart {
            key: self.dictation_thread_key(cx),
            placement: Placement::new(composer.text(), composer.selection()),
        }
    }

    /// Starts dictating into this composer, as the mic button does. False when dictation is
    /// unavailable or already running.
    pub(crate) fn start_dictation(&mut self, cx: &mut Context<Self>) -> bool {
        if DictationSession::global(cx).read(cx).is_active() || !self.dictation_available(cx) {
            return false;
        }
        let start = self.thread_dictation_start(cx);
        DictationSession::start_thread_dictation(cx.entity(), start, cx);
        true
    }

    /// Finishes the app's dictation, as the mic button does while it listens.
    #[cfg(test)]
    pub(crate) fn finish_dictation(&mut self, cx: &mut Context<Self>) {
        DictationSession::finish(cx);
    }

    /// ⌘⇧D down. The session decides whether this first press starts, finishes, or is the
    /// key repeat of a press still held.
    pub(super) fn toggle_dictation(
        &mut self,
        _: &ToggleDictation,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let session = DictationSession::global(cx);
        if !session.read(cx).is_active() && !self.dictation_available(cx) {
            return;
        }
        let start = self.thread_dictation_start(cx);
        DictationSession::press_thread_shortcut(cx.entity(), start, cx);
    }

    /// The mic is a click, not a held chord: it toggles immediately and has no key-up coming.
    fn click_dictation(&mut self, cx: &mut Context<Self>) {
        let session = DictationSession::global(cx);
        if session.read(cx).is_active() {
            DictationSession::finish(cx);
            return;
        }
        if !self.dictation_available(cx) {
            return;
        }
        let start = self.thread_dictation_start(cx);
        DictationSession::start_thread_dictation(cx.entity(), start, cx);
    }

    /// The letter half of ⌘⇧D came up.
    pub(super) fn dictation_key_up(
        &mut self,
        event: &gpui::KeyUpEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "d" {
            DictationSession::release_thread_shortcut(cx);
        }
    }

    /// A modifier half of ⌘⇧D came up; macOS reports that as a flags change, not a key-up.
    pub(super) fn dictation_modifiers_changed(
        &mut self,
        event: &gpui::ModifiersChangedEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !event.modifiers.platform || !event.modifiers.shift {
            DictationSession::release_thread_shortcut(cx);
        }
    }

    /// Send while this composer's dictation is running: finish first, then send once the words
    /// are in. True when the dictation took it.
    pub(super) fn send_after_dictation(&mut self, cx: &mut Context<Self>) -> bool {
        DictationSession::send_after_dictation(self.dictation_thread_key(cx), cx)
    }

    /// Stops the app's dictation and takes its words back out, or dismisses its error. False
    /// when there was neither, so Escape goes on to what it does otherwise.
    pub(super) fn cancel_dictation(&mut self, cx: &mut Context<Self>) -> bool {
        DictationSession::cancel(cx)
    }

    /// The mic button for the composer's footer, before Send, with a failure's notice beside
    /// it; nothing where this Mac can't dictate.
    pub(super) fn render_dictation_control(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let key = self.dictation_thread_key(cx);
        let session = DictationSession::global(cx);
        let session = session.read(cx);
        let is_target = session.is_target(key);
        let active_elsewhere = session.is_active() && !is_target;
        let permission_blocker = self.dictation_permission_blocker(cx);
        if (dictation::support(cx) != Support::Available || self.is_archived) && !is_target {
            return None;
        }
        let phase = if is_target {
            session.phase().clone()
        } else {
            DictationPhase::Idle
        };
        let colors = cx.theme().colors();
        let focus = self.composer.focus_handle(cx);
        let button_size = super::send_button::SEND_BUTTON_SIZE;
        let button = match &phase {
            DictationPhase::Idle | DictationPhase::Error { .. } => {
                let icon = if permission_blocker.is_some() {
                    IconName::MicMute
                } else {
                    IconName::Mic
                };
                let disabled = active_elsewhere || permission_blocker.is_some();
                let button = div()
                    .id("dictation")
                    .debug_selector(|| "dictation-button".into())
                    .size(button_size)
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(colors.element_background.opacity(0.45))
                    .when(disabled, |button| button.opacity(0.45))
                    .when(!disabled, |button| {
                        button
                            .cursor_pointer()
                            .hover(|style| style.bg(colors.element_hover))
                            .on_click(cx.listener(|this, _, _, cx| this.click_dictation(cx)))
                    })
                    .tooltip(move |window, cx| {
                        if active_elsewhere {
                            Tooltip::text("Voice input is already listening")(window, cx)
                        } else if let Some(reason) = permission_blocker {
                            Tooltip::text(reason)(window, cx)
                        } else {
                            Tooltip::for_action_in(
                                "Start Voice Input",
                                &ToggleDictation,
                                &focus,
                                cx,
                            )
                        }
                    })
                    .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted));
                if permission_blocker.is_some() {
                    div()
                        .debug_selector(|| "dictation-blocked".into())
                        .child(button)
                        .into_any_element()
                } else {
                    button.into_any_element()
                }
            }
            DictationPhase::Preparing => {
                let status = "Starting voice input…";
                div()
                    .id("dictation")
                    .debug_selector(|| "dictation-preparing".into())
                    .size(button_size)
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(colors.element_background.opacity(0.45))
                    .child(
                        SpinnerLabel::new()
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .tooltip(Tooltip::text(status))
                    .into_any_element()
            }
            DictationPhase::Listening => {
                let seconds = session.elapsed().as_secs();
                let tooltip = format!(
                    "Stop Voice Input · {}{}:{:02}",
                    session
                        .language()
                        .map(|language| format!("{language} · "))
                        .unwrap_or_default(),
                    seconds / 60,
                    seconds % 60
                );
                // Compact soft-red pill with live audio level bars + stop square
                // (`design/model-picker-3`, topic 8 A).
                let error = cx.theme().status().error;
                let level = session.level().clamp(0.0, 1.0);
                let bars = [0.45_f32, 0.9, 0.65, 1.0, 0.5].into_iter().map(|weight| {
                    let height = px(4. + (10. * weight * (0.25 + 0.75 * level)));
                    div().w(px(2.)).h(height).rounded_full().bg(error)
                });
                div()
                    .id("dictation")
                    .debug_selector(|| "dictation-listening".into())
                    .h(button_size)
                    .px_2p5()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_full()
                    .bg(error.opacity(0.18))
                    .border_1()
                    .border_color(error.opacity(0.35))
                    .cursor_pointer()
                    .hover(|style| style.bg(error.opacity(0.26)))
                    .tooltip(move |_, cx| {
                        Tooltip::for_action_in(tooltip.clone(), &ToggleDictation, &focus, cx)
                    })
                    .on_click(cx.listener(|_, _, _, cx| DictationSession::finish(cx)))
                    .child(
                        h_flex()
                            .h(px(14.))
                            .items_center()
                            .gap(px(2.))
                            .children(bars),
                    )
                    .child(div().size(px(7.)).rounded(px(1.5)).bg(error))
                    .into_any_element()
            }
            DictationPhase::Finishing => div()
                .id("dictation")
                .debug_selector(|| "dictation-finishing".into())
                .size(button_size)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(colors.element_background.opacity(0.45))
                .child(
                    SpinnerLabel::new()
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .tooltip(Tooltip::text("Transcribing…"))
                .into_any_element(),
        };
        let notice = match &phase {
            DictationPhase::Error { code, message } => Some(
                h_flex()
                    .id("dictation-error")
                    .debug_selector(|| "dictation-error".into())
                    .min_w_0()
                    .gap_1()
                    .child(
                        Label::new(code.label())
                            .size(LabelSize::Small)
                            .color(Color::Error)
                            .truncate(),
                    )
                    .tooltip(Tooltip::text(message.clone()))
                    .child(
                        IconButton::new("dismiss-dictation-error", IconName::Close)
                            .icon_size(IconSize::XSmall)
                            .icon_color(Color::Muted)
                            .tooltip(Tooltip::text("Dismiss"))
                            .on_click(cx.listener(|_, _, _, cx| {
                                DictationSession::cancel(cx);
                            })),
                    ),
            ),
            _ => None,
        };
        Some(
            h_flex()
                .min_w_0()
                .gap_1()
                .children(notice)
                .child(button)
                .into_any_element(),
        )
    }
}
