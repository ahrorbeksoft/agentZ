//! A live dictation, as Telegram's `DictationRecognizer` runs one on a fast device with
//! Auto-Detect on: the whole capture goes through a tinyasr session in the route's languages
//! (`session`), while tinylid hears the speech as it grows (at 1, 2, 5 and 10 s of it, and after
//! each pause) and, once sure of another language than the route's, has the whole capture heard
//! again in that language's pack. At the stop, a language tinylid wasn't sure of gets one more
//! verdict on all the speech. The language it was sure of is where the next dictation starts.
//!
//! [`Engine`] keeps the loaded models, which every dictation shares.

mod platform;
mod session;

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use parking_lot::{Condvar, Mutex};

use crate::lid::{self, MAX_SPEECH_SAMPLES, PAUSE_GROWTH_MS, STEPS, SWITCH_CONFIRMED};
use crate::packs::{LID, PACKS, PARAGRAPHS, Pack, VAD};
use crate::route::{Route, Router};
use crate::store::ModelStore;

/// How often tinylid looks at the capture, and how much more audio it needs to look again.
const LID_PERIOD: Duration = Duration::from_millis(700);
const LID_MIN_NEW_SAMPLES: usize = 8_000;
/// Speech the stop's verdict needs.
const LID_STOP_MIN_SPEECH_MS: usize = 500;
/// Where the language tinylid was last sure of is kept, beside the models.
const LAST_LANGUAGE_FILE: &str = "last-language";

/// What a dictation tells as it goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    /// The words so far: those settled, and those after them that may still change; with the
    /// language they're in. None come once the dictation is stopping.
    Text {
        committed: String,
        tentative: String,
        language: String,
    },
    /// The final words (empty when none were heard), and their language.
    Done {
        text: String,
        language: String,
    },
    Failed(String),
}

/// The models on this Mac, loaded once a dictation needs them and shared by every dictation.
pub struct Engine {
    store: ModelStore,
    threads: usize,
    models: Mutex<HashMap<&'static str, Arc<tinyasr::Models>>>,
    lid: Mutex<Option<Arc<tinylid::Model>>>,
    /// One model loads at a time, so two dictations don't read the same one twice.
    loading: Mutex<()>,
}

impl Engine {
    pub fn new(store: ModelStore) -> Arc<Self> {
        Arc::new(Self {
            store,
            threads: platform::recognizer_threads(),
            models: Mutex::default(),
            lid: Mutex::default(),
            loading: Mutex::default(),
        })
    }

    pub fn store(&self) -> &ModelStore {
        &self.store
    }

