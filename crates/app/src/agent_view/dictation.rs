//! The composer's side of dictation (`design/dictation-2`): its mic before Send (t3code's
//! place for it, `ComposerSpeechButton.tsx`; drawn as `design/december-26`, topic 15 B), the
//! shortcut and Escape, the capsules over the
//! mic for clean-up and failures, and the thin hooks the app-wide session in
//! `crate::dictation::session` needs to write into this composer. The session owns the
//! recording, so dictation keeps running when this view leaves the screen.

use gpui::{
    AnyElement, App, Context, Focusable, Hsla, KeyBinding, KeyBindingContextPredicate, Keystroke,
    Modifiers, Window, px,
};
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use crate::app_settings::AppSettingsStore;
use crate::dictation::insertion::Placement;
use crate::dictation::models::DictationModels;
use crate::dictation::session::{DictationPhase, DictationSession, ThreadDictationStart};
use crate::dictation::{self, ErrorAction, Support};
use crate::machines::ThreadKey;

use super::{AgentView, KEY_CONTEXT};

mod fn_key;

pub(super) use fn_key::FnKey;

gpui::actions!(
    agent,
    [
        /// Starts dictating into the message, or stops and puts the final words in.
        ToggleDictation
    ]
);

/// The composer's key context while a key held to dictate into it is down.
pub(super) const KEY_HELD_CONTEXT: &str = "dictation_key_held";

/// Binds the shortcut Settings › Dictation names (t3code's `mod+shift+d` by default), and
/// binds it again as it changes; the old keys then do nothing in the composer.
pub(super) fn bind_keys(cx: &mut App) {
    let Some(store) = AppSettingsStore::try_global(cx) else {
        return;
    };
    let mut bound = store.read(cx).settings().dictation.shortcut.clone();
    bind_shortcut(None, &bound, cx);
    bind_send_while_held(Modifiers::function(), cx);
    cx.observe(&store, move |store, cx| {
        let shortcut = store.read(cx).settings().dictation.shortcut.clone();
        if shortcut != bound {
            bind_shortcut(Some(&bound), &shortcut, cx);
            bound = shortcut;
        }
    })
    .detach();
}

fn bind_shortcut(old: Option<&str>, new: &str, cx: &mut App) {
    let context = KeyBindingContextPredicate::parse(KEY_CONTEXT)
        .ok()
        .map(std::rc::Rc::new);
    let mut bindings = Vec::new();
    if let Some(old) = old
        && let Ok(binding) = KeyBinding::load(
            old,
            Box::new(gpui::NoAction),
            context.clone(),
            false,
            None,
            cx,
        )
    {
        bindings.push(binding);
    }
    match KeyBinding::load(new, Box::new(ToggleDictation), context, false, None, cx) {
        Ok(binding) => bindings.push(binding),
        Err(error) => log::warn!("the dictation shortcut {new:?} isn't a keystroke: {error}"),
    }
    cx.bind_keys(bindings);
    if let Ok(shortcut) = Keystroke::parse_with_os(new, cx.platform_info().os) {
        bind_send_while_held(shortcut.modifiers, cx);
    }
}

/// Has the key that sends, Enter or ⌘↵ as Settings says, send while a key with the modifiers
/// `held` is held to dictate too: they make it another keystroke. Only while it's held:
/// otherwise the keystroke is left to what else it does.
fn bind_send_while_held(held: Modifiers, cx: &mut App) {
    let bindings: Vec<KeyBinding> = [
        (Modifiers::none(), "!use_modifier_to_send"),
        (Modifiers::secondary_key(cx), "use_modifier_to_send"),
    ]
    .into_iter()
    .filter_map(|(sends_with, setting)| {
        let keystroke = Keystroke {
            modifiers: held | sends_with,
            key: "enter".into(),
            key_char: None,
        };
        // Within the input, whose own ⇧↵ makes a new line.
        let context = KeyBindingContextPredicate::parse(&format!(
            "{KEY_CONTEXT} && {KEY_HELD_CONTEXT} && {setting} > TextInput"
        ))
        .log_err()?;
        KeyBinding::load(
            &keystroke.unparse(cx.platform_info().os),
            Box::new(menu::Confirm),
            Some(std::rc::Rc::new(context)),
            false,
            None,
            cx,
        )
        .log_err()
    })
    .collect();
    cx.bind_keys(bindings);
}

