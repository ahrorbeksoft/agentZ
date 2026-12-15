//! The desktop app's packs: files in `dictation-models` in the data directory, recognized on
//! the app's own threads by `speech::Engine`.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use futures::StreamExt as _;
use gpui::{AppContext as _, Context, Task};
use speech::packs::ModelFile;
use speech::{Engine, ModelStore, PACKS, Pack, Update};

use super::{Backend, DictationModels, Recognition, Recognizer, SHARED};
use crate::app_settings::DictationSettings;

pub(super) struct Disk {
    engine: Arc<Engine>,
}

impl Disk {
    pub(super) fn new(dir: PathBuf) -> Self {
        Self::with_store(ModelStore::new(dir))
    }

    pub(super) fn with_store(store: ModelStore) -> Self {
        Self {
            engine: Engine::new(store),
        }
    }
}

impl Backend for Disk {
    fn look(&self, cx: &mut Context<DictationModels>) {
        let store = self.engine.store();
        let installed: HashSet<&'static str> = PACKS
            .iter()
            .map(|pack| &pack.file)
            .chain(SHARED)
            .filter(|file| store.is_installed(file))
            .map(|file| file.name)
            .collect();
        // Answered at once, but after the caller is done with the models.
        cx.spawn(async move |this, cx| {
            this.update(cx, |models, cx| models.found(installed, cx))
                .ok();
        })
        .detach();
    }

    fn download(&self, file: &'static ModelFile, cx: &mut Context<DictationModels>) -> Task<()> {
        let store = self.engine.store().clone();
        let client = cx.http_client();
        let (progress, mut reports) = futures::channel::mpsc::unbounded();
        let install = cx.background_spawn(async move {
            // A report a percent, not one a read.
            let mut reported = None;
            store
                .install(client.as_ref(), file, |done, total| {
                    let percent = done * 100 / total.max(1);
                    if reported != Some(percent) {
                        reported = Some(percent);
                        progress.unbounded_send(done).ok();
                    }
                })
                .await
        });
        cx.spawn(async move |this, cx| {
            while let Some(done) = reports.next().await {
                if this
                    .update(cx, |models, cx| models.progressed(file, done, cx))
                    .is_err()
                {
                    return;
                }
            }
            let result = install.await;
            this.update(cx, |models, cx| models.downloaded(file, result, cx))
                .ok();
        })
    }

    fn remove(&self, files: Vec<&'static ModelFile>, cx: &mut Context<DictationModels>) {
        let store = self.engine.store().clone();
        cx.background_spawn(async move {
            for file in files {
                let path = store.path(file);
                if path.exists() {
                    match std::fs::remove_file(&path) {
                        Ok(()) => log::info!("removed {}", path.display()),
                        Err(error) => log::warn!("couldn't remove {}: {error}", path.display()),
                    }
                }
            }
        })
        .detach();
    }

    fn unload(&self, pack: &'static Pack) {
        self.engine.unload(pack.id);
    }

    fn unload_all(&self) {
        self.engine.unload_all();
    }

    fn recognizer(
        &self,
        packs: Vec<&'static Pack>,
        settings: DictationSettings,
    ) -> Arc<dyn Recognizer> {
        Arc::new(PackRecognizer {
            engine: self.engine.clone(),
            packs,
            settings,
        })
    }
}

struct PackRecognizer {
    engine: Arc<Engine>,
    packs: Vec<&'static Pack>,
    settings: DictationSettings,
}

impl Recognizer for PackRecognizer {
    fn start(
        &self,
        candidates: &[String],
        on_update: Box<dyn Fn(Update) + Send + Sync>,
    ) -> anyhow::Result<Box<dyn Recognition>> {
        let candidates = self.settings.candidates(candidates);
        let options = self.settings.speech_options(&self.packs);
        let dictation = self
            .engine
            .start(self.packs.clone(), &candidates, options, on_update)?;
        Ok(Box::new(dictation))
    }
}

impl Recognition for speech::Dictation {
    fn push(&self, samples: &[f32]) {
        speech::Dictation::push(self, samples);
    }

    fn stop(&self) {
        speech::Dictation::stop(self);
    }
}
