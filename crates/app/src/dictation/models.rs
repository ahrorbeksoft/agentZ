//! The tinyasr model packs picked in Settings › Dictation › Languages, kept on this Mac in
//! `dictation-models` in the data directory, as Telegram downloads its dictation models only
//! once the user picks their language (`DictationModels`). Picking a pack downloads its file,
//! with the voice detector, tinylid and tinypar that every pack uses; letting go of it removes
//! its file, and those three once no pack is picked. A download's progress and failure show on
//! its pack's row. The loaded models (some 250 MB with a pack) are let go five minutes after
//! the last dictation; loading them again takes about 0.2 s.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use gpui::{App, AppContext as _, Context, Entity, Global, SharedString, Task};
use speech::packs::{LID, ModelFile, PARAGRAPHS, VAD};
use speech::{Engine, ModelStore, PACKS, Pack, Update};

use crate::app_settings::AppSettingsStore;

/// How long the models stay loaded after a dictation, for the next one.
const UNLOAD_AFTER: Duration = Duration::from_secs(5 * 60);

/// The files every pack needs beside its own.
const SHARED: [&ModelFile; 3] = [&VAD, &LID, &PARAGRAPHS];

/// What recognizes a dictation's audio: tinyasr with the picked packs, or a test's fake.
pub(crate) trait Recognizer: Send + Sync {
    /// Starts recognizing in the `candidates` languages (the keyboard's, current first).
    fn start(
        &self,
        candidates: &[String],
        on_update: Box<dyn Fn(Update) + Send + Sync>,
    ) -> anyhow::Result<Box<dyn Recognition>>;
}

/// A recognition under way; dropping it cancels it.
pub(crate) trait Recognition: Send {
    fn push(&self, samples: &[f32]);
    /// No more audio: the final words come.
    fn stop(&self);
}

struct PackRecognizer {
    engine: Arc<Engine>,
    packs: Vec<&'static Pack>,
}

impl Recognizer for PackRecognizer {
    fn start(
        &self,
        candidates: &[String],
        on_update: Box<dyn Fn(Update) + Send + Sync>,
    ) -> anyhow::Result<Box<dyn Recognition>> {
        let dictation = self
            .engine
            .start(self.packs.clone(), candidates, on_update)?;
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

#[cfg(test)]
struct TestRecognizer(Arc<dyn Recognizer>);

#[cfg(test)]
impl Global for TestRecognizer {}

/// Has dictations recognize with `recognizer`, in place of the packs.
#[cfg(test)]
pub(crate) fn set_recognizer_for_test(recognizer: Arc<dyn Recognizer>, cx: &mut App) {
    cx.set_global(TestRecognizer(recognizer));
    cx.refresh_windows();
}

/// What a dictation would recognize with now; `None` until a picked pack is downloaded.
pub(crate) fn recognizer(cx: &App) -> Option<Arc<dyn Recognizer>> {
    #[cfg(test)]
    if let Some(recognizer) = cx.try_global::<TestRecognizer>() {
        return Some(recognizer.0.clone());
    }
    let models = DictationModels::global(cx)?;
    let models = models.read(cx);
    let packs = models.ready_packs();
    if packs.is_empty() {
        return None;
    }
    Some(Arc::new(PackRecognizer {
        engine: models.engine.clone(),
        packs,
    }))
}

/// Where a picked pack is.
#[derive(Clone, Debug, PartialEq)]
pub enum PackStatus {
    NotSelected,
    /// Its files are downloading: the bytes so far, of those still missing.
    Downloading {
        done: u64,
        total: u64,
    },
    Failed(SharedString),
    Ready,
}

/// One file's download under way.
struct Download {
    done: u64,
    _task: Task<()>,
}

pub struct DictationModels {
    engine: Arc<Engine>,
    selected: Vec<String>,
    /// The files on disk, by name, as last looked; the settings' rows read them as they draw.
    installed: HashSet<&'static str>,
    downloads: HashMap<&'static str, Download>,
    /// Why a file's last download failed, until it's picked again.
    failures: HashMap<&'static str, SharedString>,
    /// Lets go of the loaded models once dictation has been idle for [`UNLOAD_AFTER`].
    unload: Option<Task<()>>,
}

struct GlobalDictationModels(Entity<DictationModels>);

impl Global for GlobalDictationModels {}

pub fn init(cx: &mut App) {
    let store = ModelStore::new(paths::data_dir().join("dictation-models"));
    init_with_store(store, cx);
}

pub(crate) fn init_with_store(store: ModelStore, cx: &mut App) {
    let settings = AppSettingsStore::global(cx);
    let models = cx.new(|cx| {
        cx.observe(&settings, |models: &mut DictationModels, settings, cx| {
            let selected = settings
                .read(cx)
                .settings()
                .dictation
                .language_packs
                .clone();
            if selected != models.selected {
                models.selected = selected;
                models.reconcile(cx);
            }
        })
        .detach();
        let mut models = DictationModels {
            engine: Engine::new(store),
            selected: settings
                .read(cx)
                .settings()
                .dictation
                .language_packs
                .clone(),
            installed: HashSet::new(),
            downloads: HashMap::new(),
            failures: HashMap::new(),
            unload: None,
        };
        models.look(cx);
        models
    });
    cx.set_global(GlobalDictationModels(models));
}

impl DictationModels {
    pub fn global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<GlobalDictationModels>()
            .map(|global| global.0.clone())
    }

    /// The picked packs a dictation can use now.
    pub fn ready_packs(&self) -> Vec<&'static Pack> {
        self.engine.ready_packs(&self.selected)
    }

    /// A dictation started: its models stay loaded.
    pub(crate) fn dictation_started(cx: &mut App) {
        if let Some(models) = Self::global(cx) {
            models.update(cx, |models, _| models.unload = None);
        }
    }

