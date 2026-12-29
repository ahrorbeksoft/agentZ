//! Artifact writes on one background thread, in the order the store made them: a version's
//! source and files before its metadata, and a removal after the writes before it. The server's
//! loop doesn't wait for their `fsync`s: what's queued is read from memory until it's on the
//! disk ([`ArtifactWrites::read`]), so a read never sees a version half written either.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use anyhow::{Context as _, Result};
use futures::channel::oneshot;
use parking_lot::Mutex;
use util::ResultExt as _;

/// The files queued and not written yet, by path, as their last write leaves them.
type Queued = Arc<Mutex<HashMap<PathBuf, Arc<Vec<u8>>>>>;

enum WriteMessage {
    Write {
        folder: PathBuf,
        name: String,
        bytes: Arc<Vec<u8>>,
    },
    RemoveDir(PathBuf),
    /// Told once everything queued before it is done.
    Flush(oneshot::Sender<()>),
    #[cfg(unix)]
    Discard,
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
        let bytes = Arc::new(bytes);
        self.queued.lock().insert(folder.join(&name), bytes.clone());
        sender
            .send(WriteMessage::Write {
                folder,
                name,
                bytes,
            })
            .context("the artifacts writer stopped")
    }

    /// The file as its last write leaves it, written already or not.
    pub(crate) fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        let queued = self.queued.lock().get(path).cloned();
        match queued {
            Some(bytes) => Ok(bytes.to_vec()),
            None => std::fs::read(path),
        }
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

    /// Stops writing, dropping what's pending: another server owns the files now.
    #[cfg(unix)]
    pub(crate) fn stop_writing(&mut self) {
        if let Some(sender) = self.sender.take() {
            sender.send(WriteMessage::Discard).log_err();
        }
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::error!("the artifacts writer panicked");
        }
    }
}

impl Drop for ArtifactWrites {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::error!("the artifacts writer panicked");
        }
    }
}

fn run(receiver: mpsc::Receiver<WriteMessage>, queued: Queued) {
    while let Ok(message) = receiver.recv() {
        match message {
            WriteMessage::Write {
                folder,
                name,
                bytes,
            } => {
                super::write(&folder, &name, &bytes).log_err();
                // Unless it's queued again, with something newer.
                let path = folder.join(&name);
                let mut queued = queued.lock();
                if queued
                    .get(&path)
                    .is_some_and(|newest| Arc::ptr_eq(newest, &bytes))
                {
                    queued.remove(&path);
                }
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
            #[cfg(unix)]
            WriteMessage::Discard => return,
        }
    }
}
