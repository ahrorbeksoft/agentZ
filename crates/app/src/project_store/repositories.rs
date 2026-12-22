//! What was last read of each folder's repository (New Thread's branches and checkouts), of
//! each thread's changes against its base and of a terminal thread's changes. A view opened
//! later starts with them, asking again meanwhile, instead of drawing what it doesn't know yet
//! and changing it a moment later.

use std::path::{Path, PathBuf};

use agentz_protocol::workspace::ProjectGit;
use collections::HashMap;
use projects::ThreadId;

use super::ProjectStore;
use crate::agent_view::ChangeStat;

/// What a thread's checkout changed against its base branch (`DiffScope::AgainstBase`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BaseChanges {
    pub base_ref: Option<String>,
    pub additions: usize,
    pub deletions: usize,
}

#[derive(Default)]
pub(super) struct LastRead {
    git: HashMap<PathBuf, ProjectGit>,
    base_changes: HashMap<ThreadId, BaseChanges>,
    changes: HashMap<ThreadId, ChangeStat>,
}

// Keeping these doesn't notify: only a view opened later reads them.
impl ProjectStore {
    pub(crate) fn last_git(&self, folder: &Path) -> Option<&ProjectGit> {
        self.last_read.git.get(folder)
    }

    pub(crate) fn keep_git(&mut self, folder: PathBuf, git: ProjectGit) {
        self.last_read.git.insert(folder, git);
    }

    pub(crate) fn last_base_changes(&self, thread: ThreadId) -> Option<&BaseChanges> {
        self.last_read.base_changes.get(&thread)
    }

    pub(crate) fn keep_base_changes(&mut self, thread: ThreadId, changes: BaseChanges) {
        self.last_read.base_changes.insert(thread, changes);
    }

    pub(crate) fn last_changes(&self, thread: ThreadId) -> Option<ChangeStat> {
        self.last_read.changes.get(&thread).copied()
    }

    pub(crate) fn keep_changes(&mut self, thread: ThreadId, changes: ChangeStat) {
        self.last_read.changes.insert(thread, changes);
    }
}
