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

use crate::lid::{self, Detector};
use crate::packs::{LID, PACKS, PARAGRAPHS, Pack, VAD};
use crate::route::{Route, Router};
use crate::store::ModelStore;
use crate::{Options, Update};

/// How often tinylid looks at the capture.
const LID_PERIOD: Duration = Duration::from_millis(700);
/// Where the language tinylid was last sure of is kept, beside the models.
const LAST_LANGUAGE_FILE: &str = "last-language";

/// The models on this Mac, loaded once a dictation needs them and shared by every dictation.
pub struct Engine {
    store: ModelStore,
    threads: usize,
    models: Mutex<HashMap<&'static str, Arc<tinyasr::Models>>>,
    lid: Mutex<Option<Arc<tinyasr::lid::Model>>>,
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
    /// default in Telegram). Files tinyasr rejects are deleted, so they're downloaded again.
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
        let vad = self.store.path(&VAD);
        // tinyasr reads the pack itself, a tensor at a time, so the file never sits in memory
        // beside the model made of it. One that can't be opened isn't one it rejects, which is
        // deleted below.
        for file in [&path, &vad] {
            std::fs::File::open(file).with_context(|| format!("reading {}", file.display()))?;
        }
        let paragraphs = std::fs::read(self.store.path(&PARAGRAPHS)).ok();
        let threads = self.threads;
        let loaded = catch_unwind(AssertUnwindSafe(|| {
            let mut models = tinyasr::Models::load_file(&path, &vad)?;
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
                // The reason doesn't tell which file is bad, and the detector is a small
                // download: kept, a bad one would fail every pack downloaded after it.
                for file in [&path, &vad] {
                    if let Err(error) = std::fs::remove_file(file) {
                        log::warn!("couldn't remove {}: {error}", file.display());
                    }
                }
                Err(anyhow!(
                    "The {} model couldn't be loaded, so it will be downloaded again.",
                    pack.title
                ))
            }
        }
    }

    /// tinylid's model, loaded once; `None` when it isn't installed or doesn't load.
    fn lid(&self) -> Option<Arc<tinyasr::lid::Model>> {
        if let Some(model) = self.lid.lock().clone() {
            return Some(model);
        }
        let path = self.store.path(&LID);
        let bytes = std::fs::read(&path).ok()?;
        match tinyasr::lid::Model::from_bytes(&bytes) {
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
        options: Options,
        on_update: impl Fn(Update) + Send + Sync + 'static,
    ) -> Result<Dictation> {
        let router = Router::new(packs, candidates);
        let mut route = router
            .route()
            .context("Pick a language in Settings › Dictation.")?;
        if options.detect
            && let Some(last) = self.last_language()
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
            options,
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
                lid_phase: LidPhase::default(),
                lid: Detector::default(),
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
        if state.lid_phase == LidPhase::Off || state.lid.is_confirmed() {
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
    options: Options,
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
    lid_phase: LidPhase,
    lid: Detector,
}

impl State {
    /// `epoch`'s session is the one shown and none was started since, so its words are the
    /// dictation's: a newer one is still loading its model, for a language tinylid was sure of.
    fn has_last_word(&self, epoch: u64) -> bool {
        !self.cancelled && !self.done && self.running == epoch && self.requested == epoch
    }

    /// Makes `route` the one asked for; its session's epoch.
    fn request(&mut self, route: &Route) -> u64 {
        self.requested += 1;
        self.route = route.clone();
        self.requested
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum LidPhase {
    #[default]
    Loading,
    Ready,
    /// Not installed, or it didn't load.
    Off,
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
    let epoch = shared.state.lock().request(&route);
    run_session(shared, epoch, route);
}

/// The session [`State::request`] gave `epoch` to, on a thread of its own.
fn run_session(shared: &Arc<Shared>, epoch: u64, route: Route) {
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
    let model = shared.options.detect.then(|| shared.engine.lid()).flatten();
    let languages: Vec<String> = model
        .as_ref()
        .map(|model| model.languages().to_vec())
        .unwrap_or_default();
    {
        let mut state = shared.state.lock();
        state.lid_phase = if model.is_some() {
            LidPhase::Ready
        } else {
            LidPhase::Off
        };
        if model.is_none() {
            log::info!("dictation without tinylid: Auto-Detect is off, or it isn't installed");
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

/// One look at the capture: a verdict at each step of speech and after each pause.
fn tick(shared: &Arc<Shared>, model: &tinyasr::lid::Model, languages: &[String]) {
    let samples = {
        let audio = shared.audio.lock();
        if !shared.state.lock().lid.looks(audio.samples.len()) {
            return;
        }
        audio.samples.clone()
    };
    let speech = lid::speech_only(&samples);
    let speech_ms = lid::speech_ms(&speech);
    let route = {
        let mut state = shared.state.lock();
        if !state.lid.is_due(speech_ms) {
            return;
        }
        state.route.clone()
    };
    let probabilities = lid::predict(model, languages, &speech, &shared.router, &route);
    let mut guard = shared.state.lock();
    let state = &mut *guard;
    if state.cancelled || state.stop_requested {
        return;
    }
    let Some(heard) = state.lid.answered(
        speech_ms,
        languages,
        probabilities,
        &shared.router,
        &state.route,
    ) else {
        return;
    };
    shared.engine.save_language(&heard.language);
    state.language = heard.language;
    let route = heard.route;
    if route == state.route {
        return;
    }
    log::info!(
        "dictation: tinylid moves it to {}:{}",
        route.pack.id,
        route.languages.join(",")
    );
    // Asked for before the state is let go: a stop in between would finish the session on the
    // route it leaves.
    let epoch = state.request(&route);
    drop(guard);
    run_session(shared, epoch, route);
}

/// The stop, with a language tinylid wasn't sure of: one verdict on all the speech, and the
/// capture heard again if it routes elsewhere.
fn stop_verdict(shared: &Arc<Shared>, model: &tinyasr::lid::Model, languages: &[String]) {
    let (route, detector) = {
        let state = shared.state.lock();
        (state.route.clone(), state.lid.clone())
    };
    let heard = if detector.is_confirmed() {
        None
    } else {
        let samples = shared.audio.lock().samples.clone();
        detector.stop(&samples, languages, &shared.router, &route, |speech| {
            lid::predict(model, languages, speech, &shared.router, &route)
        })
    };
    let mut state = shared.state.lock();
    if state.cancelled {
        return;
    }
    let mut next = None;
    if let Some(heard) = heard {
        if heard.sure {
            shared.engine.save_language(&heard.language);
        }
        state.language = heard.language;
        next = Some(heard.route);
    }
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
