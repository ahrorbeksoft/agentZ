//! Artifact writes on one background thread, in the order the store made them: a version's
//! source and files before its metadata, and a removal after the writes before it. The server's
//! loop doesn't wait for their `fsync`s: what's queued is read from memory until it's on the
//! disk ([`ArtifactWrites::read`]), so a read never sees a version half written either.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use anyhow::{Context as _, Result};
use futures::channel::oneshot;
use parking_lot::Mutex;
use util::ResultExt as _;

/// The files queued and not written yet, by path, as their last write leaves them.
type Queued = Arc<Mutex<HashMap<PathBuf, Arc<Vec<u8>>>>>;

struct QueuedFile {
    folder: PathBuf,
    name: String,
    bytes: Arc<Vec<u8>>,
}

enum WriteMessage {
    Write(QueuedFile),
    /// A version's files, its metadata last, up to the first that can't be written: told how
    /// that went.
    Publish(Vec<QueuedFile>, oneshot::Sender<Result<()>>),
    RemoveDir(PathBuf),
    /// Told once everything queued before it is done.
    Flush(oneshot::Sender<()>),
}

pub(crate) struct ArtifactWrites {
    sender: Option<mpsc::Sender<WriteMessage>>,
    queued: Queued,
    thread: Option<std::thread::JoinHandle<()>>,
    synchronous: bool,
}

impl ArtifactWrites {
    pub(crate) fn start() -> Self {
        let (sender, receiver) = mpsc::channel::<WriteMessage>();
        let queued = Queued::default();
        let thread = std::thread::Builder::new()
            .name("artifacts-writer".into())
            .spawn({
                let queued = queued.clone();
                move || run(receiver, queued)
            })
            .log_err();
        Self {
            queued,
            sender: thread.is_some().then_some(sender),
            synchronous: thread.is_none(),
            thread,
        }
    }

    /// Tests hear a write's error from the call that made it, as the store's callers did
    /// before writes moved off their thread.
    #[cfg(test)]
    pub(crate) fn synchronous() -> Self {
        Self {
            sender: None,
            queued: Queued::default(),
            thread: None,
            synchronous: true,
        }
    }

    /// Writes nothing until the closure is called, which writes all that's queued by the time
    /// the writes are dropped.
    #[cfg(test)]
    pub(crate) fn held() -> (Self, impl FnOnce()) {
        let (sender, receiver) = mpsc::channel::<WriteMessage>();
        let queued = Queued::default();
        let writes = Self {
            sender: Some(sender),
            queued: queued.clone(),
            thread: None,
            synchronous: false,
        };
        (writes, move || run(receiver, queued))
    }

    pub(crate) fn write(&self, folder: PathBuf, name: String, bytes: Vec<u8>) -> Result<()> {
        if self.synchronous {
            return super::write(&folder, &name, &bytes);
        }
        let Some(sender) = &self.sender else {
            return Ok(());
        };
        sender
            .send(WriteMessage::Write(self.queue(folder, name, bytes)))
            .context("the artifacts writer stopped")
    }

    /// Writes `files`, each a folder, a name and its bytes, in their order. None is written
    /// after one that can't be, as on a full disk, so a version whose files aren't all there
    /// has no metadata either. Answers how it went.
    pub(crate) fn publish(
        &self,
        files: Vec<(PathBuf, String, Vec<u8>)>,
    ) -> oneshot::Receiver<Result<()>> {
        let (done, written) = oneshot::channel();
        if self.synchronous {
            let result = files
                .into_iter()
                .try_for_each(|(folder, name, bytes)| super::write(&folder, &name, &bytes));
            done.send(result).ok();
        } else if let Some(sender) = &self.sender {
            let files = files
                .into_iter()
                .map(|(folder, name, bytes)| self.queue(folder, name, bytes))
                .collect();
            // A writer that stopped drops `done`, which the receiver hears of.
            sender.send(WriteMessage::Publish(files, done)).log_err();
        }
        written
    }

    fn queue(&self, folder: PathBuf, name: String, bytes: Vec<u8>) -> QueuedFile {
        let bytes = Arc::new(bytes);
        self.queued.lock().insert(folder.join(&name), bytes.clone());
        QueuedFile {
            folder,
            name,
            bytes,
        }
    }

    /// The file as its last write leaves it, written already or not.
    pub(crate) fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        match self.queued(path) {
            Some(bytes) => Ok(bytes.to_vec()),
            None => std::fs::read(path),
        }
    }

    /// The file's bytes while they're waiting to be written; without any, it's on the disk.
    pub(crate) fn queued(&self, path: &Path) -> Option<Arc<Vec<u8>>> {
        self.queued.lock().get(path).cloned()
    }

    pub(crate) fn remove_dir_all(&self, folder: PathBuf) -> Result<()> {
        if self.synchronous {
            if folder.exists() {
                std::fs::remove_dir_all(&folder)
                    .with_context(|| format!("removing {}", folder.display()))?;
            }
            return Ok(());
        }
        let Some(sender) = &self.sender else {
            return Ok(());
        };
        sender
            .send(WriteMessage::RemoveDir(folder))
            .context("the artifacts writer stopped")
    }

    /// Done once every write and removal queued by now has landed.
    pub(crate) fn landed(&self) -> impl Future<Output = ()> + Send + use<> {
        let landed = self.sender.as_ref().and_then(|sender| {
            let (done, landed) = oneshot::channel();
            sender.send(WriteMessage::Flush(done)).log_err()?;
            Some(landed)
        });
        async move {
            if let Some(landed) = landed {
                landed.await.log_err();
            }
        }
    }

    /// Waits until every queued write and removal has landed.
    pub(crate) fn flush(&self) {
        futures::executor::block_on(self.landed());
    }

    /// Stops writing, once what's queued is on the disk: a comment saved while another server
    /// takes over is the user's, and that server reads it from there.
    pub(crate) fn stop_writing(&mut self) {
        self.sender.take();
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::error!("the artifacts writer panicked");
        }
    }
}

impl Drop for ArtifactWrites {
    fn drop(&mut self) {
        self.stop_writing();
    }
}

/// Writes the file, then no longer reads it from memory, unless it's queued again with
/// something newer.
fn write_queued(file: QueuedFile, queued: &Queued) -> Result<()> {
    let written = super::write(&file.folder, &file.name, &file.bytes);
    forget_queued(&file, queued);
    written
}

fn forget_queued(file: &QueuedFile, queued: &Queued) {
    let path = file.folder.join(&file.name);
    let mut queued = queued.lock();
    if queued
        .get(&path)
        .is_some_and(|newest| Arc::ptr_eq(newest, &file.bytes))
    {
        queued.remove(&path);
    }
}

fn run(receiver: mpsc::Receiver<WriteMessage>, queued: Queued) {
    while let Ok(message) = receiver.recv() {
        match message {
            WriteMessage::Write(file) => {
                write_queued(file, &queued).log_err();
            }
            WriteMessage::Publish(files, done) => {
                let mut result = Ok(());
                for file in files {
                    if result.is_ok() {
                        result = write_queued(file, &queued);
                    } else {
                        forget_queued(&file, &queued);
                    }
                }
                done.send(result).ok();
            }
            WriteMessage::RemoveDir(folder) => {
                if folder.exists() {
                    std::fs::remove_dir_all(&folder)
                        .with_context(|| format!("removing {}", folder.display()))
                        .log_err();
                }
            }
            WriteMessage::Flush(done) => {
                done.send(()).ok();
            }
        }
    }
}