    /// A dictation ended: its models are let go unless another starts soon.
    pub(crate) fn dictation_ended(cx: &mut App) {
        if let Some(models) = Self::global(cx) {
            models.update(cx, |models, cx| {
                models.unload = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(UNLOAD_AFTER).await;
                    this.update(cx, |models, _| {
                        models.engine.unload_all();
                        models.unload = None;
                    })
                    .ok();
                }));
            });
        }
    }

    /// Whether a dictation can start: a picked pack is downloaded.
    pub fn is_ready(cx: &App) -> bool {
        recognizer(cx).is_some()
    }

    /// Looks which files are on disk again, as a dictation found one tinyasr rejected and
    /// deleted, then downloads what's missing.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        let store = self.engine.store();
        self.installed = PACKS
            .iter()
            .map(|pack| &pack.file)
            .chain(SHARED)
            .filter(|file| store.is_installed(file))
            .map(|file| file.name)
            .collect();
        self.reconcile(cx);
    }

    fn is_installed(&self, file: &ModelFile) -> bool {
        self.installed.contains(file.name)
    }

    /// The files `pack` needs to be used.
    fn files(pack: &'static Pack) -> impl Iterator<Item = &'static ModelFile> {
        std::iter::once(&pack.file).chain(SHARED)
    }

    pub fn status(&self, pack: &'static Pack) -> PackStatus {
        if !self.selected.iter().any(|id| id == pack.id) {
            return PackStatus::NotSelected;
        }
        if let Some(failure) = Self::files(pack).find_map(|file| self.failures.get(file.name)) {
            return PackStatus::Failed(failure.clone());
        }
        let missing: Vec<&ModelFile> = Self::files(pack)
            .filter(|file| !self.is_installed(file))
            .collect();
        if missing.is_empty() {
            return PackStatus::Ready;
        }
        PackStatus::Downloading {
            done: missing
                .iter()
                .filter_map(|file| self.downloads.get(file.name))
                .map(|download| download.done)
                .sum(),
            total: missing.iter().map(|file| file.size).sum(),
        }
    }

    /// Downloads what the picked packs need and isn't here, and removes what none needs.
    fn reconcile(&mut self, cx: &mut Context<Self>) {
        let picked: Vec<&'static Pack> = PACKS
            .iter()
            .filter(|pack| self.selected.iter().any(|id| id == pack.id))
            .collect();
        let mut wanted: Vec<&'static ModelFile> = picked.iter().map(|pack| &pack.file).collect();
        if !picked.is_empty() {
            wanted.extend(SHARED);
        }
        // Picking a pack again retries its failed download.
        self.failures
            .retain(|name, _| wanted.iter().any(|file| file.name == *name));
        for pack in &PACKS {
            if !picked.contains(&pack) {
                self.engine.unload(pack.id);
            }
        }
        if picked.is_empty() {
            self.engine.unload_all();
        }

        let unwanted: Vec<&'static ModelFile> = PACKS
            .iter()
            .map(|pack| &pack.file)
            .chain(SHARED)
            .filter(|file| !wanted.contains(file))
            .collect();
        for file in &unwanted {
            self.installed.remove(file.name);
            // Dropping the download stops it, and its temporary files go with it.
            self.downloads.remove(file.name);
        }
        let store = self.engine.store().clone();
        cx.background_spawn(async move {
            for file in unwanted {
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

        for file in wanted {
            if self.is_installed(file)
                || self.downloads.contains_key(file.name)
                || self.failures.contains_key(file.name)
            {
                continue;
            }
            self.download(file, cx);
        }
        cx.notify();
    }

    fn download(&mut self, file: &'static ModelFile, cx: &mut Context<Self>) {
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
        let task = cx.spawn(async move |this, cx| {
            while let Some(done) = reports.next().await {
                let updated = this.update(cx, |this, cx| {
                    if let Some(download) = this.downloads.get_mut(file.name) {
                        download.done = done;
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    return;
                }
            }
            let result = install.await;
            this.update(cx, |this, cx| {
                this.downloads.remove(file.name);
                match result {
                    Ok(()) => {
                        this.installed.insert(file.name);
                    }
                    Err(error) => {
                        log::error!("couldn't download {}: {error:#}", file.name);
                        this.failures.insert(
                            file.name,
                            format!("Couldn’t download: {}", error.root_cause()).into(),
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.downloads.insert(
            file.name,
            Download {
                done: 0,
                _task: task,
            },
        );
    }
}

/// Hears "hello" in the first audio pushed, and "Hello world." once stopped, as no test can
/// load a model.
#[cfg(test)]
pub(crate) struct FakeRecognizer;

#[cfg(test)]
struct FakeRecognition {
    on_update: Box<dyn Fn(Update) + Send + Sync>,
    heard: std::sync::atomic::AtomicBool,
}

#[cfg(test)]
impl Recognizer for FakeRecognizer {
    fn start(
        &self,
        _: &[String],
        on_update: Box<dyn Fn(Update) + Send + Sync>,
    ) -> anyhow::Result<Box<dyn Recognition>> {
        Ok(Box::new(FakeRecognition {
            on_update,
            heard: std::sync::atomic::AtomicBool::new(false),
        }))
    }
}

#[cfg(test)]
impl Recognition for FakeRecognition {
    fn push(&self, samples: &[f32]) {
        use std::sync::atomic::Ordering;
        if !samples.is_empty() && !self.heard.swap(true, Ordering::SeqCst) {
            (self.on_update)(Update::Text {
                committed: String::new(),
                tentative: "hello".into(),
                language: "en".into(),
            });
        }
    }

    fn stop(&self) {
        (self.on_update)(Update::Done {
            text: "Hello world.".into(),
            language: "en".into(),
        });
    }
}
