//! The app-wide dictation session. One session owns the microphone whichever composer started
//! it, so it keeps listening when the user opens another thread; the composer it started in is
//! only its target, not its owner. t3code keeps the same separation (`voiceInputSession`): the
//! busy target owns the shortcut until the dictation ends.
//!
//! The recorder's audio goes to the recognizer on a background task, never through the UI
//! thread, and only the words heard come back here. Once they're final, clean-up
//! (`design/dictation-2`, topics 12, 13 and 15) has a CLI tidy them: they stay dimmed in the
//! composer meanwhile, and the cleaned words take their place as one undo step. The
//! vocabulary as it was when the dictation started spells the user's terms in the words heard
//! and in the cleaned ones.

mod handover;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::StreamExt as _;
use gpui::{App, AppContext as _, Context, Entity, Global, SharedString, Task, WeakEntity};
use text_input::TextInput;
use web_time::Instant;

use crate::agent_view::AgentView;
use crate::app_settings::{AppSettingsStore, DictationFinish, DictationShortcutMode};
use crate::dictation::cleanup;
use crate::dictation::insertion::{DraftChanged, Placement};
use crate::dictation::models::{self, DictationModels, Recognition, Recognizer};
use crate::dictation::vocabulary::Vocabulary;
use crate::dictation::{self, ErrorCode, MicrophoneClaim, Recording, SourceEvent};
use crate::machines::ThreadKey;
use crate::sound::{self, Sound};

pub(crate) use handover::NewPlace;

/// As t3code's `HOLD_THRESHOLD_MS`: letting the shortcut go before this leaves voice input on
/// in Auto mode; after it, letting go finishes.
pub(crate) const SHORTCUT_HOLD: Duration = Duration::from_millis(300);

/// How long "No speech heard" shows before it clears itself (topic 14 B).
const NO_SPEECH_SHOWN: Duration = Duration::from_millis(2500);

/// As many bars as the away pill's waveform has.
pub(crate) const LEVEL_HISTORY: usize = 24;

/// Where a dictation is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum DictationPhase {
    #[default]
    Idle,
    /// Getting the microphone ready.
    Preparing,
    /// The microphone is on.
    Listening,
    /// Stopped; the final words are coming.
    Finishing,
    /// The final words are in, dimmed, while a CLI cleans them up.
    CleaningUp,
    Error {
        code: ErrorCode,
        message: SharedString,
    },
    /// Clean-up failed; the words stay as heard.
    CleanupFailed { message: SharedString },
}

/// What reaches the session from a dictation: the recorder's events but its audio, and the
/// recognizer's words.
enum SessionEvent {
    Source(SourceEvent),
    Speech(speech::Update),
}

/// What a composer prepared for starting dictation, read before the session's entity update so
/// the view isn't read again while its own action is running.
pub(crate) struct ThreadDictationStart {
    pub(crate) key: ThreadKey,
    /// The view's composer, which the words go into. The session edits it directly, never
    /// through the view, as it's often called from inside the view's own update.
    pub(crate) composer: Entity<TextInput>,
    pub(crate) placement: Placement,
}

/// The composer the words belong to. The view is weak here; the active session holds it
/// strongly, so an error doesn't keep a closed thread's view alive.
#[derive(Clone)]
struct ThreadDictationTarget {
    key: ThreadKey,
    view: WeakEntity<AgentView>,
    composer: WeakEntity<TextInput>,
}

/// The shortcut's first key-down, held until one of its keys comes up. Keeping it in the
/// session rather than the composer is what makes key repeats indistinguishable from a second
/// press: a second press is impossible until the first has come up and cleared this.
struct ShortcutHold {
    started: Instant,
    /// The press finished the dictation, so letting go does nothing.
    finished: bool,
}

/// What a dictation heard, kept as it goes in case it fails: Retry hears it again (topic
/// 14 B).
#[derive(Default)]
struct Audio {
    samples: Vec<f32>,
    languages: Vec<String>,
}

