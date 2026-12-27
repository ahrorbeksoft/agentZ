//! Workspace mode's shells become terminal threads the first time a server without the mode
//! starts, so none is lost: handed over by the server before, still running, or started again
//! from `spaces.json`, with the agent CLIs that ran in them resumed as terminal threads' are.

use std::path::PathBuf;

use agentz_protocol::terminal::{TerminalCommand, TerminalKey};
use anyhow::Context as _;
use collections::HashMap;
use projects::{ProjectId, ThreadId};
use util::ResultExt as _;

use super::Server;
use super::terminal_requests::folder_title;
use crate::workspace_shells::{self, SavedShells, WorkspaceShell};

/// What's left to do for the shells once this server owns the state.
pub(super) struct KeptShells {
    /// `spaces.json`, unless it can't be read or there's none.
    saved: Option<PathBuf>,
    /// Those the server before didn't hand over, and threads' own terminals that were in panes.
    to_start: Vec<TerminalKey>,
}

impl Server {
    /// Adds a terminal thread for each shell, `running` being the panes whose terminals the
    /// server before hands over, with where each was last seen. Returns each pane's thread.
    pub(super) fn keep_workspace_shells(
        &mut self,
        running: Vec<(u64, Option<PathBuf>)>,
    ) -> HashMap<u64, ThreadId> {
        let path = self.data_dir.join("spaces.json");
        let (has_saved, mut saved) = match workspace_shells::load(&path) {
            Ok(Some(saved)) => (true, saved),
            Ok(None) => {
                if running.is_empty() {
                    self.projects.forget_workspace_shells();
                    self.terminals.sessions.forget_panes();
                }
                (false, SavedShells::default())
            }
            // It stays, for the user to look into.
            Err(error) => {
                log::error!(
                    "Workspace mode's shells can't be read, so the file stays where it is: \
                     {error:#}"
                );
                (false, SavedShells::default())
            }
        };
        // A running shell is kept whether or not the file has it.
        let unsaved = running
            .iter()
            .filter(|(pane, _)| !saved.shells.iter().any(|shell| shell.pane == *pane))
            .map(|(pane, folder)| {
                let folder = folder.clone().unwrap_or_default();
                WorkspaceShell {
                    pane: *pane,
                    folders: [folder.clone(), folder],
                    command: None,
                    name: None,
                }
            })
            .collect::<Vec<_>>();
        saved.shells.extend(unsaved);

        let mut threads = HashMap::default();
        let mut to_start = saved.thread_terminals;
        for shell in saved.shells {
            let pane = shell.pane;
            let seen_in = running
                .iter()
                .find(|(running, _)| *running == pane)
                .map(|(_, folder)| folder.clone());
            let is_running = seen_in.is_some();
            // Kept already by a server that ended before it removed the file.
            let kept = self.projects.workspace_shell(pane);
            let thread_id = match kept {
                Some(thread_id) if self.projects.thread(thread_id).is_some() => thread_id,
                // Closed since.
                Some(_) if !is_running => continue,
                _ => match self.add_workspace_shell(shell, seen_in.flatten()) {
                    Some(thread_id) => thread_id,
                    None => continue,
                },
            };
            let key = TerminalKey::Thread(thread_id);
            self.terminals.sessions.move_pane(pane, key.clone());
            if !is_running {
                to_start.push(key);
            }
            threads.insert(pane, thread_id);
        }
        if has_saved || !threads.is_empty() {
            log::info!(
                "kept {} of Workspace mode's shells as terminal threads",
                threads.len()
            );
            self.kept_shells = Some(KeptShells {
                saved: has_saved.then_some(path),
                to_start,
            });
        }
        threads
    }

    /// The thread New Thread's Terminal would make in the shell's folder, under the user's name
    /// for it. In no project's folder, it belongs to none.
    fn add_workspace_shell(
        &mut self,
        shell: WorkspaceShell,
        seen_in: Option<PathBuf>,
    ) -> Option<ThreadId> {
        let folder = shell
            .folders
            .into_iter()
            .find(|folder| folder.is_dir())
            .unwrap_or_else(|| util::paths::home_dir().clone());
        let folder = dunce::canonicalize(&folder).unwrap_or(folder);
        let project = projects::project_at(self.projects.projects(), &folder)
            .map(|project| (project.id, project.path == folder));
        let (project_id, workspace) = match project {
            Some((project_id, true)) => (project_id, None),
            Some((project_id, false)) => (project_id, Some(folder.clone())),
            None => (ProjectId::WORKSPACES, Some(folder.clone())),
        };
        let command = shell.command.filter(|command| !command.trim().is_empty());
        let is_shell = command.is_none();
        let thread_id = self.projects.add_workspace_shell(
            shell.pane,
            project_id,
            TerminalCommand { command },
        )?;
        self.projects.set_thread_workspace(thread_id, workspace);
        if is_shell {
            let folder = seen_in.unwrap_or(folder);
            self.projects
                .rename_thread(thread_id, folder_title(&folder));
        }
        if let Some(name) = shell.name {
            self.projects.set_custom_title(thread_id, name);
        }
        Some(thread_id)
    }

    /// Starts the shells that weren't handed over, and drops `spaces.json` once the threads are
    /// on disk. Only once the server before has let go of what it handed over: until then it may
    /// carry on with its workspaces.
    pub(super) fn finish_keeping_shells(&mut self) {
        let Some(kept) = self.kept_shells.take() else {
            return;
        };
        for key in kept.to_start {
            let has_thread = key
                .thread_id()
                .is_some_and(|thread_id| self.projects.thread(thread_id).is_some());
            // Those that resume their agents start one after another.
            if has_thread && !self.is_resume_pending(&key) {
                self.ensure_terminal(&key).log_err();
            }
        }
        let Some(saved) = kept.saved else {
            return;
        };
        if !self.projects.flush_saves() || !self.terminals.sessions.flush_saves() {
            log::error!(
                "Workspace mode's shells couldn't be saved as threads, so {} stays",
                saved.display()
            );
            return;
        }
        let removed =
            std::fs::remove_file(&saved).with_context(|| format!("removing {}", saved.display()));
        if removed.log_err().is_some() {
            self.terminals.sessions.forget_panes();
        }
    }
}
