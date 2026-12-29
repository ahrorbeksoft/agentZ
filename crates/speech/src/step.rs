//! A live dictation on the calling thread alone, for the browser's worker, which has no threads
//! (`crates/speech_worker`). It follows [`crate::dictation`]'s plan, as Telegram runs it: one
//! tinyasr session in the route's languages hears the capture as it comes, tinylid looks at the
//! speech at its steps and after pauses and moves the dictation to another pack's route (whose
//! session then hears the capture from the start), and the stop gets one more verdict when
//! tinylid wasn't sure. Each call does its work before it returns, and returns what the
//! dictation has to tell.

use std::collections::HashMap;

use anyhow::{Context as _, Result};
use tinyasr::{Models, Session};

use crate::lid::{self, Detector, Heard};
use crate::packs::Pack;
use crate::route::{Route, Router};
use crate::text::append_words;
use crate::words::{MAX_PUSH, Words, codes, live, whole};
use crate::{Options, Update};

/// The models a dictation can use: each pack's, and tinylid's. They live as long as the worker.
#[derive(Clone, Default)]
pub struct Loaded {
    pub packs: HashMap<&'static str, &'static Models>,
    pub lid: Option<&'static tinyasr::lid::Model>,
}

impl Loaded {
    fn models(&self, pack: &'static Pack) -> Result<&'static Models> {
        self.packs
            .get(pack.id)
            .copied()
            .with_context(|| format!("The {} model isn't loaded.", pack.title))
    }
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
    lid: Detector,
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
            lid: Detector::default(),
            language: String::new(),
            sure_of: None,
        })
    }

    fn session(loaded: &Loaded, options: &Options, route: Route) -> Result<Running> {
        let models = loaded.models(route.pack)?;
        let codes = route_codes(models, &route, options);
        let codes: Vec<&str> = codes.iter().map(String::as_str).collect();
        let session = live(models, &codes, &options.phrases, None);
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
        if !self.lid.looks(self.audio.len()) {
            return None;
        }
        let speech = lid::speech_only(&self.audio);
        let speech_ms = lid::speech_ms(&speech);
        if !self.lid.is_due(speech_ms) {
            return None;
        }
        let route = &self.running.route;
        let probabilities = lid::predict(model, &self.lid_languages, &speech, &self.router, route);
        let heard = self.lid.answered(
            speech_ms,
            &self.lid_languages,
            probabilities,
            &self.router,
            route,
        )?;
        let route = self.take(heard);
        if route == self.running.route {
            return None;
        }
        log::info!(
            "dictation: tinylid moves it to {}:{}",
            route.pack.id,
            route.languages.join(",")
        );
        Some(route)
    }

    /// Notes the language tinylid heard; the route for it.
    fn take(&mut self, heard: Heard) -> Route {
        if heard.sure {
            self.sure_of = Some(heard.language.clone());
        }
        self.language = heard.language;
        heard.route
    }

    /// No more audio: the final words, heard again in another route when the stop's verdict
    /// says so, or in all the candidates when none were heard.
    pub fn stop(&mut self) -> Result<Update> {
        self.hear();
        let (mut words, mut route) = match self.stop_route() {
            Some(route) if route != self.running.route => (self.file_pass(&route)?, route),
            _ => {
                let events = self.running.session.finish();
                self.running.words.handle(events);
                (
                    std::mem::take(&mut self.running.words),
                    self.running.route.clone(),
                )
            }
        };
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
        let (languages, router) = (&self.lid_languages, &self.router);
        let route = &self.running.route;
        let heard = self
            .lid
            .stop(&self.audio, languages, router, route, |speech| {
                lid::predict(model, languages, speech, router, route)
            })?;
        Some(self.take(heard))
    }

    /// All the capture at once in `route`, the full-context pass alone.
    fn file_pass(&self, route: &Route) -> Result<Words> {
        let models = self.loaded.models(route.pack)?;
        let codes = route_codes(models, route, &self.options);
        let codes: Vec<&str> = codes.iter().map(String::as_str).collect();
        let mut words = Words::default();
        for piece in whole(models, &self.audio, &codes, &self.options.phrases) {
            append_words(&mut words.committed, &piece);
        }
        Ok(words)
    }
}

fn route_codes(models: &Models, route: &Route, options: &Options) -> Vec<String> {
    let file_codes = models.langs();
    codes(&file_codes, &route.languages, &options.writing_systems)
}
