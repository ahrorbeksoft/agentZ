//! The web app's packs: kept in the browser's Cache Storage and recognized in the dictation
//! worker (`crate::dictation::web`), which downloads, checks and unzips them itself.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures::StreamExt as _;
use gpui::{Context, Task};
use serde_json::json;
use speech::packs::{LID, ModelFile, PARAGRAPHS, VAD};
use speech::{Pack, Update};

use super::{Backend, DictationModels, Recognition, Recognizer, model_file};
use crate::app_settings::DictationSettings;
use crate::dictation::web::{self as worker, Told, WorkerEvent};
use util::ResultExt as _;

thread_local! {
    /// The language the last dictation was sure it was in, for the next to start in.
    static LAST_LANGUAGE: RefCell<Option<String>> = const { RefCell::new(None) };
}

#[derive(Default)]
pub(super) struct Browser {
    /// Whether the worker is heard already, which goes on for as long as the app runs.
    listening: Cell<bool>,
}

/// The packs' files among the worker's kept `names`.
fn installed(names: &[String]) -> HashSet<&'static str> {
    names
        .iter()
        .filter_map(|name| model_file(name))
        .map(|file| file.name)
        .collect()
}

impl Backend for Browser {
    fn look(&self, cx: &mut Context<DictationModels>) {
        // Read from the page, so the worker starts only to download or dictate.
        cx.spawn(async move |this, cx| {
            let names = worker::kept_files().await;
            this.update(cx, |models, cx| models.found(installed(&names), cx))
                .log_err();
        })
        .detach();
        if self.listening.replace(true) {
            return;
        }
        // Hears the worker for as long as the app runs: every download's progress and end, and
        // what broke it.
        let mut events = worker::listen();
        cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                let updated = this.update(cx, |models, cx| match event {
                    WorkerEvent::Progress { name, done, .. } => {
                        if let Some(file) = model_file(&name) {
                            models.progressed(file, done, cx);
                        }
                    }
                    WorkerEvent::Installed { name } => {
                        if let Some(file) = model_file(&name) {
                            models.downloaded(file, Ok(()), cx);
                        }
                    }
                    WorkerEvent::InstallFailed { name, message } => {
                        if let Some(file) = model_file(&name) {
                            models.downloaded(file, Err(anyhow::anyhow!(message)), cx);
                        }
                    }
                    WorkerEvent::Error { request, message } => match request.as_str() {
                        "load" => models.worker_failed(false, &message, cx),
                        "push" | "stop" => models.worker_failed(true, &message, cx),
                        _ => {}
                    },
                    WorkerEvent::Told {
                        told: Told::Failed { .. },
                    } => models.recognizer_failed(),
                    WorkerEvent::Started | WorkerEvent::Told { .. } => {}
                });
                if updated.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn download(&self, file: &'static ModelFile, _: &mut Context<DictationModels>) -> Task<()> {
        worker::post(json!({
            "type": "install",
            "file": {
                "name": file.name,
                "installed": file.installed_name(),
                "url": file.url(),
                "size": file.size,
                "sha256": file.sha256,
            },
        }));
        // The worker tells how it went.
        Task::ready(())
    }

    fn remove(&self, files: Vec<&'static ModelFile>, _: &mut Context<DictationModels>) {
        let names: Vec<&str> = files.iter().map(|file| file.installed_name()).collect();
        worker::post(json!({ "type": "remove", "names": names }));
    }

    fn unload(&self, _: &'static Pack) {
        // The worker keeps what it loaded until it ends.
    }

    fn unload_all(&self) {
        worker::end_worker();
    }

    fn recognizer(
        &self,
        packs: Vec<&'static Pack>,
        settings: DictationSettings,
    ) -> Arc<dyn Recognizer> {
        Arc::new(WorkerRecognizer { packs, settings })
    }
}

struct WorkerRecognizer {
    packs: Vec<&'static Pack>,
    settings: DictationSettings,
}

impl Recognizer for WorkerRecognizer {
    fn start(
        &self,
        candidates: &[String],
        on_update: Box<dyn Fn(Update) + Send + Sync>,
    ) -> anyhow::Result<Box<dyn Recognition>> {
        let candidates = self.settings.candidates(candidates);
        let options = self.settings.speech_options(&self.packs);
        let packs: Vec<serde_json::Value> = self
            .packs
            .iter()
            .map(|pack| json!({ "id": pack.id, "file": pack.file.installed_name() }))
            .collect();
        let ended = Arc::new(AtomicBool::new(false));
        let mut events = worker::listen();
        worker::post(json!({
            "type": "start",
            "start": {
                "packs": self.packs.iter().map(|pack| pack.id).collect::<Vec<_>>(),
                "candidates": candidates,
                "writing_systems": options.writing_systems,
                "detect": options.detect,
                "phrases": options.phrases,
                "last_language": LAST_LANGUAGE.with_borrow(Clone::clone),
            },
            "files": {
                "packs": packs,
                "vad": VAD.installed_name(),
                "paragraphs": PARAGRAPHS.installed_name(),
                "lid": options.detect.then(|| LID.installed_name()),
            },
        }));
        let listening = ended.clone();
        wasm_bindgen_futures::spawn_local(async move {
            while let Some(event) = events.next().await {
                if listening.load(Ordering::Acquire) {
                    return;
                }
                let told = match event {
                    WorkerEvent::Told { told } => told,
                    // No words come any more. Failing keeps what was said, for Retry.
                    WorkerEvent::Error { request, message }
                        if matches!(request.as_str(), "load" | "push" | "stop") =>
                    {
                        Told::Failed { message }
                    }
                    _ => continue,
                };
                let update = match told {
                    Told::Text {
                        committed,
                        tentative,
                        language,
                    } => Update::Text {
                        committed,
                        tentative,
                        language,
                    },
                    Told::Done {
                        text,
                        language,
                        sure_of,
                    } => {
                        if sure_of.is_some() {
                            LAST_LANGUAGE.set(sure_of);
                        }
                        listening.store(true, Ordering::Release);
                        Update::Done { text, language }
                    }
                    Told::Failed { message } => {
                        listening.store(true, Ordering::Release);
                        Update::Failed(message)
                    }
                };
                on_update(update);
            }
        });
        Ok(Box::new(WorkerRecognition { ended }))
    }
}

struct WorkerRecognition {
    ended: Arc<AtomicBool>,
}

impl Recognition for WorkerRecognition {
    fn push(&self, samples: &[f32]) {
        worker::post_samples(samples);
    }

    fn stop(&self) {
        worker::post(json!({ "type": "stop" }));
    }
}

impl Drop for WorkerRecognition {
    fn drop(&mut self) {
        if !self.ended.swap(true, Ordering::AcqRel) {
            worker::post(json!({ "type": "cancel" }));
        }
    }
}
