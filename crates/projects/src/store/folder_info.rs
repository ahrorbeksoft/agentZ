//! What the server reads about folders: git heads, favicons and copies' statuses.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::{CopyStatus, GitHead, ProjectId, ProjectStore};

impl ProjectStore {
    /// The branch checked out in one of [`Self::git_head_folders`], once its server has read it.
    pub fn git_head(&self, folder: &Path) -> Option<&GitHead> {
        self.git_heads.get(folder)
    }

    /// The folders whose branches are shown: projects' own folders, their worktrees and
    /// pastures, and where threads work outside their project's folder.
    pub fn git_head_folders(&self) -> impl Iterator<Item = &PathBuf> {
        self.projects
            .iter()
            .flat_map(|project| {
                std::iter::once(&project.path)
                    .chain(project.workspaces.iter().map(|workspace| &workspace.path))
            })
            .chain(
                self.threads
                    .iter()
                    .filter_map(|thread| thread.workspace.as_ref()),
            )
    }

    pub fn set_git_heads(&mut self, heads: BTreeMap<PathBuf, GitHead>) {
        if self.git_heads != heads {
            self.git_heads = heads;
            self.runtime_changed();
        }
    }

    /// One folder's branch, read again after agentZ changed it.
    pub fn set_git_head(&mut self, folder: PathBuf, head: GitHead) {
        if self.git_heads.get(&folder) != Some(&head) {
            self.git_heads.insert(folder, head);
            self.runtime_changed();
        }
    }

    /// The project's icon file on its server's machine, if any ([`ProjectsSnapshot::favicons`]).
    pub fn favicon(&self, project: ProjectId) -> Option<&Path> {
        self.favicons.get(&project).map(PathBuf::as_path)
    }

    pub fn set_favicons(&mut self, mut favicons: BTreeMap<ProjectId, PathBuf>) {
        // A project removed while its folder was read has no icon to show.
        favicons.retain(|id, _| self.project(*id).is_some());
        if self.favicons != favicons {
            self.favicons = favicons;
            self.runtime_changed();
        }
    }

    /// How the project's folder stands in git, for a project with copies on other machines
    /// ([`ProjectsSnapshot::copy_statuses`]).
    pub fn copy_status(&self, project: ProjectId) -> Option<&CopyStatus> {
        self.copy_statuses.get(&project)
    }

    pub fn set_copy_statuses(&mut self, mut statuses: BTreeMap<ProjectId, CopyStatus>) {
        statuses.retain(|id, _| self.project(*id).is_some());
        if self.copy_statuses != statuses {
            self.copy_statuses = statuses;
            self.runtime_changed();
        }
    }
}
