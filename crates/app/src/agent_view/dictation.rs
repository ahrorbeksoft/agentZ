//! Dictating into the composer: the session with the helper (`crate::dictation`, whose
//! recognition is Dictator's), the words put at the cursor as they're heard and replaced by the
//! final ones, and a minimal control until dictation's design round: one mic button before
//! Send that starts and stops (t3code's place for it, `ComposerSpeechButton.tsx`), and a
//! failure as a plain notice beside it. ⌘⇧D, t3code's composer shortcut, starts or stops;
//! Escape cancels; Send stops, then sends once the words are in (t3code's
//! `submitAfterDictation`).
//!
//! [`Dictation`] keeps what a richer UI needs: the phase, when listening began, the level a
//! few times a second, the latest words heard with when, and the detected language; and
//! [`AgentView::start_dictation`], [`AgentView::finish_dictation`] and
//! [`AgentView::cancel_dictation`] drive it.

use std::time::{Duration, Instant};

use futures::StreamExt as _;
use gpui::{AnyElement, App, Context, Focusable, Global, KeyBinding, Task, Window};
use ui::{SpinnerLabel, Tooltip, prelude::*};

use crate::dictation::insertion::{DraftChanged, Placement};
use crate::dictation::{
    self, ErrorCode, HelperEvent, HelperInput, ListenOptions, MicrophoneClaim, Support,
};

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

/// Where a dictation is.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) enum DictationPhase {
    #[default]
    Idle,
    /// Getting the microphone and the recognizers ready; `downloading` while a language's
    /// model downloads, which only its first use needs.
    Preparing { downloading: bool },
    /// The microphone is on.
    Listening,
    /// Stopped; the final words are coming.
    Finishing,
    Error {
        code: ErrorCode,
        message: SharedString,
    },
}

/// The words heard so far.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Heard {
    /// Those decided.
    pub committed: String,
    /// Those still being heard, which may change.
    pub tentative: String,
    /// Whether these are the dictation's final words.
    pub is_final: bool,
    /// When they came, after listening began.
    pub at: Duration,
}

impl Heard {
    pub fn text(&self) -> String {
        HelperEvent::transcript(&self.committed, &self.tentative)
    }
}

/// One composer's dictation.
#[derive(Default)]
pub(super) struct Dictation {
    phase: DictationPhase,
    session: Option<Session>,
    /// When the microphone came on.
    listening_since: Option<Instant>,
    /// The microphone's loudness, from 0 to 1, about ten times a second.
    pub(super) level: f32,
    heard: Option<Heard>,
    /// The language the words are in: the first candidate's until the helper's race decides.
    pub(super) language: Option<String>,
    /// Send was pressed while dictating: send once the words are in.
    send_when_done: bool,
}

impl Dictation {
    pub fn phase(&self) -> &DictationPhase {
        &self.phase
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self.phase,
            DictationPhase::Preparing { .. }
                | DictationPhase::Listening
                | DictationPhase::Finishing
        )
    }

    fn elapsed(&self) -> Duration {
        self.listening_since
            .map_or(Duration::ZERO, |since| since.elapsed())
    }
}

struct Session {
    input: HelperInput,
    placement: Placement,
    _claim: MicrophoneClaim,
    _events: Task<()>,
}

/// The language the last dictation was in, which the next one tries first, as Dictator does.
pub(super) struct LastLanguage(pub(super) String);

impl Global for LastLanguage {}

impl AgentView {
    fn dictation_available(&self, cx: &App) -> bool {
        dictation::support(cx) == Support::Available && !self.is_archived
    }

    pub(super) fn toggle_dictation(
        &mut self,
        _: &ToggleDictation,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.dictation.phase {
            DictationPhase::Idle | DictationPhase::Error { .. } => self.start_dictation(cx),
            DictationPhase::Listening => self.finish_dictation(cx),
            DictationPhase::Preparing { .. } | DictationPhase::Finishing => {}
        }
    }

