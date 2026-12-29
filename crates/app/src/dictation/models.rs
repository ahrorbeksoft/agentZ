//! The tinyasr model packs the user's languages need (Settings › Dictation › Languages), as
//! Telegram downloads its dictation models only once the user picks their language
//! (`DictationModels`). The desktop app keeps them in `dictation-models` in the data directory
//! and recognizes on its own threads (`speech::Engine`); the web app keeps them in the
//! browser's Cache Storage and recognizes in its worker (`web.rs`). Picking a language
//! downloads its pack's file, with the voice detector, tinylid and tinypar that every pack
//! uses; removing the last language a pack serves removes its file, and those three once no
//! pack is needed. A download's progress and failure show on its language's row. The loaded
//! models (some 60 MB with a pack) are let go five minutes after the last dictation; loading
//! them again takes about 0.2 s.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, AppContext as _, Context, Entity, Global, SharedString, Task};
use speech::packs::{LID, ModelFile, PARAGRAPHS, VAD};
use speech::{PACKS, Pack, Update};

use crate::app_settings::{AppSettingsStore, DictationSettings};

#[cfg(not(target_family = "wasm"))]
mod native;
#[cfg(target_family = "wasm")]
mod web;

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

/// Takes the recognizer a test set, as when its pack is being downloaded again.
#[cfg(test)]
pub(crate) fn take_recognizer_for_test(cx: &mut App) -> Arc<dyn Recognizer> {
    cx.remove_global::<TestRecognizer>().0
}

/// Whether a picked language is on its way.
pub(crate) fn is_downloading(cx: &App) -> bool {
    DictationModels::global(cx).is_some_and(|models| !models.read(cx).downloads.is_empty())
}

/// What a dictation would recognize with now; `None` until a needed pack is downloaded.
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
    let settings = AppSettingsStore::global(cx)
        .read(cx)
        .settings()
        .dictation
        .clone();
    Some(models.backend.recognizer(packs, settings))
}