/// The shortcut's keystroke, for telling when its keys come up.
fn shortcut_keystroke(cx: &App) -> Option<Keystroke> {
    let shortcut = AppSettingsStore::global(cx)
        .read(cx)
        .settings()
        .dictation
        .shortcut
        .clone();
    Keystroke::parse_with_os(&shortcut, cx.platform_info().os).ok()
}

impl AgentView {
    pub(crate) fn thread_key(&self, cx: &App) -> ThreadKey {
        ThreadKey {
            machine: self.client.read(cx).machine(),
            thread: self.thread_id,
        }
    }

    pub(crate) fn dictation_available(&self, cx: &App) -> bool {
        dictation::support(cx) == Support::Available
            && !self.is_archived
            && self.dictation_blocker(cx).is_none()
    }

    /// Why the mic can't start: the microphone is refused (`not determined` isn't here:
    /// starting dictation is what asks), or no language's pack is downloaded yet.
    fn dictation_blocker(&self, cx: &App) -> Option<&'static str> {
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
            key: self.thread_key(cx),
            composer: self.composer.clone(),
            placement: Placement::new(composer.text(), composer.selection()),
        }
    }

    /// Starts dictating into this composer, as the mic does. False when dictation is
    /// unavailable or already running.
    #[cfg(test)]
    pub(crate) fn start_dictation(&mut self, cx: &mut Context<Self>) -> bool {
        if DictationSession::global(cx).read(cx).is_active() || !self.dictation_available(cx) {
            return false;
        }
        let start = self.thread_dictation_start(cx);
        DictationSession::start_thread_dictation(cx.entity(), start, cx);
        true
    }

    /// Finishes the app's dictation, as the mic does while it listens.
    #[cfg(test)]
    pub(crate) fn finish_dictation(&mut self, cx: &mut Context<Self>) {
        DictationSession::finish(cx);
    }

    /// The shortcut went down. The session decides whether this first press starts,
    /// finishes, or is the key repeat of a press still held.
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

    /// Retry on a failed transcription's capsule: the kept audio, heard again.
    fn retry_dictation(&mut self, cx: &mut Context<Self>) {
        let start = self.thread_dictation_start(cx);
        DictationSession::retry(cx.entity(), start, cx);
    }

    /// The shortcut's key came up.
    pub(super) fn dictation_key_up(
        &mut self,
        event: &gpui::KeyUpEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if shortcut_keystroke(cx).is_some_and(|shortcut| shortcut.key == event.keystroke.key) {
            DictationSession::release_thread_shortcut(cx);
        }
    }

    /// A modifier of the shortcut came up; macOS reports that as a flags change, not a key-up.
    /// 🌐 (fn) alone is a gesture of its own ([`FnKey`]).
    pub(super) fn dictation_modifiers_changed(
        &mut self,
        event: &gpui::ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.fn_key_modifiers_changed(event.modifiers, window, cx);
        let Some(shortcut) = shortcut_keystroke(cx) else {
            return;
        };
        let wanted = shortcut.modifiers;
        let held = event.modifiers;
        let released = (wanted.platform && !held.platform)
            || (wanted.control && !held.control)
            || (wanted.alt && !held.alt)
            || (wanted.shift && !held.shift)
            || (wanted.function && !held.function);
        if released {
            DictationSession::release_thread_shortcut(cx);
        }
    }

    /// Whether a key held to dictate into this composer is still down, with which Enter sends
    /// too ([`bind_send_while_held`]).
    pub(super) fn is_dictation_key_held(&self, cx: &App) -> bool {
        let session = DictationSession::global(cx).read(cx);
        session.takes_send(self.thread_key(cx))
            && (self.fn_key.is_held() || session.is_shortcut_held())
    }

    /// Send while this composer's dictation is running stops it, and the message goes once its
    /// last words are in. True when the dictation took it.
    pub(super) fn send_after_dictation(&mut self, cx: &mut Context<Self>) -> bool {
        DictationSession::send_after_dictation(self.thread_key(cx), cx)
    }

    /// The draft changed: a clean-up failure's capsule clears itself (topic 15 C).
    pub(super) fn dictation_draft_changed(&mut self, cx: &mut Context<Self>) {
        DictationSession::draft_changed(self.thread_key(cx), cx);
    }

    /// Stops the app's dictation and takes its words back out, keeps words being cleaned up
    /// as heard, or dismisses its error. False when there was none of those, so Escape goes
    /// on to what it does otherwise.
    pub(super) fn cancel_dictation(&mut self, cx: &mut Context<Self>) -> bool {
        let key = self.thread_key(cx);
        let session = DictationSession::global(cx);
        let session = session.read(cx);
        // Another thread's error or clean-up isn't this composer's to dismiss.
        if !session.is_active() && !session.is_target(key) {
            return false;
        }
        DictationSession::cancel(cx)
    }

    /// The mic for the composer's footer, before Send, with its capsule over it; nothing where
    /// the app can't dictate.
    pub(super) fn render_dictation_control(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let key = self.thread_key(cx);
        let session = DictationSession::global(cx);
        let session = session.read(cx);
        let is_target = session.is_target(key);
        if (dictation::support(cx) != Support::Available || self.is_archived) && !is_target {
            return None;
        }
        let phase = if is_target {
            session.phase().clone()
        } else {
            DictationPhase::Idle
        };
        let active_elsewhere = session.is_active() && !is_target;
        let can_retry = session.can_retry();
        let listening = Listening {
            level: session.level(),
            elapsed: session.elapsed(),
            language: session.language().map(str::to_string),
        };
        let button = self.render_mic(&phase, active_elsewhere, listening, cx);
        let capsule = self.render_capsule(&phase, can_retry, cx);
        Some(
            div()
                .relative()
                .flex_none()
                .child(button)
                .children(capsule)
                .into_any_element(),
        )
    }

    fn render_mic(
        &self,
        phase: &DictationPhase,
        active_elsewhere: bool,
        listening: Listening,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let focus = self.composer.focus_handle(cx);
        let button_size = super::send_button::SEND_BUTTON_SIZE;
        let outline = mic_outline(cx);
        // As round as Send, so the microphone reads as a button beside it.
        let circle = || {
            div()
                .id("dictation")
                .size(button_size)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_1()
                .border_color(outline)
        };
        // Not listening yet, or no longer: the microphone is faded until it can be clicked
        // again.
        let waiting = |selector: &'static str, tooltip: &'static str| {
            circle()
                .debug_selector(move || selector.into())
                .child(
                    div().opacity(0.4).child(
                        Icon::new(IconName::Mic)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    ),
                )
                .tooltip(Tooltip::text(tooltip))
                .into_any_element()
        };
        match phase {
            DictationPhase::Idle
            | DictationPhase::Error { .. }
            | DictationPhase::CleanupFailed { .. } => {
                let blocker = self.dictation_blocker(cx);
                let icon = if blocker.is_some() {
                    IconName::MicMute
                } else {
                    IconName::Mic
                };
                let disabled = active_elsewhere || blocker.is_some();
                let button = circle()
                    .debug_selector(|| "dictation-button".into())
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
                        } else if let Some(reason) = blocker {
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
                if blocker.is_some() {
                    div()
                        .debug_selector(|| "dictation-blocked".into())
                        .child(button)
                        .into_any_element()
                } else {
                    button.into_any_element()
                }
            }
            DictationPhase::Preparing => waiting("dictation-preparing", "Starting voice input…"),
            DictationPhase::Finishing => waiting("dictation-finishing", "Transcribing…"),
            DictationPhase::CleaningUp => waiting("dictation-cleaning", "Cleaning up…"),
            DictationPhase::Listening => {
                let seconds = listening.elapsed.as_secs();
                let tooltip = format!(
                    "Stop Voice Input · {}{}:{:02}",
                    listening
                        .language
                        .as_deref()
                        .map(|language| format!("{} · ", speech::languages::name(language)))
                        .unwrap_or_default(),
                    seconds / 60,
                    seconds % 60
                );
                // A compact soft-red pill with live level bars and a stop square
                // (`design/dictation-2`, topic 2 A).
                let error = cx.theme().status().error;
                let level = listening.level.clamp(0.0, 1.0);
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
        }
    }

    /// t3code's notice over the mic (`ComposerSpeechNotice`): "Cleaning up…" with Skip, or a
    /// failure's label with its one action (topics 12 A, 14 B and 15 C).
    fn render_capsule(
        &self,
        phase: &DictationPhase,
        can_retry: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let colors = cx.theme().colors();
        let (selector, label, tooltip, color, actions): (
            &'static str,
            SharedString,
            Option<SharedString>,
            Color,
            Vec<AnyElement>,
        ) = match phase {
            DictationPhase::CleaningUp => (
                "dictation-cleaning-capsule",
                "Cleaning up…".into(),
                None,
                Color::Muted,
                vec![capsule_button("dictation-skip", "Skip", |_, _, cx| {
                    DictationSession::skip(cx)
                })],
            ),
            DictationPhase::Error { code, message } => {
                let action = match code.action() {
                    ErrorAction::Retry if !can_retry => ErrorAction::RecordAgain,
                    // The mic itself records again; this hears what it had.
                    ErrorAction::RecordAgain if can_retry => ErrorAction::Retry,
                    action => action,
                };
                let actions = match action {
                    ErrorAction::RecordAgain => vec![capsule_button(
                        "dictation-record-again",
                        "Record Again",
                        cx.listener(|this, _, _, cx| this.click_dictation(cx)),
                    )],
                    ErrorAction::Retry => vec![capsule_button(
                        "dictation-retry",
                        "Retry",
                        cx.listener(|this, _, _, cx| this.retry_dictation(cx)),
                    )],
                    ErrorAction::Settings => vec![capsule_button(
                        "dictation-settings",
                        "Settings",
                        |_, window, cx| open_dictation_settings(window, cx),
                    )],
                    ErrorAction::None => Vec::new(),
                };
                let color = if action == ErrorAction::None {
                    Color::Muted
                } else {
                    Color::Error
                };
                (
                    "dictation-error",
                    code.label().into(),
                    Some(message.clone()),
                    color,
                    actions,
                )
            }
            DictationPhase::CleanupFailed { message } => (
                "dictation-cleanup-failed",
                "Clean-up failed · kept as heard".into(),
                Some(message.clone()),
                Color::Warning,
                vec![
                    capsule_button("dictation-cleanup-retry", "Retry", |_, _, cx| {
                        DictationSession::retry_cleanup(cx)
                    }),
                    capsule_button("dictation-cleanup-settings", "Settings", |_, window, cx| {
                        open_dictation_settings(window, cx)
                    }),
                ],
            ),
            _ => return None,
        };
        let dismissible = !matches!(phase, DictationPhase::CleaningUp);
        Some(
            h_flex()
                .id(selector)
                .debug_selector(move || selector.into())
                .absolute()
                .bottom(super::send_button::SEND_BUTTON_SIZE + px(6.))
                .right_0()
                .gap_1()
                .py_0p5()
                .pl_2()
                .pr_1()
                .rounded_full()
                .border_1()
                .border_color(colors.border)
                .bg(colors.elevated_surface_background)
                .shadow_md()
                .whitespace_nowrap()
                .when_some(tooltip, |capsule, tooltip| {
                    capsule.tooltip(Tooltip::text(tooltip))
                })
                .child(Label::new(label).size(LabelSize::Small).color(color))
                .children(actions)
                .when(dismissible, |capsule| {
                    capsule.child(
                        IconButton::new("dismiss-dictation-capsule", IconName::Close)
                            .icon_size(IconSize::XSmall)
                            .tooltip(Tooltip::text("Dismiss"))
                            // Not a listener: dismissing updates this view.
                            .on_click(|_, _, cx| {
                                DictationSession::cancel(cx);
                            }),
                    )
                })
                .into_any_element(),
        )
    }
}

/// The line round the microphone, here and in the phone's composer.
pub(super) fn mic_outline(cx: &App) -> Hsla {
    cx.theme().colors().text.opacity(0.2)
}

/// What the listening pill shows, read from the session before drawing.
struct Listening {
    level: f32,
    elapsed: std::time::Duration,
    language: Option<String>,
}

fn capsule_button(
    id: &'static str,
    label: &'static str,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .debug_selector(move || id.into())
        .child(
            Button::new(id, label)
                .label_size(LabelSize::Small)
                .style(ButtonStyle::Subtle)
                .on_click(on_click),
        )
        .into_any_element()
}

/// Opens Settings › Dictation, as the capsules' Settings does.
fn open_dictation_settings(window: &mut Window, cx: &mut App) {
    window.dispatch_action(Box::new(crate::OpenDictationSettings), cx);
}
