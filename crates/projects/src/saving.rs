//! Writing state files: debounced on their own thread, durably, and in order.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use serde::Serialize;
use util::ResultExt as _;

pub(super) const SAVE_DEBOUNCE: Duration = Duration::from_millis(200);
/// How long a state that couldn't be written, as on a full disk, waits for the next try.
pub(super) const RETRY_AFTER: Duration = if cfg!(test) {
    Duration::from_millis(100)
} else {
    Duration::from_secs(10)
};

/// Writes a state as JSON on its own thread, once changes have paused for [`SAVE_DEBOUNCE`].
/// One that couldn't be written is kept and tried again every [`RETRY_AFTER`] until it is, or
/// a newer one takes its place. Dropping it writes any pending state before returning, so
/// nothing is lost on quit.
pub struct Saver<T> {
    sender: Option<mpsc::Sender<SaverMessage<T>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

enum SaverMessage<T> {
    Save(T),
    /// Write without waiting for [`SAVE_DEBOUNCE`], without blocking the caller.
    SaveNow(T),
    /// Write what's pending now, then answer whether the state last asked for is on disk.
    Flush(mpsc::Sender<bool>),
    /// Stop without writing what's pending.
    Discard,
}

/// The state on its way to disk, on the saver's thread.
struct Pending<T> {
    path: PathBuf,
    state: Option<T>,
    /// When to try again, after the last write failed.
    retry_at: Option<Instant>,
}

impl<T: Serialize> Pending<T> {
    /// Tries to write it, whatever the wait, and says whether the state last asked for is on
    /// disk.
    fn write(&mut self) -> bool {
        let Some(state) = &self.state else {
            return true;
        };
        match write_state(&self.path, state) {
            Ok(()) => {
                if self.retry_at.take().is_some() {
                    log::info!("{} is saved again", self.path.display());
                }
                self.state = None;
                true
            }
            Err(error) => {
                // Said once for as long as it fails, not at every try.
                if self.retry_at.is_none() {
                    log::error!("saving, which is tried again: {error:#}");
                }
                self.retry_at = Some(Instant::now() + RETRY_AFTER);
                false
            }
        }
    }

    /// How long until it's written by itself, `debounce` after the last change: `None` with
    /// nothing to write.
    fn due_in(&self, debounce: Duration) -> Option<Duration> {
        self.state.as_ref()?;
        Some(self.retry_at.map_or(debounce, |retry_at| {
            retry_at.saturating_duration_since(Instant::now())
        }))
    }
}

impl<T: Serialize + Send + 'static> Saver<T> {
    pub fn new(state_path: PathBuf, thread_name: &str) -> Self {
        Self::with_debounce(state_path, thread_name, SAVE_DEBOUNCE)
    }

    pub(super) fn with_debounce(
        state_path: PathBuf,
        thread_name: &str,
        debounce: Duration,
    ) -> Self {
        let (sender, receiver) = mpsc::channel::<SaverMessage<T>>();
        let thread = std::thread::Builder::new()
            .name(thread_name.into())
            .spawn(move || {
                let mut pending = Pending {
                    path: state_path,
                    state: None,
                    retry_at: None,
                };
                loop {
                    let message = match pending.due_in(debounce) {
                        Some(due_in) => receiver.recv_timeout(due_in),
                        None => receiver
                            .recv()
                            .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
                    };
                    match message {
                        Ok(SaverMessage::Save(state)) => pending.state = Some(state),
                        Ok(SaverMessage::SaveNow(state)) => {
                            pending.state = Some(state);
                            loop {
                                match receiver.try_recv() {
                                    Ok(
                                        SaverMessage::Save(newer) | SaverMessage::SaveNow(newer),
                                    ) => {
                                        pending.state = Some(newer);
                                    }
                                    Ok(SaverMessage::Flush(done)) => {
                                        done.send(pending.write()).ok();
                                    }
                                    Ok(SaverMessage::Discard) => return,
                                    Err(_) => break,
                                }
                            }
                            pending.write();
                        }
                        Ok(SaverMessage::Flush(done)) => {
                            done.send(pending.write()).ok();
                        }
                        Ok(SaverMessage::Discard) => return,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            pending.write();
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            pending.write();
                            return;
                        }
                    }
                }
            })
            .log_err();
        Self {
            sender: thread.is_some().then_some(sender),
            thread,
        }
    }

    pub fn save(&self, state: T) {
        if let Some(sender) = &self.sender {
            sender.send(SaverMessage::Save(state)).log_err();
        }
    }

    /// Writes `state` on the saver thread without waiting for [`SAVE_DEBOUNCE`], and returns
    /// without waiting for disk I/O.
    pub fn save_now(&self, state: T) {
        if let Some(sender) = &self.sender {
            sender.send(SaverMessage::SaveNow(state)).log_err();
        }
    }

    /// Writes the pending state now, one that couldn't be written included, and returns once
    /// that's done: whether everything asked for is on disk.
    pub fn flush(&self) -> bool {
        self.flush_later()()
    }

    /// As [`Self::flush`], waiting in what it returns, which can go to another thread.
    pub fn flush_later(&self) -> impl FnOnce() -> bool + Send + use<T> {
        let (done, written) = mpsc::channel();
        let is_asked = self
            .sender
            .as_ref()
            .is_some_and(|sender| sender.send(SaverMessage::Flush(done)).log_err().is_some());
        move || is_asked && written.recv().log_err().unwrap_or_default()
    }

    /// Stops saving, dropping what's pending: another process owns the file now.
    pub fn discard(mut self) {
        if let Some(sender) = self.sender.take() {
            sender.send(SaverMessage::Discard).log_err();
        }
    }
}