struct ActiveDictation {
    /// `None` when the audio is a kept one, heard again.
    recording: Option<Recording>,
    placement: Placement,
    /// Keeps the composer's view alive while the microphone is on, even if the user leaves
    /// the thread. The shell also keeps it open, so returning to the thread returns to the
    /// same composer rather than a copy of the draft.
    _view: Entity<AgentView>,
    _claim: Option<MicrophoneClaim>,
    _events: Task<()>,
    /// Hands the audio to the recognizer, which it keeps until it's dropped.
    _recognition: Task<()>,
    capture: Arc<Mutex<Audio>>,
    vocabulary: Arc<Vocabulary>,
    /// Send was pressed: the message goes once the final words are in.
    send: bool,
}

/// The final words, while a CLI cleans them up or after it failed to.
struct Cleanup {
    view: Entity<AgentView>,
    composer: Entity<TextInput>,
    placement: Placement,
    heard: String,
    language: String,
    vocabulary: Arc<Vocabulary>,
    /// Send once the words are in.
    send: bool,
    task: Option<Task<()>>,
}

/// The one dictation in the app.
pub struct DictationSession {
    phase: DictationPhase,
    target: Option<ThreadDictationTarget>,
    active: Option<ActiveDictation>,
    /// When the microphone came on.
    listening_since: Option<Instant>,
    /// The microphone's loudness, from 0 to 1, about ten times a second.
    level: f32,
    /// Recent loudness, oldest first, for the away pill's waveform.
    levels: Vec<f32>,
    /// The language the words are in, as the recognizer last said.
    language: Option<String>,
    shortcut_hold: Option<ShortcutHold>,
    /// The audio of the dictation whose transcription failed.
    kept: Option<Audio>,
    cleanup: Option<Cleanup>,
    /// Clears "No speech heard".
    clear_error: Option<Task<()>>,
}

struct GlobalDictationSession(Entity<DictationSession>);

impl Global for GlobalDictationSession {}

/// Makes the app's one session. The composer's module owns dictation's key bindings, but the
/// session itself is app-wide.
pub fn init(cx: &mut App) {
    if cx.try_global::<GlobalDictationSession>().is_some() {
        return;
    }
    let session = cx.new(|_| DictationSession {
        phase: DictationPhase::Idle,
        target: None,
        active: None,
        listening_since: None,
        level: 0.,
        levels: Vec::new(),
        language: None,
        shortcut_hold: None,
        kept: None,
        cleanup: None,
        clear_error: None,
    });
    cx.set_global(GlobalDictationSession(session));
}

