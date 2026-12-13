//! Artifact writes on one background thread, in the order the store made them: a version's
//! source and files before its metadata, and a removal after the writes before it. The server's
//! loop doesn't wait for their `fsync`s; reads flush first, so they never see a version half
//! written.

use std::path::PathBuf;
use std::sync::mpsc;

use anyhow::{Context as _, Result};
use util::ResultExt as _;

enum WriteMessage {
    Write {
        folder: PathBuf,
        name: String,
        bytes: Vec<u8>,
    },
    RemoveDir(PathBuf),
    Flush(mpsc::Sender<()>),
    #[cfg_attr(not(unix), allow(dead_code, reason = "only a Unix handoff uses it"))]
    Discard,
}

pub(crate) struct ArtifactWrites {
    sender: Option<mpsc::Sender<WriteMessage>>,
    thread: Option<std::thread::JoinHandle<()>>,
    synchronous: bool,
}

impl ArtifactWrites {
    pub(crate) fn start() -> Self {
        let (sender, receiver) = mpsc::channel::<WriteMessage>();
        let thread = std::thread::Builder::new()
            .name("artifacts-writer".into())
            .spawn(move || run(receiver))
            .log_err();
        Self {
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
            thread: None,
            synchronous: true,
        }
    }

    pub(crate) fn write(&self, folder: PathBuf, name: String, bytes: Vec<u8>) -> Result<()> {
        if self.synchronous {
            return super::write(&folder, &name, &bytes);
        }
        let Some(sender) = &self.sender else {
            return Ok(());
        };
        sender
            .send(WriteMessage::Write {
                folder,
                name,
                bytes,
            })
            .context("the artifacts writer stopped")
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

    /// Waits until every queued write and removal has landed.
    pub(crate) fn flush(&self) {
        let Some(sender) = &self.sender else {
            return;
        };
        let (done, written) = mpsc::channel();
        if sender.send(WriteMessage::Flush(done)).log_err().is_some() {
            written.recv().log_err();
        }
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

fn run(receiver: mpsc::Receiver<WriteMessage>) {
    while let Ok(message) = receiver.recv() {
        match message {
            WriteMessage::Write {
                folder,
                name,
                bytes,
            } => {
                super::write(&folder, &name, &bytes).log_err();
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
            WriteMessage::Discard => return,
        }
    }
}
