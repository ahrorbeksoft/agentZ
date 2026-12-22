//! What was last read of each folder's repository (New Thread's branches and checkouts). A
//! view opened later starts with it, asking again meanwhile, instead of drawing what it
//! doesn't know yet and changing it a moment later.

use std::path::{Path, PathBuf};

use agentz_protocol::workspace::ProjectGit;
use collections::HashMap;

use super::ProjectStore;

#[derive(Default)]
pub(super) struct LastRead {
    git: HashMap<PathBuf, ProjectGit>,
}

// Keeping these doesn't notify: only a view opened later reads them.
impl ProjectStore {
    pub(crate) fn last_git(&self, folder: &Path) -> Option<&ProjectGit> {
        self.last_read.git.get(folder)
    }

    pub(crate) fn keep_git(&mut self, folder: PathBuf, git: ProjectGit) {
        self.last_read.git.insert(folder, git);
    }
}