impl DictationSession {
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalDictationSession>().0.clone()
    }

    pub fn phase(&self) -> &DictationPhase {
        &self.phase
    }

    /// Whether the microphone is on or its words are still coming.
    pub fn is_active(&self) -> bool {
        matches!(
            self.phase,
            DictationPhase::Preparing | DictationPhase::Listening | DictationPhase::Finishing
        )
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    pub(crate) fn levels(&self) -> &[f32] {
        &self.levels
    }

    pub fn language(&self) -> Option<&str> {
        self.language.as_deref()
    }

    pub fn elapsed(&self) -> Duration {
        self.listening_since
            .map_or(Duration::ZERO, |since| since.elapsed())
    }

    pub fn target_key(&self) -> Option<ThreadKey> {
        self.target.as_ref().map(|target| target.key)
    }

    /// Whether this dictation belongs to `key`, used by its composer and by the shell, which
    /// keeps that thread's view open while the microphone is on.
    pub fn is_target(&self, key: ThreadKey) -> bool {
        self.target_key() == Some(key)
    }

    /// Whether the shortcut's keys are still down since the press that started the dictation.
    pub fn is_shortcut_held(&self) -> bool {
        self.shortcut_hold
            .as_ref()
            .is_some_and(|hold| !hold.finished)
    }

    /// Whether the failed dictation's audio is kept to be heard again.
    pub fn can_retry(&self) -> bool {
        self.kept.is_some()
    }

    /// Starts in `view`'s composer when nothing is dictating, as the mic does.
    pub(crate) fn start_thread_dictation(
        view: Entity<AgentView>,
        start: ThreadDictationStart,
        cx: &mut App,
    ) {
        Self::global(cx).update(cx, |session, cx| {
            if !session.is_active() {
                session.start(view, start, None, cx);
            }
        });
    }

    /// The shortcut went down. The first key-down starts or finishes and is remembered; a
    /// repeated key-down while the first is still held does nothing. What letting go does is
    /// the mode's ([`Self::release_thread_shortcut`]).
    pub(crate) fn press_thread_shortcut(
        view: Entity<AgentView>,
        start: ThreadDictationStart,
        cx: &mut App,
    ) {
        Self::global(cx).update(cx, |session, cx| {
            if session.shortcut_hold.is_some() {
                return;
            }
            if session.is_active() {
                session.finish_active(cx);
                session.shortcut_hold = Some(ShortcutHold {
                    started: cx.background_executor().now(),
                    finished: true,
                });
                return;
            }
            session.start(view, start, None, cx);
            if session.active.is_some() {
                session.shortcut_hold = Some(ShortcutHold {
                    started: cx.background_executor().now(),
                    finished: false,
                });
            }
        });
    }

    /// One of the shortcut's keys came up. In Auto, under 300 ms it was a tap, which leaves
    /// voice input on, and past it, it was held to talk and finishes now; in Hold it always
    /// finishes; in Toggle it never does.
    pub(crate) fn release_thread_shortcut(cx: &mut App) {
        let mode = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .dictation
            .shortcut_mode;
        Self::global(cx).update(cx, |session, cx| {
            let Some(hold) = session.shortcut_hold.take() else {
                return;
            };
            cx.notify();
            if hold.finished {
                return;
            }
            let finishes = match mode {
                DictationShortcutMode::Auto => {
                    let now = cx.background_executor().now();
                    now.duration_since(hold.started) >= SHORTCUT_HOLD
                }
                DictationShortcutMode::Hold => true,
                DictationShortcutMode::Toggle => false,
            };
            if finishes {
                session.finish_active(cx);
            }
        });
    }

    /// Hears a failed dictation's audio again, into `view`'s composer at its cursor.
    pub(crate) fn retry(view: Entity<AgentView>, start: ThreadDictationStart, cx: &mut App) {
        Self::global(cx).update(cx, |session, cx| {
            // Its language is being downloaded again, as after a model tinyasr rejected: the
            // audio waits, and the notice keeps its Retry.
            if session.can_retry() && models::recognizer(cx).is_none() {
                if let DictationPhase::Error { message, .. } = &mut session.phase {
                    *message = if models::is_downloading(cx) {
                        "The language is still downloading. Try again once it's here.".into()
                    } else {
                        "The language isn't on this device. Get it in Settings › Dictation.".into()
                    };
                }
                cx.notify();
                return;
            }
            let Some(kept) = session.kept.take() else {
                return;
            };
            session.start(view, start, Some(kept), cx);
        });
    }

    fn set_target(&mut self, start: &ThreadDictationStart, view: &Entity<AgentView>) {
        self.target = Some(ThreadDictationTarget {
            key: start.key,
            view: view.downgrade(),
            composer: start.composer.downgrade(),
        });
    }

    /// Starts listening into `view`'s composer, at its cursor and in place of its selection;
    /// with `kept`, hears that audio rather than the microphone.
    fn start(
        &mut self,
        view: Entity<AgentView>,
        start: ThreadDictationStart,
        kept: Option<Audio>,
        cx: &mut Context<Self>,
    ) {
        if self.active.is_some() {
            // The caller that sees a busy session finishes it instead; reaching this guard
            // must never end the recording already under way.
            log::info!("ignored a second dictation while one was already active");
            return;
        }
        // A new dictation keeps the last one's words as heard.
        self.skip_cleanup(false, cx);
        self.set_target(&start, &view);
        let Some(recognizer) = models::recognizer(cx) else {
            self.fail(
                ErrorCode::ModelMissing,
                "Pick a language in Settings › Dictation.",
                cx,
            );
            return;
        };
        let (sender, source_events) = futures::channel::mpsc::unbounded();
        let mut claim = None;
        let is_retry = kept.is_some();
        let recording = match kept {
            Some(kept) => {
                for event in [
                    SourceEvent::Languages(kept.languages),
                    SourceEvent::Audio(kept.samples),
                    SourceEvent::Stopped,
                ] {
                    sender.unbounded_send(event).ok();
                }
                None
            }
            None => {
                let Some(taken) = MicrophoneClaim::take() else {
                    self.fail(
                        ErrorCode::AlreadyRecording,
                        "Another voice recording is already active.",
                        cx,
                    );
                    return;
                };
                claim = Some(taken);
                let microphone = AppSettingsStore::global(cx)
                    .read(cx)
                    .settings()
                    .dictation
                    .microphone
                    .clone();
                match dictation::record(microphone, sender, cx) {
                    Ok(recording) => Some(recording),
                    Err(error) => {
                        log::error!("couldn't start dictating: {error:#}");
                        self.fail(
                            ErrorCode::StartFailed,
                            "Could not start voice recording.",
                            cx,
                        );
                        return;
                    }
                }
            }
        };
        let capture = Arc::new(Mutex::new(Audio::default()));
        let vocabulary = Arc::new(Vocabulary::new(
            &AppSettingsStore::global(cx)
                .read(cx)
                .settings()
                .dictation
                .vocabulary,
        ));
        let (session_events, mut events) = futures::channel::mpsc::unbounded();
        let recognition = cx.background_spawn(recognize(
            recognizer,
            source_events,
            session_events,
            capture.clone(),
        ));
        let events = cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                if this
                    .update(cx, |this, cx| match event {
                        SessionEvent::Source(event) => this.source_event(event, cx),
                        SessionEvent::Speech(update) => this.speech_update(update, cx),
                    })
                    .is_err()
                {
                    return;
                }
            }
        });
        DictationModels::dictation_started(cx);
        self.phase = if is_retry {
            DictationPhase::Finishing
        } else {
            DictationPhase::Preparing
        };
        self.active = Some(ActiveDictation {
            recording,
            placement: start.placement,
            _view: view,
            _claim: claim,
            _events: events,
            _recognition: recognition,
            capture,
            vocabulary,
            send: false,
        });
        self.kept = None;
        self.clear_error = None;
        self.listening_since = None;
        self.level = 0.;
        self.levels.clear();
        self.language = None;
        cx.notify();
    }

    fn source_event(&mut self, event: SourceEvent, cx: &mut Context<Self>) {
        if self.active.is_none() {
            return;
        }
        match event {
            SourceEvent::Recording => {
                self.listening_since = Some(Instant::now());
                // Stopped while it was starting: the recorder has stopped already.
                if self.phase != DictationPhase::Finishing {
                    self.phase = DictationPhase::Listening;
                    sound::play_dictation_cue(Sound::DictationStart, cx);
                }
            }
            SourceEvent::Level(level) => {
                self.level = level;
                self.levels.push(level);
                if self.levels.len() > LEVEL_HISTORY {
                    self.levels.remove(0);
                }
            }
            // Stopped before the microphone was on, the Mac's helper ends without a word
            // (`Listen.swift`'s `Stop`).
            SourceEvent::Error {
                code: ErrorCode::StartFailed,
                ..
            } if self.phase == DictationPhase::Finishing && self.listening_since.is_none() => {
                self.heard_nothing(cx);
            }
            SourceEvent::Error { code, message } => {
                self.restore_dictated(cx);
                dictation::note_permission_error(code, cx);
                // The microphone went in the middle: what it heard is still good.
                let kept = matches!(code, ErrorCode::MicrophoneFailed | ErrorCode::StartFailed)
                    .then(|| self.take_audio())
                    .flatten();
                self.fail(code, message, cx);
                self.kept = kept;
            }
            // The recognition task takes these.
            SourceEvent::Languages(_) | SourceEvent::Audio(_) | SourceEvent::Stopped => {}
        }
        cx.notify();
    }

    fn speech_update(&mut self, update: speech::Update, cx: &mut Context<Self>) {
        let Some(vocabulary) = self.active.as_ref().map(|active| active.vocabulary.clone()) else {
            return;
        };
        match update {
            speech::Update::Text {
                committed,
                tentative,
                language,
            } => {
                // Empty until it hears words.
                if !language.is_empty() {
                    self.language = Some(language);
                }
                let (committed, tentative) = vocabulary.apply_parts(&committed, &tentative);
                self.hear(&committed, &tentative, cx);
            }
            speech::Update::Done { text, .. } if text.trim().is_empty() => self.heard_nothing(cx),
            speech::Update::Done { text, language } => {
                self.language = Some(language.clone());
                let text = vocabulary.apply(&text);
                if self.hear(&text, "", cx) {
                    sound::play_dictation_cue(Sound::DictationStop, cx);
                    self.finished(text, language, cx);
                }
            }
            speech::Update::Failed(message) => {
                self.restore_dictated(cx);
                // A model tinyasr rejected was deleted, to be downloaded again.
                if let Some(models) = DictationModels::global(cx) {
                    models.update(cx, |models, cx| models.look(cx));
                }
                let kept = self.take_audio();
                self.fail(ErrorCode::Failed, message, cx);
                self.kept = kept;
            }
        }
        cx.notify();
    }

    /// What the running dictation heard so far, for Retry; `None` when it heard nothing.
    fn take_audio(&mut self) -> Option<Audio> {
        let active = self.active.as_ref()?;
        let audio = std::mem::take(&mut *active.capture.lock().ok()?);
        (!audio.samples.is_empty()).then_some(audio)
    }

    /// The dictation ended with no words: those it guessed come out again. Where Send was
    /// pressed, what was typed still goes, and an empty composer sends nothing.
    fn heard_nothing(&mut self, cx: &mut Context<Self>) {
        let send = self.active.as_ref().is_some_and(|active| active.send);
        let view = self.target_view();
        self.restore_dictated(cx);
        self.fail(ErrorCode::NoSpeech, "No speech was heard.", cx);
        if send && let Some(view) = view {
            view.update(cx, |view, cx| view.send_message(cx));
        }
    }

    /// The final words are in: they're cleaned up when clean-up is on and there are enough of
    /// them, and sent when Send was pressed or the settings say so.
    fn finished(&mut self, text: String, language: String, cx: &mut Context<Self>) {
        let finish = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .dictation
            .finish;
        let view = self.target_view();
        let composer = self.target_composer();
        let Some((placement, vocabulary, send)) = self.active.as_ref().map(|active| {
            (
                active.placement.clone(),
                active.vocabulary.clone(),
                active.send || finish == DictationFinish::Send,
            )
        }) else {
            return;
        };
        self.end(DictationPhase::Idle, cx);
        let (Some(view), Some(composer)) = (view, composer) else {
            return;
        };
        if cleanup::is_on(cx) && cleanup::worth_cleaning(&text) {
            self.cleanup = Some(Cleanup {
                view,
                composer,
                placement,
                heard: text,
                language,
                vocabulary,
                send,
                task: None,
            });
            self.clean_up(cx);
        } else if send {
            view.update(cx, |view, cx| view.send_message(cx));
        }
    }

    /// Has the CLI clean up the words in [`Self::cleanup`], dimmed meanwhile.
    fn clean_up(&mut self, cx: &mut Context<Self>) {
        let thread_machine = self.target_key().map(|key| key.machine);
        let Some(cleanup) = self.cleanup.as_mut() else {
            return;
        };
        let current = cleanup.composer.read(cx).text().to_string();
        let words = cleanup.placement.words(&current).ok();
        if let Some(words) = &words {
            cleanup.composer.update(cx, |composer, cx| {
                composer.set_dimmed_range(Some(words.clone()), cx)
            });
        }
        if words.is_none() {
            // The words were edited already: they stay as they are.
            self.cleanup = None;
            self.phase = DictationPhase::Idle;
            cx.notify();
            return;
        }
        let settings = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .dictation
            .cleanup
            .clone();
        let machine = cleanup::machine(&settings, thread_machine);
        let request = cleanup::clean(
            cleanup.heard.clone(),
            &settings,
            cleanup.vocabulary.hints.clone(),
            machine,
            cx,
        );
        cleanup.task = Some(cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| this.cleaned(result, cx)).ok();
        }));
        self.phase = DictationPhase::CleaningUp;
        cx.notify();
    }

    fn cleaned(&mut self, result: anyhow::Result<cleanup::Cleaned>, cx: &mut Context<Self>) {
        let Some(mut cleanup) = self.cleanup.take() else {
            return;
        };
        cleanup.task = None;
        let send = cleanup.send;
        let view = cleanup.view.clone();
        let composer = cleanup.composer.clone();
        composer.update(cx, |composer, cx| composer.set_dimmed_range(None, cx));
        match result {
            Ok(cleaned) => {
                log::info!("cleaned up a dictation in {} ms", cleaned.took.as_millis());
                let current = composer.read(cx).text().to_string();
                let text = cleanup.vocabulary.apply(&cleaned.text);
                match cleanup
                    .placement
                    .show_parts(&current, &text, "", &cleanup.language)
                {
                    Ok(shown) => {
                        if let Some(edit) = shown.edit {
                            composer.update(cx, |composer, cx| {
                                composer.replace_text_as_own_edit(edit.range, &edit.text, cx)
                            });
                        }
                    }
                    Err(DraftChanged) => {
                        log::info!("the dictated words were edited before clean-up answered");
                    }
                }
                self.phase = DictationPhase::Idle;
            }
            Err(error) => {
                log::info!("clean-up failed: {error:#}");
                if send {
                    self.phase = DictationPhase::Idle;
                } else {
                    self.phase = DictationPhase::CleanupFailed {
                        message: format!("{error:#}").into(),
                    };
                    self.cleanup = Some(cleanup);
                }
            }
        }
        if send {
            view.update(cx, |view, cx| view.send_message(cx));
        }
        cx.notify();
    }

    /// Keeps the words as heard: Skip, which still sends them where the dictation was to be
    /// sent, or Escape or a new dictation, which don't.
    fn skip_cleanup(&mut self, send: bool, cx: &mut Context<Self>) {
        let Some(cleanup) = self.cleanup.take() else {
            return;
        };
        cleanup
            .composer
            .update(cx, |composer, cx| composer.set_dimmed_range(None, cx));
        let was_cleaning = self.phase == DictationPhase::CleaningUp;
        if matches!(
            self.phase,
            DictationPhase::CleaningUp | DictationPhase::CleanupFailed { .. }
        ) {
            self.phase = DictationPhase::Idle;
        }
        if send && was_cleaning && cleanup.send {
            // After the caller's update: the view may be the one asking.
            let view = cleanup.view;
            cx.defer(move |cx| view.update(cx, |view, cx| view.send_message(cx)));
        }
        cx.notify();
    }

    /// Skip on the "Cleaning up…" capsule.
    pub fn skip(cx: &mut App) {
        Self::global(cx).update(cx, |session, cx| session.skip_cleanup(true, cx));
    }

    /// Retry on the clean-up failure's capsule: the same words, cleaned again.
    pub fn retry_cleanup(cx: &mut App) {
        Self::global(cx).update(cx, |session, cx| session.clean_up(cx));
    }

    /// The draft of `key` was edited: a clean-up failure's capsule clears itself, and words
    /// edited while they're cleaned up stay as the user has them, unsent, as an edit does while
    /// listening. The rest of the draft can change meanwhile.
    pub fn draft_changed(key: ThreadKey, cx: &mut App) {
        let session = Self::global(cx);
        if !session.read(cx).is_target(key) {
            return;
        }
        session.update(cx, |session, cx| match session.phase {
            DictationPhase::CleanupFailed { .. } => {
                session.cleanup = None;
                session.phase = DictationPhase::Idle;
                cx.notify();
            }
            DictationPhase::CleaningUp => {
                let is_edited = session.cleanup.as_mut().is_some_and(|cleanup| {
                    let current = cleanup.composer.read(cx).text().to_string();
                    cleanup.placement.words(&current).is_err()
                });
                if is_edited {
                    session.skip_cleanup(false, cx);
                }
            }
            _ => {}
        });
    }

    /// Whether Send in `key`'s composer waits for this dictation's words
    /// ([`Self::send_after_dictation`]): there may be some to send even while the composer is
    /// still empty.
    pub fn takes_send(&self, key: ThreadKey) -> bool {
        self.is_target(key) && (self.is_active() || self.phase == DictationPhase::CleaningUp)
    }

    /// Send (or Enter) in `key`'s composer while its dictation runs stops it and sends the
    /// message once its final words are in, cleaned up when clean-up is on (the user's word of
    /// December 26, 2026; since December 16 it only stopped). True when the dictation took it.
    pub fn send_after_dictation(key: ThreadKey, cx: &mut App) -> bool {
        Self::global(cx).update(cx, |session, cx| {
            if !session.takes_send(key) {
                return false;
            }
            if let Some(active) = session.active.as_mut() {
                active.send = true;
            }
            if let Some(cleanup) = session.cleanup.as_mut() {
                cleanup.send = true;
            }
            session.finish_active(cx);
            true
        })
    }

    fn target_view(&self) -> Option<Entity<AgentView>> {
        self.target
            .as_ref()
            .and_then(|target| target.view.upgrade())
    }

    fn target_composer(&self) -> Option<Entity<TextInput>> {
        self.target
            .as_ref()
            .and_then(|target| target.composer.upgrade())
    }

    /// Shows the words heard where the dictation's words go, in place of those shown before;
    /// false when the user edited them, which stops the dictation.
    fn hear(&mut self, committed: &str, tentative: &str, cx: &mut Context<Self>) -> bool {
        let language = self.language.clone().unwrap_or_default();
        let Some(composer) = self.target_composer() else {
            self.fail(
                ErrorCode::DraftChanged,
                "The draft is no longer open. The rest of the transcript was not added.",
                cx,
            );
            return false;
        };
        let Some(active) = self.active.as_mut() else {
            return false;
        };
        let placement = &mut active.placement;
        let shown = {
            let current = composer.read(cx).text().to_string();
            match placement.show_parts(&current, committed, tentative, &language) {
                Ok(shown) => {
                    if let Some(edit) = shown.edit {
                        let volatile = shown.volatile.clone();
                        let continues = placement.has_edited();
                        let range = composer.update(cx, |composer, cx| {
                            let range = composer.replace_guess(
                                edit.range.clone(),
                                &edit.text,
                                continues,
                                cx,
                            );
                            composer.set_dimmed_range(
                                volatile.map(|volatile| {
                                    range.start + volatile.start..range.start + volatile.end
                                }),
                                cx,
                            );
                            range
                        });
                        let after = composer.read(cx).text().to_string();
                        placement.applied(&after, range.start, &edit);
                    } else {
                        composer.update(cx, |composer, cx| {
                            composer.set_dimmed_range(
                                shown.volatile.map(|volatile| {
                                    let start = placement.start();
                                    start + volatile.start..start + volatile.end
                                }),
                                cx,
                            );
                        });
                    }
                    true
                }
                Err(DraftChanged) => false,
            }
        };
        if shown {
            return true;
        }
        self.fail_as_edited(cx);
        false
    }

    fn fail_as_edited(&mut self, cx: &mut Context<Self>) {
        self.fail(
            ErrorCode::DraftChanged,
            "The draft changed while voice input was running. The rest of the transcript was not added.",
            cx,
        );
    }

    /// Takes the words shown so far back out, as nothing was dictated.
    fn restore_dictated(&mut self, cx: &mut Context<Self>) {
        let Some(composer) = self.target_composer() else {
            return;
        };
        let Some(active) = self.active.as_mut() else {
            return;
        };
        let current = composer.read(cx).text().to_string();
        if let Ok(Some(edit)) = active.placement.restore(&current) {
            let continues = active.placement.has_edited();
            composer.update(cx, |composer, cx| {
                composer.replace_guess(edit.range, &edit.text, continues, cx);
                composer.set_dimmed_range(None, cx);
            });
        }
    }

    /// Stops listening; the final words come in place of those shown.
    pub fn finish(cx: &mut App) {
        Self::global(cx).update(cx, |session, cx| session.finish_active(cx));
    }

    fn finish_active(&mut self, cx: &mut Context<Self>) {
        if !matches!(
            self.phase,
            DictationPhase::Listening | DictationPhase::Preparing
        ) {
            return;
        }
        if let Some(recording) = self
            .active
            .as_mut()
            .and_then(|active| active.recording.as_mut())
        {
            recording.stop(cx);
        }
        self.phase = DictationPhase::Finishing;
        cx.notify();
    }

    /// Stops dictating and takes its words back out, keeps words being cleaned up as heard,
    /// or dismisses an error. False when there was none of those, so Escape goes on to what
    /// it does otherwise.
    pub fn cancel(cx: &mut App) -> bool {
        Self::global(cx).update(cx, |session, cx| session.cancel_active(cx))
    }

    fn cancel_active(&mut self, cx: &mut Context<Self>) -> bool {
        match self.phase {
            DictationPhase::Idle => return false,
            DictationPhase::Error { .. } => {
                self.phase = DictationPhase::Idle;
                self.kept = None;
                self.clear_error = None;
            }
            DictationPhase::CleaningUp | DictationPhase::CleanupFailed { .. } => {
                self.skip_cleanup(false, cx);
            }
            DictationPhase::Preparing | DictationPhase::Listening | DictationPhase::Finishing => {
                self.restore_dictated(cx);
                self.end(DictationPhase::Idle, cx);
            }
        }
        cx.notify();
        true
    }

    fn fail(&mut self, code: ErrorCode, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        let message = message.into();
        log::info!("dictation failed ({code:?}): {message}");
        self.end(DictationPhase::Error { code, message }, cx);
        // "No speech heard" is quiet, and clears itself.
        if code == ErrorCode::NoSpeech {
            self.clear_error = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(NO_SPEECH_SHOWN).await;
                this.update(cx, |this, cx| {
                    if matches!(
                        this.phase,
                        DictationPhase::Error {
                            code: ErrorCode::NoSpeech,
                            ..
                        }
                    ) {
                        this.phase = DictationPhase::Idle;
                        cx.notify();
                    }
                })
                .ok();
            }));
        }
        cx.notify();
    }

    /// Lets go of the recorder, the microphone and the target view.
    fn end(&mut self, phase: DictationPhase, cx: &mut Context<Self>) {
        if let Some(mut active) = self.active.take() {
            if let Some(recording) = active.recording.as_mut() {
                recording.cancel(cx);
            }
            DictationModels::dictation_ended(cx);
        }
        self.phase = phase;
        self.kept = None;
        self.listening_since = None;
        self.level = 0.;
        self.levels.clear();
        self.language = None;
        cx.notify();
    }
}

