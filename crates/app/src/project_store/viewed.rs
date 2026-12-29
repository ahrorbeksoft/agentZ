//! Which finished turns this client has displayed (`viewed.json`, one per machine), what makes
//! a finished thread read, and Mark Unread, which puts one back (t3code's `markThreadUnread`).

use std::collections::BTreeMap;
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
        // Offline, the mark stays until it's seen with the machine there to hear it.
        if self.store.has_thread_woken(id, crate::clock::now()) && self.takes_changes(cx) {
            self.wake_thread(id, cx);
        }
        let Some(completed_at) = self.store.thread(id).and_then(|thread| thread.completed_at)
        else {
            return;
        };
        if self.viewed.get(&id.0) == Some(&completed_at) {
            return;
        }
        // Only the threads gone from those held here: another tab may know a newer one.
        let gone: Vec<u64> = self
            .viewed
            .keys()
            .copied()
            .filter(|id| self.store.thread(ThreadId(*id)).is_none())
            .collect();
        self.read_newest_viewed();
        self.viewed.insert(id.0, completed_at);
        self.viewed.retain(|id, _| !gone.contains(id));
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
        self.read_newest_viewed();
        self.viewed.remove(&id.0);
        self.save_viewed(cx);
        cx.notify();
    }

    /// Takes over what another tab of the web app saw since, before a change here is saved
    /// with it. It isn't added to what's held: that would undo a Mark Unread there.
    fn read_newest_viewed(&mut self) {
        if self.shares_viewed
            && let Some(path) = &self.viewed_path
            && let Some(viewed) = read_viewed(path).log_err().flatten()
        {
            self.viewed = viewed;
        }
    }

    fn save_viewed(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.viewed_path.clone() {
            if self.shares_viewed {
                // At once, as the next change starts from what's stored. When that fails (the
                // browser has no room), what's held is the one to go by.
                self.shares_viewed = write_viewed(&path, &self.viewed).log_err().is_some();
                return;
            }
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

/// `None` when nothing was seen yet.
pub(super) fn read_viewed(path: &std::path::Path) -> Result<Option<BTreeMap<u64, SystemTime>>> {
    let Some(bytes) = crate::storage::read(path)? else {
        return Ok(None);
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .with_context(|| format!("parsing {}", path.display()))
}

fn write_viewed(path: &std::path::Path, viewed: &BTreeMap<u64, SystemTime>) -> Result<()> {
    let json = serde_json::to_vec(viewed)?;
    crate::storage::write(path, &json)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui::{Entity, TestAppContext, WeakEntity};

    use super::*;

    /// Two tabs of the web app save what each saw or marked unread to what the other saved:
    /// a thread seen in the first stays seen, one marked unread there stays unread, and one
    /// the second hasn't heard of yet is left alone.
    #[gpui::test]
    fn two_tabs_keep_what_each_other_saw(cx: &mut TestAppContext) {
        cx.update(crate::init_for_test);
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("viewed.json");
        let project_folder = tempfile::tempdir().expect("a temporary folder");
        let mut store = projects::ProjectStore::load(None).expect("loads");
        let project = store.add_project(project_folder.path().to_path_buf());
        let ids: Vec<ThreadId> = (0..3)
            .map(|_| store.add_thread(project, "Thread", None).expect("a thread"))
            .collect();
        let mut snapshot = store.snapshot();
        for thread in &mut snapshot.threads {
            thread.completed_at = Some(crate::clock::now());
        }
        let open_tab = |path: &Path, cx: &mut TestAppContext| -> Entity<ProjectStore> {
            cx.new(|cx| {
                let mut tab = ProjectStore::new(MachineId::Local, WeakEntity::new_invalid());
                tab.viewed_path = Some(path.to_path_buf());
                tab.shares_viewed = true;
                tab.set_snapshot(snapshot.clone(), cx);
                tab
            })
        };
        let first = open_tab(&path, cx);
        first.update(cx, |tab, cx| tab.mark_viewed(ids[0], cx));
        let second = open_tab(&path, cx);
        second.update(cx, |tab, cx| tab.mark_viewed(ids[1], cx));
        first.update(cx, |tab, cx| {
            // A thread this tab has and the second hasn't heard of yet.
            let mut held = read_viewed(&path).expect("parses").expect("is there");
            held.insert(99, crate::clock::now());
            write_viewed(&path, &held).expect("writes");
            tab.mark_unread(ids[0], cx);
        });
        second.update(cx, |tab, cx| tab.mark_viewed(ids[2], cx));

        let saved = read_viewed(&path).expect("parses").expect("is there");
        assert_eq!(
            saved.keys().copied().collect::<Vec<_>>(),
            [ids[1].0, ids[2].0, 99]
        );
    }
}
