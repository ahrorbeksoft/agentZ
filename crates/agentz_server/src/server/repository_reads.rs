//! Reading projects' repositories and the branches checked out where projects and threads
//! work, in the background, so a change made outside agentZ shows soon.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Instant;

use util::ResultExt as _;

use crate::repositories::{self};

use super::Server;

impl Server {
    /// Looks up the repository of each project whose last lookup is stale. A lookup git
    /// couldn't answer keeps the repository the project had: dropping it would take the
    /// project out of its combined project, and other machines' agents would lose its
    /// checkout here.
    pub(super) fn refresh_repositories(&mut self) {
        let paths = self
            .projects
            .projects()
            .iter()
            .map(|project| project.path.clone());
        for path in self.repository_checks.take_due(paths, Instant::now()) {
            let resolved = repositories::resolve(path.clone());
            self.spawn_then(resolved, move |server, resolved| {
                server.repository_checks.finish(
                    path.clone(),
                    matches!(resolved, Ok(Some(_))),
                    Instant::now(),
                );
                let repository = match resolved {
                    Ok(repository) => repository,
                    Err(error) => {
                        log::warn!(
                            "couldn't look up {}'s repository: {error:#}",
                            path.display()
                        );
                        return;
                    }
                };
                let project = server
                    .projects
                    .projects()
                    .iter()
                    .find(|project| project.path == path)
                    .map(|project| project.id);
                if let Some(project) = project {
                    server.projects.set_project_repository(project, repository);
                }
            });
        }
    }

    /// Reads the branch checked out in each folder projects and threads work in.
    pub(super) fn refresh_git_heads(&mut self) {
        if self.reading_git_heads {
            return;
        }
        self.reading_git_heads = true;
        let folders: BTreeSet<PathBuf> = self.projects.git_head_folders().cloned().collect();
        let read = self.runtime.spawn_blocking(move || {
            let heads = folders
                .iter()
                .filter_map(|folder| Some((folder.clone(), repositories::read_git_head(folder)?)))
                .collect();
            (folders, heads)
        });
        self.spawn_then(read, |server, read| {
            server.reading_git_heads = false;
            if let Some((folders, heads)) = read.log_err() {
                server.git_head_folders = folders;
                server.projects.set_git_heads(heads);
            }
        });
    }

    /// Reads the branches at once when a project, worktree, pasture or thread works in a folder
    /// that wasn't read yet.
    pub(super) fn refresh_new_git_heads(&mut self) {
        // This runs after every burst of an agent's output, and a new folder comes only with a
        // change to what's saved.
        let revision = self.projects.saved_revision();
        if self.git_head_folders_checked == Some(revision) {
            return;
        }
        let has_new_folder = self
            .projects
            .git_head_folders()
            .any(|folder| !self.git_head_folders.contains(folder));
        if has_new_folder {
            // Asked again next time: another read may be running, which hasn't this folder.
            self.refresh_git_heads();
        } else {
            self.git_head_folders_checked = Some(revision);
        }
    }
}
