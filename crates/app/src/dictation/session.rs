//! The app-wide dictation session. One session owns the microphone whichever composer started
//! it, so it keeps listening when the user opens another thread; the composer it started in is
//! only its target, not its owner. t3code keeps the same separation (`voiceInputSession`): the
//! busy target owns the shortcut until the dictation ends.
//!
//! The helper records; its audio goes to a `speech::Dictation` on a background task, never
//! through the UI thread, and only the words heard come back here.

use std::time::{Duration, Instant};

use futures::StreamExt as _;
use gpui::{App, AppContext as _, Context, Entity, Global, SharedString, Task, WeakEntity};

use crate::agent_view::AgentView;
use crate::app_settings::{AppSettingsStore, DictationFinish};
use crate::dictation::insertion::{DraftChanged, Placement};
use crate::dictation::models::{self, DictationModels, Recognition, Recognizer};
use crate::dictation::{self, ErrorCode, HelperEvent, HelperInput, ListenOptions, MicrophoneClaim};
use crate::machines::ThreadKey;
use crate::sound::{self, Sound};

/// As t3code's `HOLD_THRESHOLD_MS`: letting ⌘⇧D go before this leaves voice input on;
/// after it, letting go finishes.
pub(crate) const SHORTCUT_HOLD: Duration = Duration::from_millis(300);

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
    Error {
        code: ErrorCode,
        message: SharedString,
    },
}

/// The words heard so far.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    /// Those decided.
    pub committed: String,
    /// Those still being heard, which may change.
    pub tentative: String,
    /// Whether these are the dictation's final words.
    pub is_final: bool,
    /// When they came, after listening began.
    pub at: Duration,
}

/// What reaches the session from a dictation: the helper's events, but its audio, and the
/// recognizer's words.
enum SessionEvent {
    Helper(HelperEvent),
    Speech(speech::Update),
}

/// What a composer prepared for starting dictation, read before the session's entity update so
/// the view isn't read again while its own action is running.
pub(crate) struct ThreadDictationStart {
    pub(crate) key: ThreadKey,
    pub(crate) placement: Placement,
}

/// The composer the words belong to. The view is weak here; the active session holds it
/// strongly, so an error doesn't keep a closed thread's view alive.
#[derive(Clone)]
struct ThreadDictationTarget {
    key: ThreadKey,
    view: WeakEntity<AgentView>,
}

/// Where the words go: a thread's composer, or the app that had focus when a global
/// push-to-talk started.
enum SessionTarget {
    Thread(ThreadDictationTarget),
    External,
}

/// The composer shortcut's first key-down, held until one of its keys comes up. Keeping it in
/// the session rather than the composer is what makes key repeats indistinguishable from a
/// second press: a second press is impossible until the first has come up and cleared this.
struct ShortcutHold {
    started: Instant,
}

struct ActiveDictation {
    input: HelperInput,
    /// None outside the app, where the final words are typed into the focused app instead.
    placement: Option<Placement>,
    /// Keeps the composer's view alive while the microphone is on, even if the user leaves
    /// the thread. The shell also keeps it open, so returning to the thread returns to the
    /// same composer rather than a copy of the draft.
    _view: Option<Entity<AgentView>>,
    _claim: MicrophoneClaim,
    _events: Task<()>,
    /// Hands the helper's audio to the recognizer, which it keeps until it's dropped.
    _recognition: Task<()>,
}

/// The one dictation in the app.
pub struct DictationSession {
    phase: DictationPhase,
    target: Option<SessionTarget>,
    active: Option<ActiveDictation>,
    /// When the microphone came on.
    listening_since: Option<Instant>,
    /// The microphone's loudness, from 0 to 1, about ten times a second.
    level: f32,
    /// Recent loudness, oldest first, for the away pill's waveform.
    levels: Vec<f32>,
    heard: Option<Heard>,
    /// The language the words are in, as the recognizer last said.
    language: Option<String>,
    /// Send was pressed while dictating: send once the words are in.
    send_when_done: bool,
    shortcut_hold: Option<ShortcutHold>,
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
        heard: None,
        language: None,
        send_when_done: false,
        shortcut_hold: None,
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

    pub(crate) fn heard(&self) -> Option<&Heard> {
        self.heard.as_ref()
    }

    pub fn language(&self) -> Option<&str> {
        self.language.as_deref()
    }

    pub fn elapsed(&self) -> Duration {
        self.listening_since
            .map_or(Duration::ZERO, |since| since.elapsed())
    }

