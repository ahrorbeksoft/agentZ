//! The folder a terminal thread's shell is in: its branch, and checkpoints of its turns.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use agent_thread::TurnPoint;
use agentz_protocol::terminal::TerminalKey;
use futures::StreamExt as _;
use futures::channel::mpsc;
use projects::{TerminalFolder, ThreadId};

use crate::checkpoints::Checkpoints;
use crate::folder_git::{self, FolderGit};
use crate::server::{Input, Server};

/// A checkpoint of a terminal thread's folder, and what to do on the server once it's taken.
pub(super) struct CheckpointJob {
    checkpoints: Checkpoints,
    point: TurnPoint,
    then: Option<Box<dyn FnOnce(&mut Server) + Send>>,
}

impl Server {
    /// The folder a terminal thread's shell is in, as last seen.
    pub(in crate::server) fn terminal_folder(&self, thread_id: ThreadId) -> Option<PathBuf> {
        self.terminals
            .running
            .get(&TerminalKey::Thread(thread_id))
            .and_then(|running| running.folder.clone())
            .or_else(|| {
                let folder = self.projects.terminal_folder(thread_id)?;
                Some(folder.path.clone())
            })
    }

    /// Queues a checkpoint of a terminal thread's folder, then runs `then` on the server. A
    /// deleted thread gets none.
    pub(super) fn take_terminal_checkpoint(
        &mut self,
        thread_id: ThreadId,
        point: TurnPoint,
        then: Option<Box<dyn FnOnce(&mut Server) + Send>>,
    ) {
        let checkpoints = self
            .projects
            .thread(thread_id)
            .and_then(|_| self.checkpoints(thread_id))
            .map(Checkpoints::without_turn_starts);
        let Some(checkpoints) = checkpoints else {
            if let Some(then) = then {
                then(self);
            }
            return;
        };
        let queue = self
            .terminals
            .checkpoint_queues
            .entry(thread_id)
            .or_insert_with(|| {
                let (queue, mut jobs) = mpsc::unbounded::<CheckpointJob>();
                let inputs = self.inputs.clone();
                self.runtime.spawn(async move {
                    while let Some(job) = jobs.next().await {
                        job.checkpoints.on_turn(job.point).await;
                        if let Some(then) = job.then {
                            inputs.unbounded_send(Input::Run(then)).ok();
                        }
                    }
                });
                queue
            });
        let job = CheckpointJob {
            checkpoints,
            point,
            then,
        };
        if let Err(error) = queue.unbounded_send(job)
            && let Some(then) = error.into_inner().then
        {
            then(self);
        }
    }

    /// Looks up the branch of the folder a terminal thread is in, and shows the folder with it
    /// once known. A folder that's been left by then is dropped.
    pub(in crate::server) fn refresh_terminal_folder(
        &mut self,
        thread_id: ThreadId,
        path: PathBuf,
    ) {
        let lookup = path.clone();
        self.spawn_then(
            async move { folder_git::folder_git(&lookup).await },
            move |server, git| server.set_terminal_folder_git(thread_id, path, git),
        );
    }

    /// The branches of the folders terminal threads are in, which change without the terminal
    /// noticing (a checkout in another window). Only an app shows them, so nothing is read
    /// while none is open (one opening reads them at once), and one read at a time, each folder
    /// once however many threads are in it. git is asked only where another commit or branch
    /// is checked out since.
    pub(crate) fn refresh_terminal_folders(&mut self) {
        if self.reading_terminal_folders || !self.has_session_subscribers() {
            return;
        }
        let folders: Vec<(ThreadId, PathBuf)> = self
            .projects
            .terminal_folders()
            .map(|(thread_id, folder)| (thread_id, folder.path.clone()))
            .collect();
        if folders.is_empty() {
            return;
        }
        self.reading_terminal_folders = true;
        let known = std::mem::take(&mut self.terminal_folder_gits);
        let read = async move {
            let paths: BTreeSet<PathBuf> =
                folders.iter().map(|(_, folder)| folder.clone()).collect();
            let mut gits = BTreeMap::new();
            for folder in paths {
                let git = folder_git::folder_git_since(&folder, known.get(&folder)).await;
                if let Some(git) = git {
                    gits.insert(folder, git);
                }
            }
            (folders, gits)
        };
        self.spawn_then(read, |server, (folders, gits)| {
            server.reading_terminal_folders = false;
            for (thread_id, folder) in folders {
                let git = gits.get(&folder).map(|(_, git)| git.clone());
                server.set_terminal_folder_git(thread_id, folder, git);
            }
            server.terminal_folder_gits = gits;
        });
    }

    #[cfg(test)]
    pub(crate) fn is_reading_terminal_folders(&self) -> bool {
        self.reading_terminal_folders
    }

    fn set_terminal_folder_git(
        &mut self,
        thread_id: ThreadId,
        path: PathBuf,
        git: Option<FolderGit>,
    ) {
        let is_current = self
            .terminals
            .running
            .get(&TerminalKey::Thread(thread_id))
            .is_some_and(|running| running.folder.as_ref() == Some(&path));
        if is_current {
            self.projects.set_terminal_folder(
                thread_id,
                Some(TerminalFolder {
                    display_path: Some(home_relative(&path)),
                    path,
                    is_repository: git.is_some(),
                    repository: git.as_ref().and_then(|git| git.repository.clone()),
                    branch: git.and_then(|git| git.branch),
                }),
            );
        }
    }
}

/// The path with home written as `~`.
pub(in crate::server) fn home_relative(path: &Path) -> String {
    let home = util::paths::home_dir();
    match path.strip_prefix(home.as_path()) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::home_relative;

    #[test]
    fn paths_under_home_start_with_a_tilde() {
        let home = util::paths::home_dir();
        assert_eq!(home_relative(home.as_path()), "~");
        assert_eq!(home_relative(&home.join("projects/api")), "~/projects/api");
        assert_eq!(home_relative(Path::new("/tmp")), "/tmp");
    }
}
