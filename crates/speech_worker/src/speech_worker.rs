//! The web app's dictation recognizer, run in a Web Worker (`site/web/dictation-worker.js`) so
//! recognizing never holds up the page. The worker's script keeps the model files (in the
//! browser's Cache Storage) and loads them in here; the app sends it a dictation's start, its
//! audio and its stop, and hears back what [`speech::step`] tells, as JSON.
//!
//! The loaded models stay for as long as the worker runs; the app ends the worker five minutes
//! after the last dictation, as the desktop app lets its models go.

use std::cell::RefCell;
use std::collections::BTreeMap;

use anyhow::{Context as _, Result, anyhow};
use serde::{Deserialize, Serialize};
use speech::Update;
use speech::step::{Loaded, StepDictation};

#[cfg(target_family = "wasm")]
use wasm_bindgen::prelude::*;

/// What starting a dictation takes.
#[derive(Debug, Deserialize)]
pub struct Start {
    /// The packs to use, by id; each must be loaded.
    pub packs: Vec<String>,
    /// The languages to hear in, most likely first.
    pub candidates: Vec<String>,
    #[serde(default)]
    pub writing_systems: BTreeMap<String, String>,
    /// [`speech::Options::phrases`].
    #[serde(default)]
    pub phrases: Vec<String>,
    #[serde(default = "detect_by_default")]
    pub detect: bool,
    /// Where the previous dictation was sure it was.
    #[serde(default)]
    pub last_language: Option<String>,
}

fn detect_by_default() -> bool {
    true
}

/// What the worker tells the app, as `speech::Update` with the language to start in next.
#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Told {
    Text {
        committed: String,
        tentative: String,
        language: String,
    },
    Done {
        text: String,
        language: String,
        sure_of: Option<String>,
    },
    Failed {
        message: String,
    },
}

impl Told {
    fn of(update: Update, sure_of: Option<&str>) -> Self {
        match update {
            Update::Text {
                committed,
                tentative,
                language,
            } => Self::Text {
                committed,
                tentative,
                language,
            },
            Update::Done { text, language } => Self::Done {
                text,
                language,
                sure_of: sure_of.map(str::to_string),
            },
            Update::Failed(message) => Self::Failed { message },
        }
    }
}

#[derive(Default)]
struct Worker {
    loaded: Loaded,
    dictation: Option<StepDictation>,
}

thread_local! {
    static WORKER: RefCell<Worker> = RefCell::default();
}

/// Loads `id`'s pack from its unzipped files; the voice detector's and tinypar's are the
/// same for every pack.
pub fn load_pack(id: &str, asr: &[u8], vad: &[u8], paragraphs: Option<&[u8]>) -> Result<()> {
    let pack = speech::packs::pack(id).with_context(|| format!("no pack {id}"))?;
    if WORKER.with_borrow(|worker| worker.loaded.packs.contains_key(pack.id)) {
        return Ok(());
    }
    let mut models = tinyasr::Models::load(tinyasr::Files { asr, vad })
        .map_err(|reason| anyhow!("tinyasr rejected {id}: {reason}"))?;
    if let Some(paragraphs) = paragraphs
        && let Err(error) = models.set_para(Some(paragraphs))
    {
        log::warn!("tinypar didn't load: {error}");
    }
    // The models live as long as the worker, which ends to let them go.
    let models: &'static tinyasr::Models = Box::leak(Box::new(models));
    WORKER.with_borrow_mut(|worker| worker.loaded.packs.insert(pack.id, models));
    Ok(())
}

pub fn load_lid(bytes: &[u8]) -> Result<()> {
    if WORKER.with_borrow(|worker| worker.loaded.lid.is_some()) {
        return Ok(());
    }
    let model = tinyasr::lid::Model::from_bytes(bytes)
        .map_err(|reason| anyhow!("tinylid rejected its model: {reason}"))?;
    let model: &'static tinyasr::lid::Model = Box::leak(Box::new(model));
    WORKER.with_borrow_mut(|worker| worker.loaded.lid = Some(model));
    Ok(())
}