/// Where a needed pack is.
#[derive(Clone, Debug, PartialEq)]
pub enum PackStatus {
    NotSelected,
    /// Its files are downloading: the bytes so far, of those it lacked as the downloads began.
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

/// Where the model files are kept, and what recognizes with them.
trait Backend {
    /// The files kept, by their gzip's name, looked for again.
    fn look(&self, cx: &mut Context<DictationModels>);
    /// Downloads `file`, reporting its progress, and notes it installed or failed.
    fn download(&self, file: &'static ModelFile, cx: &mut Context<DictationModels>) -> Task<()>;
    fn remove(&self, files: Vec<&'static ModelFile>, cx: &mut Context<DictationModels>);
    fn unload(&self, pack: &'static Pack);
    fn unload_all(&self);
    fn recognizer(
        &self,
        packs: Vec<&'static Pack>,
        settings: DictationSettings,
    ) -> Arc<dyn Recognizer>;
}

pub struct DictationModels {
    backend: Box<dyn Backend>,
    selected: Vec<String>,
    /// The files kept, by their gzip's name, as last looked; the settings' rows read them as
    /// they draw.
    installed: HashSet<&'static str>,
    /// Whether the files have been looked for yet: nothing is downloaded before.
    looked: bool,
    downloads: HashMap<&'static str, Download>,
    /// The files installed since nothing was downloading, which still count in a bar's bytes:
    /// left out, it would step back as each one ends.
    just_installed: HashSet<&'static str>,
    /// Why a file's last download failed, until it's tried again.
    failures: HashMap<&'static str, SharedString>,
    /// Lets go of the loaded models once dictation has been idle for [`UNLOAD_AFTER`].
    unload: Option<Task<()>>,
}

struct GlobalDictationModels(Entity<DictationModels>);

impl Global for GlobalDictationModels {}

pub fn init(cx: &mut App) {
    #[cfg(not(target_family = "wasm"))]
    let backend: Box<dyn Backend> = Box::new(native::Disk::new(
        paths::data_dir().join("dictation-models"),
    ));
    #[cfg(target_family = "wasm")]
    let backend: Box<dyn Backend> = Box::new(web::Browser::default());
    init_with_backend(backend, cx);
}

#[cfg(all(test, not(target_family = "wasm")))]
pub(crate) fn init_with_store(store: speech::ModelStore, cx: &mut App) {
    init_with_backend(Box::new(native::Disk::with_store(store)), cx);
}

fn init_with_backend(backend: Box<dyn Backend>, cx: &mut App) {
    let settings = AppSettingsStore::global(cx);
    let models = cx.new(|cx| {
        cx.observe(&settings, |models: &mut DictationModels, settings, cx| {
            let selected = settings.read(cx).settings().dictation.packs();
            if selected != models.selected {
                models.selected = selected;
                models.reconcile(cx);
            }
        })
        .detach();
        let models = DictationModels {
            backend,
            selected: settings.read(cx).settings().dictation.packs(),
            installed: HashSet::new(),
            looked: false,
            downloads: HashMap::new(),
            just_installed: HashSet::new(),
            failures: HashMap::new(),
            unload: None,
        };
        models.backend.look(cx);
        models
    });
    cx.set_global(GlobalDictationModels(models));
}

impl DictationModels {
    pub fn global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<GlobalDictationModels>()
            .map(|global| global.0.clone())
    }

    /// The needed packs a dictation can use now: kept, with the voice detector.
    pub fn ready_packs(&self) -> Vec<&'static Pack> {
        if !self.is_installed(&VAD) {
            return Vec::new();
        }
        PACKS
            .iter()
            .filter(|pack| self.selected.iter().any(|id| id == pack.id))
            .filter(|pack| self.is_installed(&pack.file))
            .collect()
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
                        // The web app's worker downloads too; it ends once they're done.
                        if models.downloads.is_empty() {
                            models.backend.unload_all();
                        }
                        models.unload = None;
                    })
                    .ok();
                }));
            });
        }
    }

    /// Whether a dictation can start: a needed pack is downloaded.
    pub fn is_ready(cx: &App) -> bool {
        recognizer(cx).is_some()
    }

    /// Looks which files are kept again, as a dictation found one tinyasr rejected, then
    /// downloads what's missing.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        self.backend.look(cx);
    }

    /// The backend found these files kept.
    fn found(&mut self, installed: HashSet<&'static str>, cx: &mut Context<Self>) {
        self.installed = installed;
        self.looked = true;
        self.reconcile(cx);
    }

    /// Tries the failed downloads again.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        self.failures.clear();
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
        let arrived: u64 = Self::files(pack)
            .filter(|file| self.just_installed.contains(file.name))
            .map(|file| file.size)
            .sum();
        let done: u64 = missing
            .iter()
            .filter_map(|file| self.downloads.get(file.name))
            .map(|download| download.done)
            .sum();
        PackStatus::Downloading {
            done: arrived + done,
            total: arrived + missing.iter().map(|file| file.size).sum::<u64>(),
        }
    }

    /// Whether `pack`'s own file is kept already, so picking a language of it needs no
    /// download.
    pub fn has(&self, pack: &'static Pack) -> bool {
        self.is_installed(&pack.file)
    }

    /// Whether what every pack shares is kept, so the next one brings only its own file.
    pub fn has_shared_files(&self) -> bool {
        SHARED.iter().all(|file| self.is_installed(file))
    }

    /// Downloads what the needed packs need and isn't kept, and removes what none needs.
    fn reconcile(&mut self, cx: &mut Context<Self>) {
        if !self.looked {
            return;
        }
        let picked: Vec<&'static Pack> = PACKS
            .iter()
            .filter(|pack| self.selected.iter().any(|id| id == pack.id))
            .collect();
        let mut wanted: Vec<&'static ModelFile> = picked.iter().map(|pack| &pack.file).collect();
        if !picked.is_empty() {
            wanted.extend(SHARED);
        }
        self.failures
            .retain(|name, _| wanted.iter().any(|file| file.name == *name));
        for pack in &PACKS {
            if !picked.contains(&pack) {
                self.backend.unload(pack);
            }
        }
        if picked.is_empty() && self.downloads.is_empty() {
            self.backend.unload_all();
        }

        let unwanted: Vec<&'static ModelFile> = PACKS
            .iter()
            .map(|pack| &pack.file)
            .chain(SHARED)
            .filter(|file| !wanted.contains(file))
            .filter(|file| self.is_installed(file) || self.downloads.contains_key(file.name))
            .collect();
        for file in &unwanted {
            self.installed.remove(file.name);
            self.just_installed.remove(file.name);
            // Dropping the download stops it, and its temporary files go with it.
            self.downloads.remove(file.name);
        }
        if !unwanted.is_empty() {
            self.backend.remove(unwanted, cx);
        }
        // What came with downloads that are over isn't part of the next ones.
        if self.downloads.is_empty() {
            self.just_installed.clear();
        }

        for file in wanted {
            if self.is_installed(file)
                || self.downloads.contains_key(file.name)
                || self.failures.contains_key(file.name)
            {
                continue;
            }
            let task = self.backend.download(file, cx);
            self.downloads.insert(
                file.name,
                Download {
                    done: 0,
                    _task: task,
                },
            );
        }
        cx.notify();
    }

    /// A download's progress.
    fn progressed(&mut self, file: &'static ModelFile, done: u64, cx: &mut Context<Self>) {
        if let Some(download) = self.downloads.get_mut(file.name) {
            download.done = done;
            cx.notify();
        }
    }

    /// A download ended.
    fn downloaded(
        &mut self,
        file: &'static ModelFile,
        result: anyhow::Result<()>,
        cx: &mut Context<Self>,
    ) {
        if self.downloads.remove(file.name).is_none() {
            // It was no longer wanted.
            return;
        }
        match result {
            Ok(()) => {
                self.installed.insert(file.name);
                self.just_installed.insert(file.name);
            }
            Err(error) => {
                log::error!("couldn't download {}: {error:#}", file.name);
                self.failures.insert(
                    file.name,
                    format!("Couldn't download: {}", error.root_cause()).into(),
                );
            }
        }
        if self.downloads.is_empty() {
            self.just_installed.clear();
        }
        cx.notify();
    }
}