    /// Of the packs `selected` (by id), those a dictation can use now: installed, with the
    /// voice activity detector they need. In the settings' order.
    pub fn ready_packs(&self, selected: &[String]) -> Vec<&'static Pack> {
        if !self.store.is_installed(&VAD) {
            return Vec::new();
        }
        PACKS
            .iter()
            .filter(|pack| selected.iter().any(|id| id == pack.id))
            .filter(|pack| self.store.is_installed(&pack.file))
            .collect()
    }

    /// Lets go of `pack`'s loaded model (its file is being removed); dictations running on it
    /// keep their own reference until they end.
    pub fn unload(&self, pack: &str) {
        self.models.lock().remove(pack);
    }

    /// Lets go of every loaded model, and tinylid's.
    pub fn unload_all(&self) {
        self.models.lock().clear();
        *self.lid.lock() = None;
    }

    /// `pack`'s models, loaded with the voice activity detector and tinypar's paragraphs (on by
    /// default in Telegram). A file tinyasr rejects is deleted, so it's downloaded again.
    fn models(&self, pack: &'static Pack) -> Result<Arc<tinyasr::Models>> {
        if let Some(models) = self.models.lock().get(pack.id) {
            return Ok(models.clone());
        }
        let _loading = self.loading.lock();
        if let Some(models) = self.models.lock().get(pack.id) {
            return Ok(models.clone());
        }
        let started = std::time::Instant::now();
        let path = self.store.path(&pack.file);
        let asr = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let vad = std::fs::read(self.store.path(&VAD)).context("reading the voice detector")?;
        let paragraphs = std::fs::read(self.store.path(&PARAGRAPHS)).ok();
        let threads = self.threads;
        let loaded = catch_unwind(AssertUnwindSafe(|| {
            let mut models = tinyasr::Models::load(tinyasr::Files {
                asr: &asr,
                vad: &vad,
            })?;
            if let Some(paragraphs) = paragraphs.as_deref()
                && let Err(error) = models.set_para(Some(paragraphs))
            {
                log::warn!("tinypar didn't load: {error}");
            }
            models.set_threads(threads);
            Ok::<_, &'static str>(models)
        }))
        .map_err(|_| "it panicked")
        .and_then(|loaded| loaded);
        match loaded {
            Ok(models) => {
                log::info!(
                    "loaded {} in {} ms ({} threads)",
                    pack.id,
                    started.elapsed().as_millis(),
                    threads
                );
                let models = Arc::new(models);
                self.models.lock().insert(pack.id, models.clone());
                Ok(models)
            }
            Err(reason) => {
                log::error!("tinyasr rejected {}: {reason}", path.display());
                std::fs::remove_file(&path).ok();
                Err(anyhow!(
                    "The {} model couldn't be loaded, so it will be downloaded again.",
                    pack.title
                ))
            }
        }
    }

    /// tinylid's model, loaded once; `None` when it isn't installed or doesn't load.
    fn lid(&self) -> Option<Arc<tinylid::Model>> {
        if let Some(model) = self.lid.lock().clone() {
            return Some(model);
        }
        let path = self.store.path(&LID);
        let bytes = std::fs::read(&path).ok()?;
        match tinylid::Model::from_bytes(&bytes) {
            Ok(model) => {
                let model = Arc::new(model);
                *self.lid.lock() = Some(model.clone());
                Some(model)
            }
            Err(reason) => {
                log::error!("tinylid rejected {}: {reason}", path.display());
                std::fs::remove_file(&path).ok();
                None
            }
        }
    }

    /// The language tinylid was last sure of in the user's speech.
    pub fn last_language(&self) -> Option<String> {
        std::fs::read_to_string(self.store.dir().join(LAST_LANGUAGE_FILE))
            .ok()
            .map(|language| language.trim().to_string())
            .filter(|language| !language.is_empty())
    }

    fn save_language(&self, language: &str) {
        if self.last_language().as_deref() == Some(language) {
            return;
        }
        if let Err(error) = std::fs::write(self.store.dir().join(LAST_LANGUAGE_FILE), language) {
            log::warn!("couldn't keep the dictation's language: {error}");
        }
    }

    /// Starts a dictation with `packs` (from [`Self::ready_packs`]) and the `candidates`
    /// languages (the keyboard's, the current one first). Push it the microphone's audio and
    /// stop it; `on_update` hears from it on its threads.
    pub fn start(
        self: &Arc<Self>,
        packs: Vec<&'static Pack>,
        candidates: &[String],
        on_update: impl Fn(Update) + Send + Sync + 'static,
    ) -> Result<Dictation> {
        let router = Router::new(packs, candidates);
        let mut route = router
            .route()
            .context("Pick a language in Settings › Dictation.")?;
        if let Some(last) = self.last_language()
            && let Some(saved) = router.route_for(&last, &route)
        {
            route = saved;
        }
        log::info!(
            "dictation route {}:{} (candidates {:?})",
            route.pack.id,
            route.languages.join(","),
            router.candidates()
        );
        let shared = Arc::new(Shared {
            engine: self.clone(),
            router,
            audio: Mutex::default(),
            audio_changed: Condvar::new(),
            state: Mutex::new(State {
                route: route.clone(),
                requested: 0,
                running: 0,
                finish_requested: false,
                stop_requested: false,
                cancelled: false,
                done: false,
                language: String::new(),
                lid: LidState::default(),
            }),
            wake_lid: Condvar::new(),
            on_update: Box::new(on_update),
        });
        run_route(&shared, route);
        let lid = shared.clone();
        std::thread::Builder::new()
            .name("dictation-lid".into())
            .spawn(move || run_lid(&lid))
            .context("starting tinylid's thread")?;
        Ok(Dictation { shared })
    }
}

/// A dictation under way; dropping it cancels it.
pub struct Dictation {
    shared: Arc<Shared>,
}

impl Dictation {
    /// The microphone's next 16 kHz samples.
    pub fn push(&self, samples: &[f32]) {
        let mut audio = self.shared.audio.lock();
        if audio.ended {
            return;
        }
        audio.samples.extend(samples.iter().map(|sample| {
            if sample.is_finite() {
                sample.clamp(-1., 1.)
            } else {
                0.
            }
        }));
        self.shared.audio_changed.notify_all();
    }

    /// No more audio: the rest is recognized, then [`Update::Done`] comes.
    pub fn stop(&self) {
        self.shared.audio.lock().ended = true;
        self.shared.audio_changed.notify_all();
        let mut state = self.shared.state.lock();
        if state.stop_requested {
            return;
        }
        state.stop_requested = true;
        if state.lid.phase == LidPhase::Off || state.lid.confirmed {
            finish(&self.shared, &mut state);
        } else {
            self.shared.wake_lid.notify_all();
        }
    }

