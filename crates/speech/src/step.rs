//! A live dictation on the calling thread alone, for the browser's worker, which has no threads
//! (`crates/speech_worker`). It follows [`crate::dictation`]'s plan, as Telegram runs it: one
//! tinyasr session in the route's languages hears the capture as it comes, tinylid looks at the
//! speech at its steps and after pauses and moves the dictation to another pack's route (whose
//! session then hears the capture from the start), and the stop gets one more verdict when
//! tinylid wasn't sure. Each call does its work before it returns, and returns what the
//! dictation has to tell.

use std::collections::HashMap;

use anyhow::{Context as _, Result};
use tinyasr::{Models, Session, Transcription};

use crate::lid::{self, MAX_SPEECH_SAMPLES, PAUSE_GROWTH_MS, STEPS, SWITCH_CONFIRMED};
use crate::packs::Pack;
use crate::route::{Route, Router};
use crate::text::append_words;
use crate::words::{BEAM, MAX_PUSH, Words, codes};
use crate::{Options, Update};

/// How much more audio tinylid needs to look again.
const LID_MIN_NEW_SAMPLES: usize = 8_000;
/// Speech the stop's verdict needs.
const LID_STOP_MIN_SPEECH_MS: usize = 500;

/// The models a dictation can use: each pack's, and tinylid's. They live as long as the worker.
#[derive(Clone, Default)]
pub struct Loaded {
    pub packs: HashMap<&'static str, &'static Models>,
    pub lid: Option<&'static tinylid::Model>,
}

impl Loaded {
    fn models(&self, pack: &'static Pack) -> Result<&'static Models> {
        self.packs
            .get(pack.id)
            .copied()
            .with_context(|| format!("The {} model isn't loaded.", pack.title))
    }
}

/// tinylid's state, as Telegram's `asrLid…` fields.
#[derive(Default)]
struct Lid {
    confirmed: bool,
    step: usize,
    last_size: usize,
    prev_speech_ms: usize,
    answered_ms: usize,
    last_probabilities: Option<Vec<f32>>,
}

struct Running {
    route: Route,
    session: Session<'static>,
    words: Words,
    /// How much of the capture the session has heard.
    position: usize,
}

/// A dictation under way.
pub struct StepDictation {
    loaded: Loaded,
    router: Router,
    options: Options,
    lid_languages: Vec<String>,
    audio: Vec<f32>,
    running: Running,
    lid: Lid,
    /// The language shown: the one the words are in.
    language: String,
    /// The language tinylid was sure of, for the next dictation to start in.
    sure_of: Option<String>,
}

impl StepDictation {
    /// Starts in `packs` and the `candidates` languages; `last_language` is where the previous
    /// dictation was sure it was.
    pub fn start(
        loaded: Loaded,
        packs: Vec<&'static Pack>,
        candidates: &[String],
        options: Options,
        last_language: Option<&str>,
    ) -> Result<Self> {
        let router = Router::new(packs, candidates);
        let mut route = router
            .route()
            .context("Pick a language in Settings › Dictation.")?;
        if options.detect
            && let Some(last) = last_language
            && let Some(saved) = router.route_for(last, &route)
        {
            route = saved;
        }
        let lid_languages = match (options.detect, loaded.lid) {
            (true, Some(model)) => model.languages().to_vec(),
            _ => Vec::new(),
        };
        let running = Self::session(&loaded, &options, route)?;
        Ok(Self {
            loaded,
            router,
            options,
            lid_languages,
            audio: Vec::new(),
            running,
            lid: Lid::default(),
            language: String::new(),
            sure_of: None,
        })
    }

    fn session(loaded: &Loaded, options: &Options, route: Route) -> Result<Running> {
        let models = loaded.models(route.pack)?;
        let codes = route_codes(models, &route, options);
        let codes: Vec<&str> = codes.iter().map(String::as_str).collect();
        let session = Session::new(
            models,
            &codes,
            tinyasr::Options {
                start_lang: codes
                    .first()
                    .map_or_else(String::new, |code| code.to_string()),
                beam: BEAM,
                low_cpu: false,
                ..tinyasr::Options::default()
            },
        );
        Ok(Running {
            route,
            session,
            words: Words::default(),
            position: 0,
        })
    }

    /// The language tinylid was sure of, to start the next dictation in.
    pub fn sure_of(&self) -> Option<&str> {
        self.sure_of.as_deref()
    }

    /// The microphone's next 16 kHz samples: the words they made, if any.
    pub fn push(&mut self, samples: &[f32]) -> Result<Vec<Update>> {
        self.audio.extend(samples.iter().map(|sample| {
            if sample.is_finite() {
                sample.clamp(-1., 1.)
            } else {
                0.
            }
        }));
        let mut updates = Vec::new();
        if self.hear() {
            self.publish(&mut updates);
        }
        if let Some(route) = self.tick() {
            self.running = Self::session(&self.loaded, &self.options, route)?;
            self.hear();
            self.publish(&mut updates);
        }
        Ok(updates)
    }

    /// The running session hears what it hasn't yet; true when its words changed.
    fn hear(&mut self) -> bool {
        let mut changed = false;
        while self.running.position < self.audio.len() {
            let end = self.audio.len().min(self.running.position + MAX_PUSH);
            let events = self
                .running
                .session
                .push(&self.audio[self.running.position..end]);
            self.running.position = end;
            changed |= self.running.words.handle(events);
        }
        changed
    }

    fn publish(&mut self, updates: &mut Vec<Update>) {
        let (committed, tentative) = self.running.words.shown();
        if !committed.trim().is_empty() || !tentative.trim().is_empty() {
            self.language = self
                .running
                .words
                .heard_language
                .clone()
                .unwrap_or_else(|| self.running.route.first().to_string());
        }
        updates.push(Update::Text {
            committed,
            tentative,
            language: self.language.clone(),
        });
    }