/// What only the browser's worker, where packs are both downloaded and recognized, can do.
#[cfg(target_family = "wasm")]
impl DictationModels {
    /// The worker or its recognizer broke. It's ended, for the next message to start another,
    /// and with it the downloads under way: they start again, or, when the worker itself didn't
    /// load, wait for Retry.
    fn worker_failed(&mut self, loaded: bool, message: &str, cx: &mut Context<Self>) {
        self.backend.unload_all();
        if loaded {
            self.downloads.clear();
            self.reconcile(cx);
            return;
        }
        let files: Vec<_> = self
            .downloads
            .keys()
            .copied()
            .filter_map(model_file)
            .collect();
        for file in files {
            self.downloaded(file, Err(anyhow::anyhow!("{message}")), cx);
        }
    }

    /// A dictation couldn't start, or its recognizer gave up: the next starts in a new worker,
    /// unless this one still downloads.
    fn recognizer_failed(&mut self) {
        if self.downloads.is_empty() {
            self.backend.unload_all();
        }
    }
}

/// The model file named `name`, gzipped or not, as the browser's worker names them.
#[cfg(target_family = "wasm")]
fn model_file(name: &str) -> Option<&'static ModelFile> {
    PACKS
        .iter()
        .map(|pack| &pack.file)
        .chain(SHARED)
        .find(|file| file.name == name || file.installed_name() == name)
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
            text: "Hello um world.".into(),
            language: "en".into(),
        });
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    /// Downloads nothing: the test says how each file goes.
    struct Nothing;

    impl Backend for Nothing {
        fn look(&self, _: &mut Context<DictationModels>) {}
        fn download(&self, _: &'static ModelFile, _: &mut Context<DictationModels>) -> Task<()> {
            Task::ready(())
        }
        fn remove(&self, _: Vec<&'static ModelFile>, _: &mut Context<DictationModels>) {}
        fn unload(&self, _: &'static Pack) {}
        fn unload_all(&self) {}
        fn recognizer(&self, _: Vec<&'static Pack>, _: DictationSettings) -> Arc<dyn Recognizer> {
            Arc::new(FakeRecognizer)
        }
    }

    /// A pack's bar goes on as one of its files ends, rather than start over with what's left.
    #[gpui::test]
    fn a_finished_file_stays_in_the_bar(cx: &mut TestAppContext) {
        let pack = &PACKS[0];
        let models = cx.new(|cx| {
            let mut models = DictationModels {
                backend: Box::new(Nothing),
                selected: vec![pack.id.to_string()],
                installed: HashSet::new(),
                looked: false,
                downloads: HashMap::new(),
                just_installed: HashSet::new(),
                failures: HashMap::new(),
                unload: None,
            };
            models.found(HashSet::new(), cx);
            models
        });
        let bar =
            |cx: &mut TestAppContext| match models.read_with(cx, |models, _| models.status(pack)) {
                PackStatus::Downloading { done, total } => (done, total),
                status => panic!("{status:?}"),
            };
        let (_, total) = bar(cx);
        models.update(cx, |models, cx| {
            models.progressed(&pack.file, pack.file.size, cx);
            models.downloaded(&pack.file, Ok(()), cx);
        });
        assert_eq!(bar(cx), (pack.file.size, total));

        // Unpicked, and another picked later: its bar starts empty.
        let other = &PACKS[1];
        models.update(cx, |models, cx| {
            for file in SHARED {
                models.downloaded(file, Ok(()), cx);
            }
            models.selected = Vec::new();
            models.reconcile(cx);
            assert!(models.just_installed.is_empty());
            models.selected = vec![other.id.to_string()];
            models.reconcile(cx);
            assert!(matches!(
                models.status(other),
                PackStatus::Downloading { done: 0, .. }
            ));
        });
    }
}