    pub fn target_key(&self) -> Option<ThreadKey> {
        match &self.target {
            Some(SessionTarget::Thread(target)) => Some(target.key),
            _ => None,
        }
    }

    /// Whether this dictation belongs to `key`, used by its composer and by the shell, which
    /// keeps that thread's view open while the microphone is on.
    pub fn is_target(&self, key: ThreadKey) -> bool {
        self.target_key() == Some(key)
    }

    /// Starts in `view`'s composer when nothing is dictating; the composer's shortcut stops
    /// the busy session instead, so the dictation owns the key wherever it is pressed.
    pub(crate) fn start_thread_dictation(
        view: Entity<AgentView>,
        start: ThreadDictationStart,
        cx: &mut App,
    ) {
        Self::global(cx).update(cx, |session, cx| {
            if session.is_idle() {
                session.start_thread(view, start, cx);
            }
        });
    }

    fn is_idle(&self) -> bool {
        matches!(
            self.phase,
            DictationPhase::Idle | DictationPhase::Error { .. }
        )
    }

    /// ⌘⇧D as t3code binds it: the first key-down starts and is remembered, a later key-down
    /// finishes, and a repeated key-down while the first is still held does nothing. What
    /// letting go does is decided in [`Self::release_thread_shortcut`].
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
                return;
            }
            session.start_thread(view, start, cx);
            if session.active.is_some() {
                session.shortcut_hold = Some(ShortcutHold {
                    started: Instant::now(),
                });
            }
        });
    }

    /// One of ⌘⇧D's keys came up. Under 300 ms it was a tap, which toggles voice input on;
    /// past it, it was push-to-talk and finishes now.
    pub(crate) fn release_thread_shortcut(cx: &mut App) {
        Self::global(cx).update(cx, |session, cx| {
            let Some(hold) = session.shortcut_hold.take() else {
                return;
            };
            if hold.started.elapsed() >= SHORTCUT_HOLD {
                session.finish_active(cx);
            }
        });
    }

    /// Starts listening into `view`'s composer, at its cursor and in place of its selection.
    fn start_thread(
        &mut self,
        view: Entity<AgentView>,
        start: ThreadDictationStart,
        cx: &mut Context<Self>,
    ) {
        let target = SessionTarget::Thread(ThreadDictationTarget {
            key: start.key,
            view: view.downgrade(),
        });
        self.start(target, Some(view), Some(start.placement), cx);
    }

    /// Starts listening for the app that has focus outside agentZ. The final words are typed
    /// there; while it listens, the floating HUD is the transcript.
    pub(crate) fn start_external(cx: &mut App) {
        Self::global(cx).update(cx, |session, cx| {
            session.start(SessionTarget::External, None, None, cx);
        });
    }

    fn start(
        &mut self,
        target: SessionTarget,
        view: Option<Entity<AgentView>>,
        placement: Option<Placement>,
        cx: &mut Context<Self>,
    ) {
        if self.active.is_some() {
            // The caller that sees a busy session finishes it instead; reaching this guard
            // must never end the recording already under way.
            log::info!("ignored a second dictation while one was already active");
            return;
        }
        let Some(helper) = dictation::helper(cx) else {
            return;
        };
        let Some(recognizer) = models::recognizer(cx) else {
            self.fail(
                ErrorCode::ModelMissing,
                "Pick a language in Settings › Dictation.",
                cx,
            );
            return;
        };
        let Some(claim) = MicrophoneClaim::take() else {
            self.fail(
                ErrorCode::AlreadyRecording,
                "Another voice recording is already active.",
                cx,
            );
            return;
        };
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        let options = ListenOptions {
            microphone: settings.dictation.microphone.clone(),
        };
        let (sender, helper_events) = futures::channel::mpsc::unbounded();
        let executor = cx.background_executor().clone();
        let started =
            dictation::run_helper(&helper, &options.arguments(), sender, move |duration| {
                executor.timer(duration)
            });
        let (input, pump) = match started {
            Ok(started) => started,
            Err(error) => {
                log::error!("couldn't start dictating: {error:#}");
                self.fail(
                    ErrorCode::StartFailed,
                    "Could not start voice recording.",
                    cx,
                );
                return;
            }
        };
        cx.background_spawn(pump).detach();
        let (session_events, mut events) = futures::channel::mpsc::unbounded();
        let recognition = cx.background_spawn(recognize(recognizer, helper_events, session_events));
        let events = cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                if this
                    .update(cx, |this, cx| match event {
                        SessionEvent::Helper(event) => this.helper_event(event, cx),
                        SessionEvent::Speech(update) => this.speech_update(update, cx),
                    })
                    .is_err()
                {
                    return;
                }
            }
        });
        DictationModels::dictation_started(cx);
        self.target = Some(target);
        self.phase = DictationPhase::Preparing;
        self.active = Some(ActiveDictation {
            input,
            placement,
            _view: view,
            _claim: claim,
            _events: events,
            _recognition: recognition,
        });
        self.listening_since = None;
        self.level = 0.;
        self.levels.clear();
        self.heard = None;
        self.language = None;
        self.send_when_done = false;
        if matches!(&self.target, Some(SessionTarget::External)) {
            crate::dictation::hud::show(cx);
        }
        cx.notify();
    }

    fn helper_event(&mut self, event: HelperEvent, cx: &mut Context<Self>) {
        if self.active.is_none() {
            return;
        }
        match event {
            HelperEvent::Recording => {
                self.listening_since = Some(Instant::now());
                // Stopped while it was starting: the helper has stopped already.
                if self.phase != DictationPhase::Finishing {
                    self.phase = DictationPhase::Listening;
                    sound::play_dictation_cue(Sound::DictationStart, cx);
                }
            }
            HelperEvent::Level { level } => {
                self.level = level;
                self.levels.push(level);
                if self.levels.len() > LEVEL_HISTORY {
                    self.levels.remove(0);
                }
            }
            HelperEvent::Error { code, message } => {
                self.restore_dictated(cx);
                dictation::note_permission_error(code, cx);
                self.fail(code, message, cx);
            }
            // The recognition task takes these.
            HelperEvent::Available { .. }
            | HelperEvent::Languages { .. }
            | HelperEvent::Audio { .. }
            | HelperEvent::Stopped => {}
        }
        cx.notify();
    }

    fn speech_update(&mut self, update: speech::Update, cx: &mut Context<Self>) {
        if self.active.is_none() {
            return;
        }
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
                self.hear(committed, tentative, false, cx);
            }
            speech::Update::Done { text, .. } if text.trim().is_empty() => {
                self.restore_dictated(cx);
                self.fail(ErrorCode::NoSpeech, "No speech was heard.", cx);
            }
            speech::Update::Done { text, language } => {
                self.language = Some(language);
                let external = matches!(&self.target, Some(SessionTarget::External));
                let final_text = text.clone();
                if self.hear(text, String::new(), true, cx) {
                    sound::play_dictation_cue(Sound::DictationStop, cx);
                    let finish = AppSettingsStore::global(cx)
                        .read(cx)
                        .settings()
                        .dictation
                        .finish;
                    let send = self.send_when_done || finish == DictationFinish::Send;
                    let view = self.target_view();
                    self.end(DictationPhase::Idle, cx);
                    if send && let Some(view) = view {
                        view.update(cx, |view, cx| view.send_message(cx));
                    }
                    if external {
                        crate::dictation::output::type_text_later(final_text, cx);
                    }
                }
            }
            speech::Update::Failed(message) => {
                self.restore_dictated(cx);
                // A model tinyasr rejected was deleted, to be downloaded again.
                if let Some(models) = DictationModels::global(cx) {
                    models.update(cx, |models, cx| models.look(cx));
                }
                self.fail(ErrorCode::Failed, message, cx);
            }
        }
        cx.notify();
    }

    fn target_view(&self) -> Option<Entity<AgentView>> {
        match &self.target {
            Some(SessionTarget::Thread(target)) => target.view.upgrade(),
            _ => None,
        }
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
            committed: committed.clone(),
            tentative: tentative.clone(),
            is_final,
            at: self.elapsed(),
        };
        let language = self.language.clone().unwrap_or_default();
        self.heard = Some(heard);
        if matches!(&self.target, Some(SessionTarget::External)) {
            return true;
        }
        let Some(view) = self.target_view() else {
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
        let result = view.update(cx, |view, cx| {
            let composer = view.dictation_composer();
            let current = composer.read(cx).text().to_string();
            let Some(placement) = active.placement.as_mut() else {
                return false;
            };
            match placement.show_parts(&current, &committed, &tentative, &language) {
                Ok(shown) => {
                    if let Some(edit) = shown.edit {
                        let volatile = shown.volatile.clone();
                        let range = composer.update(cx, |composer, cx| {
                            let range = composer.replace_text(edit.range.clone(), &edit.text, cx);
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
        });
        if result {
            return true;
        }
        self.fail(
            ErrorCode::DraftChanged,
            "The draft changed while voice input was running. The rest of the transcript was not added.",
            cx,
        );
        false
    }

    /// Takes the words shown so far back out, as nothing was dictated.
    fn restore_dictated(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.target_view() else {
            return;
        };
        let Some(active) = self.active.as_mut() else {
            return;
        };
        view.update(cx, |view, cx| {
            let composer = view.dictation_composer();
            let current = composer.read(cx).text().to_string();
            let Some(placement) = active.placement.as_mut() else {
                return;
            };
            if let Ok(Some(edit)) = placement.restore(&current) {
                composer.update(cx, |composer, cx| {
                    composer.replace_text(edit.range, &edit.text, cx);
                    composer.set_dimmed_range(None, cx);
                });
            }
        });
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
        if let Some(write) = self
            .active
            .as_mut()
            .and_then(|active| active.input.send("stop"))
        {
            cx.background_spawn(write).detach();
        }
        self.phase = DictationPhase::Finishing;
        cx.notify();
    }

    /// Stops dictating and takes its words back out, or dismisses its error. False when there
    /// was neither, so Escape goes on to what it does otherwise.
    pub fn cancel(cx: &mut App) -> bool {
        Self::global(cx).update(cx, |session, cx| session.cancel_active(cx))
    }

    fn cancel_active(&mut self, cx: &mut Context<Self>) -> bool {
        match self.phase {
            DictationPhase::Idle => return false,
            DictationPhase::Error { .. } => self.phase = DictationPhase::Idle,
            DictationPhase::Preparing | DictationPhase::Listening | DictationPhase::Finishing => {
                self.restore_dictated(cx);
                self.end(DictationPhase::Idle, cx);
            }
        }
        cx.notify();
        true
    }

    /// Send while dictating in its own composer: stop, then send once the words are in. True
    /// when the dictation took it.
    pub fn send_after_dictation(key: ThreadKey, cx: &mut App) -> bool {
        Self::global(cx).update(cx, |session, cx| {
            if !session.is_active() || session.target_key() != Some(key) {
                return false;
            }
            session.send_when_done = true;
            session.finish_active(cx);
            true
        })
    }

    fn fail(&mut self, code: ErrorCode, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        let message = message.into();
        log::info!("dictation failed ({code:?}): {message}");
        self.end(DictationPhase::Error { code, message }, cx);
        cx.notify();
    }

    /// Lets go of the helper, which ends once its input closes, and of the microphone and the
    /// target view.
    fn end(&mut self, phase: DictationPhase, cx: &mut Context<Self>) {
        if let Some(mut active) = self.active.take() {
            if let Some(cancel) = active.input.send("cancel") {
                cx.background_spawn(cancel).detach();
            }
            DictationModels::dictation_ended(cx);
        }
        crate::dictation::hud::hide(cx);
        self.phase = phase;
        self.listening_since = None;
        self.level = 0.;
        self.levels.clear();
        self.heard = None;
        self.language = None;
        self.send_when_done = false;
        cx.notify();
    }
}

/// Hands the helper's audio to `recognizer`, started once the helper names the keyboard's
/// languages, and passes on its words and the helper's other events. It keeps the
/// recognition until it's dropped, which cancels it.
async fn recognize(
    recognizer: std::sync::Arc<dyn Recognizer>,
    mut helper: futures::channel::mpsc::UnboundedReceiver<HelperEvent>,
    session: futures::channel::mpsc::UnboundedSender<SessionEvent>,
) {
    let mut recognizing: Option<Box<dyn Recognition>> = None;
    // Audio that came before the languages did, which the helper never sends.
    let mut early = Vec::new();
    while let Some(event) = helper.next().await {
        match event {
            HelperEvent::Languages { languages } => {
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
            HelperEvent::Audio { samples } => match dictation::decode_audio(&samples) {
                Ok(samples) => match &recognizing {
                    Some(recognizing) => recognizing.push(&samples),
                    None => early.extend(samples),
                },
                Err(error) => log::warn!("{error:#}"),
            },
            HelperEvent::Stopped => {
                if let Some(recognizing) = &recognizing {
                    recognizing.stop();
                }
            }
            event => {
                session.unbounded_send(SessionEvent::Helper(event)).ok();
            }
        }
    }
    // The helper is done; the dictation's last words are still coming.
    futures::future::pending::<()>().await;
    drop(recognizing);
}
