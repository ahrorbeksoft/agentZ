//! Which finished turns this client has displayed (`viewed.json`, one per machine), what makes
//! a finished thread read, and Mark Unread, which puts one back (t3code's `markThreadUnread`).

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::PathBuf;
use std::time::SystemTime;

use anyhow::{Context as _, Result};
use gpui::{AppContext as _, Context};
use projects::ThreadId;
use util::ResultExt as _;

use super::ProjectStore;
use crate::machines::MachineId;

impl ProjectStore {
    /// Records that this client displayed the thread's latest completion. A thread that woke
    /// from a snooze is no longer marked once it's seen, as t3code's visit clears it.
    pub fn mark_viewed(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        if self.store.has_thread_woken(id, SystemTime::now()) {
            self.wake_thread(id, cx);
        }
        let Some(completed_at) = self.store.thread(id).and_then(|thread| thread.completed_at)
        else {
            return;
        };
        if self.viewed.get(&id.0) == Some(&completed_at) {
            return;
        }
        self.viewed.insert(id.0, completed_at);
        self.viewed
            .retain(|id, _| self.store.thread(ThreadId(*id)).is_some());
        self.save_viewed(cx);
        cx.notify();
    }

    /// Whether Mark Unread applies: the thread's turn finished, it's been seen, and nothing
    /// else is going on in it. t3code offers it for a completed run.
    pub fn can_mark_unread(&self, id: ThreadId) -> bool {
        self.store
            .thread(id)
            .is_some_and(|thread| thread.completed_at.is_some() && thread.terminal.is_none())
            && self.thread_status(id).is_none()
    }

    /// Makes the thread's finished turn unseen again, as if it hadn't been opened since.
    pub fn mark_unread(&mut self, id: ThreadId, cx: &mut Context<Self>) {
        if !self.can_mark_unread(id) {
            return;
        }
        self.viewed.remove(&id.0);
        self.save_viewed(cx);
        cx.notify();
    }

    fn save_viewed(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.viewed_path.clone() {
            let viewed = self.viewed.clone();
            let write = self.viewed_writes.next();
            self._save_viewed = Some(cx.background_spawn(async move {
                write.write(|| write_viewed(&path, &viewed)).log_err();
            }));
        }
    }

    /// Whether the thread's finished turn is one this client hasn't displayed.
    pub(super) fn is_completion_unseen(&self, id: ThreadId, completed_at: SystemTime) -> bool {
        self.viewed
            .get(&id.0)
            .is_none_or(|viewed| *viewed < completed_at)
    }
}

/// Where the machine's read state is kept. Tests keep theirs in memory: the data directory is
/// the user's own unless `AGENTZ_DATA_DIR` says otherwise.
pub(super) fn viewed_path(machine: MachineId) -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    Some(match machine {
        MachineId::Local => paths::data_dir().join("viewed.json"),
        MachineId::Remote(_) => paths::data_dir()
            .join("machines")
            .join(format!("viewed-{}.json", machine.slug())),
    })
}

pub(super) fn read_viewed(path: &std::path::Path) -> Result<BTreeMap<u64, SystemTime>> {
    match std::fs::read(path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", path.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

fn write_viewed(path: &std::path::Path, viewed: &BTreeMap<u64, SystemTime>) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let json = serde_json::to_vec(viewed)?;
    projects::write_durably(path, &path.with_extension("json.tmp"), |file| {
        file.write_all(&json)
    })
}