    pub fn cancel(&self) {
        let mut state = self.shared.state.lock();
        state.cancelled = true;
        self.shared.wake_lid.notify_all();
        drop(state);
        self.shared.audio_changed.notify_all();
    }
}

impl Drop for Dictation {
    fn drop(&mut self) {
        self.cancel();
    }
}

struct Shared {
    engine: Arc<Engine>,
    router: Router,
    audio: Mutex<Audio>,
    audio_changed: Condvar,
    state: Mutex<State>,
    wake_lid: Condvar,
    on_update: Box<dyn Fn(Update) + Send + Sync>,
}

/// The whole capture: every session hears it from the start.
#[derive(Default)]
struct Audio {
    samples: Vec<f32>,
    ended: bool,
}

struct State {
    /// The route last asked for.
    route: Route,
    /// The session last started, and the one whose words are shown: a newer session takes over
    /// once its model is loaded.
    requested: u64,
    running: u64,
    /// The running session finishes once it has heard all the audio.
    finish_requested: bool,
    stop_requested: bool,
    cancelled: bool,
    done: bool,
    /// The language shown: the one the words are in.
    language: String,
    lid: LidState,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum LidPhase {
    #[default]
    Loading,
    Ready,
    /// Not installed, or it didn't load.
    Off,
}

/// Telegram's `asrLid…` fields.
#[derive(Default)]
struct LidState {
    phase: LidPhase,
    confirmed: bool,
    step: usize,
    last_size: usize,
    prev_speech_ms: usize,
    answered_ms: usize,
    last_probabilities: Option<Vec<f32>>,
}

impl Shared {
    fn send(&self, update: Update) {
        (self.on_update)(update);
    }