    /// Starts listening, putting the words at the composer's cursor, in place of its
    /// selection.
    pub(super) fn start_dictation(&mut self, cx: &mut Context<Self>) {
        if self.dictation.is_active() || !self.dictation_available(cx) {
            return;
        }
        let Some(helper) = dictation::helper(cx) else {
            return;
        };
        let Some(claim) = MicrophoneClaim::take() else {
            self.fail_dictation(
                ErrorCode::AlreadyRecording,
                "Another voice recording is already active.",
                cx,
            );
            return;
        };
        let composer = self.composer.read(cx);
        let placement = Placement::new(composer.text(), composer.selection());
        let options = ListenOptions {
            last_language: cx
                .try_global::<LastLanguage>()
                .map(|language| language.0.clone()),
            words: self.dictation_words(cx),
        };
        let (sender, mut events) = futures::channel::mpsc::unbounded();
        let executor = cx.background_executor().clone();
        let started =
            dictation::run_helper(&helper, &options.arguments(), sender, move |duration| {
                executor.timer(duration)
            });
        let (input, pump) = match started {
            Ok(started) => started,
            Err(error) => {
                log::error!("couldn't start dictating: {error:#}");
                self.fail_dictation(
                    ErrorCode::StartFailed,
                    "Could not start voice recording.",
                    cx,
                );
                return;
            }
        };
        cx.background_spawn(pump).detach();
        let events = cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                if this
                    .update(cx, |this, cx| this.dictation_event(event, cx))
                    .is_err()
                {
                    return;
                }
            }
        });
        self.dictation = Dictation {
            phase: DictationPhase::Preparing { downloading: false },
            session: Some(Session {
                input,
                placement,
                _claim: claim,
                _events: events,
            }),
            ..Dictation::default()
        };
        cx.notify();
    }

    /// Words the recognizer should expect: the project's name.
    fn dictation_words(&self, cx: &App) -> Vec<String> {
        let store = self.store.read(cx);
        store
            .thread(self.thread_id)
            .and_then(|thread| store.project(thread.project_id))
            .map(|project| vec![project.name().to_string()])
            .unwrap_or_default()
    }

    fn dictation_event(&mut self, event: HelperEvent, cx: &mut Context<Self>) {
        if self.dictation.session.is_none() {
            return;
        }
        match event {
            HelperEvent::Locales { .. } => {}
            HelperEvent::Downloading { .. } => {
                self.dictation.phase = DictationPhase::Preparing { downloading: true };
            }
            HelperEvent::Recording { locale } => {
                self.dictation.language = Some(locale);
                self.dictation.listening_since = Some(Instant::now());
                // Stopped while it was starting: the helper has stopped already.
                if self.dictation.phase != DictationPhase::Finishing {
                    self.dictation.phase = DictationPhase::Listening;
                }
            }
            HelperEvent::Level { level } => self.dictation.level = level,
            HelperEvent::Text {
                committed,
                tentative,
                language,
            } => {
                if language.is_some() {
                    self.dictation.language = language;
                }
                self.hear(committed, tentative, false, cx);
            }
            HelperEvent::Done { text, language } => {
                if let Some(language) = &language {
                    cx.set_global(LastLanguage(language.clone()));
                }
                if language.is_some() {
                    self.dictation.language = language;
                }
                if self.hear(text, String::new(), true, cx) {
                    let send = self.dictation.send_when_done;
                    self.end_dictation(DictationPhase::Idle, cx);
                    if send {
                        self.send_message(cx);
                    }
                }
            }
            HelperEvent::Error { code, message } => {
                self.restore_dictated(cx);
                self.fail_dictation(code, message, cx);
            }
        }
        cx.notify();
    }

    /// Notes the words heard and shows them where the dictation's words go, in place of those
    /// shown before; false when the user edited them, which stops the dictation.
    fn hear(
        &mut self,
        committed: String,
        tentative: String,
        is_final: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let heard = Heard {
            committed,
            tentative,
            is_final,
            at: self.dictation.elapsed(),
        };
        let transcript = heard.text();
        let language = self.dictation.language.clone().unwrap_or_default();
        self.dictation.heard = Some(heard);
        let Some(session) = &mut self.dictation.session else {
            return false;
        };
        let current = self.composer.read(cx).text().to_string();
        match session.placement.show(&current, &transcript, &language) {
            Ok(Some(edit)) => {
                let range = self.composer.update(cx, |composer, cx| {
                    composer.replace_text(edit.range.clone(), &edit.text, cx)
                });
                let after = self.composer.read(cx).text().to_string();
                session.placement.applied(&after, range.start, &edit);
                true
            }
            Ok(None) => true,
            Err(DraftChanged) => {
                self.fail_dictation(
                    ErrorCode::DraftChanged,
                    "The draft changed while voice input was running. The rest of the transcript was not added.",
                    cx,
                );
                false
            }
        }
    }

    /// Takes the words shown so far back out, as nothing was dictated.
    fn restore_dictated(&mut self, cx: &mut Context<Self>) {
        let Some(session) = &mut self.dictation.session else {
            return;
        };
        let current = self.composer.read(cx).text().to_string();
        if let Ok(Some(edit)) = session.placement.restore(&current) {
            self.composer.update(cx, |composer, cx| {
                composer.replace_text(edit.range, &edit.text, cx);
            });
        }
    }

    /// Stops listening; the final words come in place of those shown. Stopped while it's
    /// starting, it ends as soon as the microphone is on.
    pub(super) fn finish_dictation(&mut self, cx: &mut Context<Self>) {
        if !matches!(
            self.dictation.phase,
            DictationPhase::Listening | DictationPhase::Preparing { .. }
        ) {
            return;
        }
        if let Some(write) = self
            .dictation
            .session
            .as_mut()
            .and_then(|session| session.input.send("stop"))
        {
            cx.background_spawn(write).detach();
        }
        self.dictation.phase = DictationPhase::Finishing;
        cx.notify();
    }

    /// Stops dictating and takes its words back out, or dismisses its error. False when there
    /// was neither, so Escape goes on to what it does otherwise.
    pub(super) fn cancel_dictation(&mut self, cx: &mut Context<Self>) -> bool {
        match self.dictation.phase {
            DictationPhase::Idle => return false,
            DictationPhase::Error { .. } => self.dictation.phase = DictationPhase::Idle,
            DictationPhase::Preparing { .. }
            | DictationPhase::Listening
            | DictationPhase::Finishing => {
                self.restore_dictated(cx);
                self.end_dictation(DictationPhase::Idle, cx);
            }
        }
        cx.notify();
        true
    }

    /// Send while dictating: stop, then send once the words are in. True when the dictation
    /// took it.
    pub(super) fn send_after_dictation(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.dictation.is_active() {
            return false;
        }
        self.dictation.send_when_done = true;
        self.finish_dictation(cx);
        true
    }

    fn fail_dictation(
        &mut self,
        code: ErrorCode,
        message: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let message = message.into();
        log::info!("dictation failed ({code:?}): {message}");
        self.end_dictation(DictationPhase::Error { code, message }, cx);
        cx.notify();
    }

    /// Lets go of the helper, which ends once its input closes, and of the microphone.
    fn end_dictation(&mut self, phase: DictationPhase, cx: &mut Context<Self>) {
        if let Some(mut session) = self.dictation.session.take()
            && let Some(cancel) = session.input.send("cancel")
        {
            cx.background_spawn(cancel).detach();
        }
        self.dictation = Dictation {
            phase,
            ..Dictation::default()
        };
    }

    /// The mic button for the composer's footer, before Send, with a failure's notice beside
    /// it; nothing where this Mac can't dictate.
    pub(super) fn render_dictation_control(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dictation = &self.dictation;
        if !self.dictation_available(cx) && dictation.phase == DictationPhase::Idle {
            return None;
        }
        let focus = self.composer.focus_handle(cx);
        let button = match dictation.phase() {
            DictationPhase::Idle | DictationPhase::Error { .. } => {
                IconButton::new("dictation", IconName::Mic)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .tooltip(move |_, cx| {
                        Tooltip::for_action_in("Start Voice Input", &ToggleDictation, &focus, cx)
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.start_dictation(cx)))
                    .into_any_element()
            }
            DictationPhase::Preparing { downloading } => {
                let status = if *downloading {
                    "Downloading the speech model…"
                } else {
                    "Starting voice input…"
                };
                div()
                    .id("dictation")
                    .debug_selector(|| "dictation-preparing".into())
                    .px_1()
                    .child(
                        SpinnerLabel::new()
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .tooltip(Tooltip::text(status))
                    .into_any_element()
            }
            DictationPhase::Listening => {
                let seconds = dictation.elapsed().as_secs();
                let tooltip = format!(
                    "Stop Voice Input · {}{}:{:02}",
                    dictation
                        .language
                        .as_ref()
                        .map(|language| format!("{language} · "))
                        .unwrap_or_default(),
                    seconds / 60,
                    seconds % 60
                );
                // The button's ground follows the microphone's level, as a meter.
                div()
                    .debug_selector(|| "dictation-listening".into())
                    .rounded_sm()
                    .bg(cx
                        .theme()
                        .status()
                        .error
                        .opacity(0.08 + dictation.level * 0.32))
                    .child(
                        IconButton::new("dictation", IconName::Mic)
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Error)
                            .tooltip(move |_, cx| {
                                Tooltip::for_action_in(
                                    tooltip.clone(),
                                    &ToggleDictation,
                                    &focus,
                                    cx,
                                )
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.finish_dictation(cx))),
                    )
                    .into_any_element()
            }
            DictationPhase::Finishing => div()
                .id("dictation")
                .debug_selector(|| "dictation-finishing".into())
                .px_1()
                .child(
                    SpinnerLabel::new()
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .tooltip(Tooltip::text("Transcribing…"))
                .into_any_element(),
        };
        let notice = match dictation.phase() {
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
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cancel_dictation(cx);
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