/// The packs loaded, by id.
pub fn loaded_packs() -> Vec<String> {
    WORKER.with_borrow(|worker| {
        worker
            .loaded
            .packs
            .keys()
            .map(|id| id.to_string())
            .collect()
    })
}

pub fn start(start: Start) -> Result<()> {
    let packs = start
        .packs
        .iter()
        .filter_map(|id| speech::packs::pack(id))
        .collect();
    let options = speech::Options {
        writing_systems: start.writing_systems,
        detect: start.detect,
        phrases: start.phrases,
    };
    WORKER.with_borrow_mut(|worker| {
        let dictation = StepDictation::start(
            worker.loaded.clone(),
            packs,
            &start.candidates,
            options,
            start.last_language.as_deref(),
        )?;
        worker.dictation = Some(dictation);
        Ok(())
    })
}

/// The microphone's next samples: what they made the dictation tell.
pub fn push(samples: &[f32]) -> Vec<Told> {
    WORKER.with_borrow_mut(|worker| {
        let Some(dictation) = worker.dictation.as_mut() else {
            return Vec::new();
        };
        match dictation.push(samples) {
            Ok(updates) => {
                let sure_of = dictation.sure_of().map(str::to_string);
                updates
                    .into_iter()
                    .map(|update| Told::of(update, sure_of.as_deref()))
                    .collect()
            }
            Err(error) => {
                worker.dictation = None;
                vec![Told::Failed {
                    message: format!("{error:#}"),
                }]
            }
        }
    })
}

/// The dictation's final words.
pub fn stop() -> Told {
    let Some(mut dictation) = WORKER.with_borrow_mut(|worker| worker.dictation.take()) else {
        return Told::Failed {
            message: "No dictation is running.".into(),
        };
    };
    match dictation.stop() {
        Ok(update) => Told::of(update, dictation.sure_of()),
        Err(error) => Told::Failed {
            message: format!("{error:#}"),
        },
    }
}

pub fn cancel() {
    WORKER.with_borrow_mut(|worker| worker.dictation = None);
}

#[cfg(target_family = "wasm")]
mod bindings {
    use super::*;

    fn js_error(error: anyhow::Error) -> JsError {
        JsError::new(&format!("{error:#}"))
    }

    fn json<T: Serialize>(value: &T) -> String {
        serde_json::to_string(value).unwrap_or_else(|error| {
            format!(r#"{{"kind":"failed","message":"couldn't encode an update: {error}"}}"#)
        })
    }

    #[wasm_bindgen(js_name = loadPack)]
    pub fn load_pack_js(
        id: &str,
        asr: &[u8],
        vad: &[u8],
        paragraphs: Option<Vec<u8>>,
    ) -> Result<(), JsError> {
        super::load_pack(id, asr, vad, paragraphs.as_deref()).map_err(js_error)
    }

    #[wasm_bindgen(js_name = loadLid)]
    pub fn load_lid_js(bytes: &[u8]) -> Result<(), JsError> {
        super::load_lid(bytes).map_err(js_error)
    }

    #[wasm_bindgen(js_name = loadedPacks)]
    pub fn loaded_packs_js() -> Vec<String> {
        super::loaded_packs()
    }

    /// `start`: a [`Start`] as JSON.
    #[wasm_bindgen(js_name = start)]
    pub fn start_js(start: &str) -> Result<(), JsError> {
        let start: Start = serde_json::from_str(start)
            .map_err(|error| JsError::new(&format!("reading the start: {error}")))?;
        super::start(start).map_err(js_error)
    }

    /// A JSON array of [`Told`].
    #[wasm_bindgen(js_name = push)]
    pub fn push_js(samples: &[f32]) -> String {
        json(&super::push(samples))
    }

    /// A [`Told`] as JSON.
    #[wasm_bindgen(js_name = stop)]
    pub fn stop_js() -> String {
        json(&super::stop())
    }

    #[wasm_bindgen(js_name = cancel)]
    pub fn cancel_js() {
        super::cancel()
    }
}