    /// Ends the dictation with `error` if `epoch`'s session is the one it's waiting on.
    fn fail(&self, epoch: u64, error: &anyhow::Error) {
        let mut state = self.state.lock();
        if state.cancelled || state.done || state.requested != epoch {
            return;
        }
        state.done = true;
        log::warn!("dictation failed: {error:#}");
        self.send(Update::Failed(format!("{error:#}")));
    }
}

/// A session on `route`, hearing the whole capture; it takes over once its model is loaded
/// (Telegram's `runAsr`).
fn run_route(shared: &Arc<Shared>, route: Route) {
    let epoch = {
        let mut state = shared.state.lock();
        state.requested += 1;
        state.route = route.clone();
        state.requested
    };
    let session = shared.clone();
    let spawned = std::thread::Builder::new()
        .name("dictation-asr".into())
        .stack_size(8 << 20)
        .spawn(move || session::run(&session, epoch, route));
    if let Err(error) = spawned {
        shared.fail(
            epoch,
            &anyhow!(error).context("starting the recognizer's thread"),
        );
    }
}

/// The stop's words are all in: the running session finishes once it has heard them.
fn finish(shared: &Shared, state: &mut State) {
    state.finish_requested = true;
    shared.audio_changed.notify_all();
}

/// tinylid's thread: loads it, looks at the capture every 700 ms while it's recorded, then gives
/// the stop's verdict.
fn run_lid(shared: &Arc<Shared>) {
    let model = shared.engine.lid();
    let languages: Vec<String> = model
        .as_ref()
        .map(|model| model.languages().to_vec())
        .unwrap_or_default();
    {
        let mut state = shared.state.lock();
        state.lid.phase = if model.is_some() {
            LidPhase::Ready
        } else {
            LidPhase::Off
        };
        if model.is_none() {
            log::info!("dictation without tinylid: it isn't installed");
            if state.stop_requested && !state.cancelled {
                finish(shared, &mut state);
            }
            return;
        }
    }
    let Some(model) = model else { return };
    loop {
        let stopping = {
            let mut state = shared.state.lock();
            if !state.cancelled && !state.stop_requested && !state.done {
                shared.wake_lid.wait_for(&mut state, LID_PERIOD);
            }
            if state.cancelled || state.done {
                return;
            }
            state.stop_requested
        };
        if stopping {
            stop_verdict(shared, &model, &languages);
            return;
        }
        tick(shared, &model, &languages);
    }
}

/// tinylid's probabilities for `speech`, among the languages a pack can take from `route`.
fn predict(
    shared: &Shared,
    model: &tinylid::Model,
    languages: &[String],
    speech: &[f32],
    route: &Route,
) -> Vec<f32> {
    let speech = &speech[..speech.len().min(MAX_SPEECH_SAMPLES)];
    let probabilities = model.predict(speech, tinylid::Mode::Fast);
    let allowed = shared.router.lid_languages(languages, route);
    if allowed.is_empty() {
        return probabilities;
    }
    let allowed: Vec<&str> = allowed.iter().map(String::as_str).collect();
    model.restrict(&probabilities, &allowed)
}

/// One look at the capture: a verdict at each step of speech and after each pause.
fn tick(shared: &Arc<Shared>, model: &tinylid::Model, languages: &[String]) {
    let samples = {
        let audio = shared.audio.lock();
        let mut state = shared.state.lock();
        if audio.samples.len() < state.lid.last_size + LID_MIN_NEW_SAMPLES {
            return;
        }
        state.lid.last_size = audio.samples.len();
        audio.samples.clone()
    };
    let speech = lid::speech_only(&samples);
    let speech_ms = lid::speech_ms(&speech);
    let route = {
        let mut state = shared.state.lock();
        let lid = &mut state.lid;
        let step = lid.step < STEPS.len() && speech_ms >= STEPS[lid.step];
        let pause = speech_ms >= STEPS[0]
            && speech_ms < lid.prev_speech_ms + PAUSE_GROWTH_MS
            && speech_ms >= lid.answered_ms + PAUSE_GROWTH_MS;
        lid.prev_speech_ms = speech_ms;
        if !step && !pause {
            return;
        }
        state.route.clone()
    };
    let probabilities = predict(shared, model, languages, &speech, &route);
    let mut state = shared.state.lock();
    if state.cancelled || state.stop_requested {
        return;
    }
    state.lid.answered_ms = speech_ms;
    state.lid.step = lid::next_step(speech_ms);
    state.lid.last_probabilities = Some(probabilities.clone());
    let Some(verdict) = lid::verdict(languages, &probabilities, lid::min_confidence(speech_ms))
    else {
        return;
    };
    log::debug!("tinylid at {speech_ms} ms of speech: {verdict:?}");
    if !verdict.sure {
        return;
    }
    let Some(route) = shared.router.route_for(&verdict.language, &state.route) else {
        return;
    };
    if route == state.route {
        state.lid.confirmed = true;
        state.language = verdict.language.clone();
        shared.engine.save_language(&verdict.language);
        return;
    }
    if state.lid.confirmed && verdict.probability < SWITCH_CONFIRMED {
        return;
    }
    state.lid.confirmed = true;
    state.language = verdict.language.clone();
    shared.engine.save_language(&verdict.language);
    log::info!(
        "dictation: tinylid moves it to {}:{}",
        route.pack.id,
        route.languages.join(",")
    );
    drop(state);
    run_route(shared, route);
}

/// The stop, with a language tinylid wasn't sure of: one verdict on all the speech, and the
/// capture heard again if it routes elsewhere.
fn stop_verdict(shared: &Arc<Shared>, model: &tinylid::Model, languages: &[String]) {
    let samples = shared.audio.lock().samples.clone();
    let (route, confirmed, answered_ms, last) = {
        let state = shared.state.lock();
        (
            state.route.clone(),
            state.lid.confirmed,
            state.lid.answered_ms,
            state.lid.last_probabilities.clone(),
        )
    };
    let finish_here = |shared: &Shared| {
        let mut state = shared.state.lock();
        finish(shared, &mut state);
    };
    if confirmed {
        finish_here(shared);
        return;
    }
    let speech = lid::speech_only(&samples);
    let speech_ms = lid::speech_ms(&speech);
    let probabilities = match last {
        Some(last) if speech_ms <= answered_ms => last,
        _ if speech_ms < LID_STOP_MIN_SPEECH_MS => {
            finish_here(shared);
            return;
        }
        _ => predict(shared, model, languages, &speech, &route),
    };
    let min_probability = lid::min_confidence(speech_ms).min(0.6);
    let verdict = lid::verdict(languages, &probabilities, min_probability);
    let mut state = shared.state.lock();
    if state.cancelled {
        return;
    }
    let mut next = None;
    if let Some(verdict) = &verdict {
        if verdict.sure {
            next = shared.router.route_for(&verdict.language, &route);
            if next.is_some() {
                shared.engine.save_language(&verdict.language);
                state.language = verdict.language.clone();
            }
        } else if !(verdict.language == "other" && verdict.probability >= 0.6) {
            next = shared.router.route_among(languages, &probabilities, &route);
            if let Some(next) = &next {
                state.language = next.first().to_string();
            }
        }
    }
    log::info!("dictation stop: tinylid {speech_ms} ms of speech: {verdict:?} → {next:?}");
    match next {
        Some(next) if next != route => {
            drop(state);
            run_route(shared, next);
        }
        _ => finish(shared, &mut state),
    }
}

#[cfg(test)]
mod tests;