impl<T> Drop for Saver<T> {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::error!("a saver thread panicked");
        }
    }
}

/// Reads a state [`Saver`] wrote, or `None` when there's none yet.
pub fn read_state<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error).with_context(|| format!("reading {}", path.display()));
        }
    };
    let state =
        serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", path.display()))?;
    Ok(Some(state))
}

/// Writes `state` as [`read_state`] reads it, replacing the file whole.
pub fn write_state(path: &Path, state: &impl Serialize) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let json = serde_json::to_vec_pretty(state)?;
    write_durably(path, &path.with_extension("json.tmp"), |file| {
        file.write_all(&json)
    })
}

/// Replaces `path` as herdr saves its state: `write` fills `temporary`, beside it, which is
/// synced to disk before it's renamed into place, and the folder is synced after. A crash or
/// power loss then leaves the old file or the whole new one, never a rename whose contents
/// weren't written yet. A failed write removes `temporary`.
pub fn write_durably(
    path: &Path,
    temporary: &Path,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> Result<()> {
    replace_file(path, temporary, |file| {
        write(file)?;
        file.sync_all()
    })?;
    sync_folder_of(path)
}

/// Replaces `path` as [`write_durably`] does, without having the disk write it now: a power
/// loss can leave a file that can't be read, so it's for a copy that can do without.
pub fn replace_file(
    path: &Path,
    temporary: &Path,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> Result<()> {
    let written = std::fs::File::create(temporary)
        .and_then(|mut file| {
            // Only its owner reads what agentZ saves: agents' settings and MCP servers keep
            // API keys. Set before anything is written, and on a temporary file a crash left.
            #[cfg(unix)]
            file.set_permissions(
                <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o600),
            )?;
            write(&mut file)
        })
        .with_context(|| format!("writing {}", temporary.display()))
        .and_then(|()| {
            std::fs::rename(temporary, path)
                .with_context(|| format!("replacing {}", path.display()))
        });
    if let Err(error) = written {
        match std::fs::remove_file(temporary) {
            Ok(()) => {}
            Err(removing) if removing.kind() == std::io::ErrorKind::NotFound => {}
            Err(removing) => log::warn!("removing {}: {removing}", temporary.display()),
        }
        return Err(error);
    }
    Ok(())
}

/// Writes of one file from background tasks, one at a time and in the order they were asked
/// for: a write that a newer one overtook is skipped. Two at once would share
/// [`write_durably`]'s temporary file, and the older could land last, or inside the newer.
#[derive(Default)]
pub struct OrderedWrites {
    asked: u64,
    written: Arc<Mutex<u64>>,
}

impl OrderedWrites {
    /// The next write's turn, to make on another thread.
    pub fn next(&mut self) -> OrderedWrite {
        self.asked += 1;
        OrderedWrite {
            turn: self.asked,
            written: self.written.clone(),
        }
    }
}

pub struct OrderedWrite {
    turn: u64,
    written: Arc<Mutex<u64>>,
}

impl OrderedWrite {
    pub fn write(self, write: impl FnOnce() -> Result<()>) -> Result<()> {
        let mut written = self
            .written
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *written > self.turn {
            return Ok(());
        }
        *written = self.turn;
        write()
    }
}

/// Syncs the folder `path` is in, so what was renamed into it is on disk too.
pub fn sync_folder_of(path: &Path) -> Result<()> {
    let Some(folder) = path.parent() else {
        return Ok(());
    };
    match std::fs::File::open(folder).and_then(|folder| folder.sync_all()) {
        Ok(()) => Ok(()),
        // Some file systems can't sync a folder (herdr's `directory_sync_unsupported`).
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::Unsupported
                    | std::io::ErrorKind::InvalidInput
                    | std::io::ErrorKind::PermissionDenied
            ) =>
        {
            Ok(())
        }
        Err(error) => Err(error).with_context(|| format!("syncing {}", folder.display())),
    }
}