    /// One look at the capture: a verdict at each step of speech and after each pause; the
    /// route to move to when tinylid is sure of another.
    fn tick(&mut self) -> Option<Route> {
        let model = self.loaded.lid.filter(|_| self.options.detect)?;
        if self.audio.len() < self.lid.last_size + LID_MIN_NEW_SAMPLES {
            return None;
        }
        self.lid.last_size = self.audio.len();
        let speech = lid::speech_only(&self.audio);
        let speech_ms = lid::speech_ms(&speech);
        let step = self.lid.step < STEPS.len() && speech_ms >= STEPS[self.lid.step];
        let pause = speech_ms >= STEPS[0]
            && speech_ms < self.lid.prev_speech_ms + PAUSE_GROWTH_MS
            && speech_ms >= self.lid.answered_ms + PAUSE_GROWTH_MS;
        self.lid.prev_speech_ms = speech_ms;
        if !step && !pause {
            return None;
        }
        let probabilities = self.predict(model, &speech, &self.running.route.clone());
        self.lid.answered_ms = speech_ms;
        self.lid.step = lid::next_step(speech_ms);
        self.lid.last_probabilities = Some(probabilities.clone());
        let verdict = lid::verdict(
            &self.lid_languages,
            &probabilities,
            lid::min_confidence(speech_ms),
        )?;
        if !verdict.sure {
            return None;
        }
        let route = self
            .router
            .route_for(&verdict.language, &self.running.route)?;
        if route == self.running.route {
            self.lid.confirmed = true;
            self.language = verdict.language.clone();
            self.sure_of = Some(verdict.language);
            return None;
        }
        if self.lid.confirmed && verdict.probability < SWITCH_CONFIRMED {
            return None;
        }
        self.lid.confirmed = true;
        self.language = verdict.language.clone();
        self.sure_of = Some(verdict.language);
        log::info!(
            "dictation: tinylid moves it to {}:{}",
            route.pack.id,
            route.languages.join(",")
        );
        Some(route)
    }

    fn predict(&self, model: &tinylid::Model, speech: &[f32], route: &Route) -> Vec<f32> {
        let speech = &speech[..speech.len().min(MAX_SPEECH_SAMPLES)];
        let probabilities = model.predict(speech, tinylid::Mode::Fast);
        let allowed = self.router.lid_languages(&self.lid_languages, route);
        if allowed.is_empty() {
            return probabilities;
        }
        let allowed: Vec<&str> = allowed.iter().map(String::as_str).collect();
        model.restrict(&probabilities, &allowed)
    }

    /// No more audio: the final words, heard again in another route when the stop's verdict
    /// says so, or in all the candidates when none were heard.
    pub fn stop(&mut self) -> Result<Update> {
        self.hear();
        let words = match self.stop_route() {
            Some(route) if route != self.running.route => self.file_pass(&route)?,
            _ => {
                let events = self.running.session.finish();
                self.running.words.handle(events);
                std::mem::take(&mut self.running.words)
            }
        };
        let mut route = self.running.route.clone();
        let mut words = words;
        if words.text().trim().is_empty()
            && let Some(wider) = self.router.widened(&route)
        {
            log::info!("dictation heard no words: again in {:?}", wider.languages);
            words = self.file_pass(&wider)?;
            route = wider;
        }
        if self.language.is_empty() {
            self.language = words
                .heard_language
                .clone()
                .unwrap_or_else(|| route.first().to_string());
        }
        Ok(Update::Done {
            text: words.text().trim().to_string(),
            language: self.language.clone(),
        })
    }

    /// The stop, with a language tinylid wasn't sure of: one verdict on all the speech.
    fn stop_route(&mut self) -> Option<Route> {
        let model = self.loaded.lid.filter(|_| self.options.detect)?;
        if self.lid.confirmed {
            return None;
        }
        let route = self.running.route.clone();
        let speech = lid::speech_only(&self.audio);
        let speech_ms = lid::speech_ms(&speech);
        let probabilities = match self.lid.last_probabilities.clone() {
            Some(last) if speech_ms <= self.lid.answered_ms => last,
            _ if speech_ms < LID_STOP_MIN_SPEECH_MS => return None,
            _ => self.predict(model, &speech, &route),
        };
        let min_probability = lid::min_confidence(speech_ms).min(0.6);
        let verdict = lid::verdict(&self.lid_languages, &probabilities, min_probability)?;
        if verdict.sure {
            let next = self.router.route_for(&verdict.language, &route);
            if next.is_some() {
                self.language = verdict.language.clone();
                self.sure_of = Some(verdict.language);
            }
            next
        } else if !(verdict.language == "other" && verdict.probability >= 0.6) {
            let next = self
                .router
                .route_among(&self.lid_languages, &probabilities, &route);
            if let Some(next) = &next {
                self.language = next.first().to_string();
            }
            next
        } else {
            None
        }
    }

    /// All the capture at once in `route`, the full-context pass alone.
    fn file_pass(&self, route: &Route) -> Result<Words> {
        let models = self.loaded.models(route.pack)?;
        let codes = route_codes(models, route, &self.options);
        let codes: Vec<&str> = codes.iter().map(String::as_str).collect();
        let mut words = Words::default();
        for piece in Transcription::new(models, &self.audio, &codes, BEAM) {
            append_words(&mut words.committed, &piece);
        }
        Ok(words)
    }
}

fn route_codes(models: &Models, route: &Route, options: &Options) -> Vec<String> {
    let file_codes = models.langs();
    codes(&file_codes, &route.languages, &options.writing_systems)
}