/// Hands the recorder's audio to `recognizer`, started once the recorder names the keyboard's
/// languages, and passes on its words and the recorder's other events. It keeps the
/// recognition until it's dropped, which cancels it, and what it heard in `capture`.
async fn recognize(
    recognizer: Arc<dyn Recognizer>,
    mut source: futures::channel::mpsc::UnboundedReceiver<SourceEvent>,
    session: futures::channel::mpsc::UnboundedSender<SessionEvent>,
    capture: Arc<Mutex<Audio>>,
) {
    let mut recognizing: Option<Box<dyn Recognition>> = None;
    // Audio that came before the languages did, which the recorder never sends.
    let mut early = Vec::new();
    while let Some(event) = source.next().await {
        match event {
            SourceEvent::Languages(languages) => {
                if let Ok(mut capture) = capture.lock() {
                    capture.languages = languages.clone();
                }
                let updates = session.clone();
                let started = recognizer.start(
                    &languages,
                    Box::new(move |update| {
                        updates.unbounded_send(SessionEvent::Speech(update)).ok();
                    }),
                );
                match started {
                    Ok(started) => {
                        started.push(&early);
                        early.clear();
                        recognizing = Some(started);
                    }
                    Err(error) => {
                        session
                            .unbounded_send(SessionEvent::Speech(speech::Update::Failed(format!(
                                "{error:#}"
                            ))))
                            .ok();
                    }
                }
            }
            SourceEvent::Audio(samples) => {
                if let Ok(mut capture) = capture.lock() {
                    capture.samples.extend_from_slice(&samples);
                }
                match &recognizing {
                    Some(recognizing) => recognizing.push(&samples),
                    None => early.extend(samples),
                }
            }
            SourceEvent::Stopped => {
                if let Some(recognizing) = &recognizing {
                    recognizing.stop();
                }
            }
            event => {
                session.unbounded_send(SessionEvent::Source(event)).ok();
            }
        }
    }
    // The recorder is done; the dictation's last words are still coming.
    futures::future::pending::<()>().await;
    drop(recognizing);
}
