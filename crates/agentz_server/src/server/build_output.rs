//! Deleting pastures' build output and keeping the pastures, as cow's `clean` does: Settings ›
//! Storage's Clean build output for every pasture or for one, and the cleanup rule that cleans
//! pastures whose threads have been idle a while. A pasture whose thread is working is skipped,
//! as is one where a command runs in a terminal: a build or a dev server uses the output.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use agentz_protocol::Response;
use agentz_protocol::storage::CleanupRules;
use anyhow::{Result, anyhow};
use projects::{ThreadId, WorkspaceKind};
use util::ResultExt as _;

use super::{ClientId, Server};
use crate::workspaces;

/// What cleaning each pasture freed.
pub(super) type Cleaned = Vec<(PathBuf, Result<u64>)>;

impl Server {
    pub(super) fn clean_build_output(&mut self, client: ClientId, id: u64, path: Option<PathBuf>) {
        let pastures = match &path {
            Some(path) => {
                let refusal = if !self.pastures().contains(path) {
                    Some("it's not a pasture agentZ keeps")
                } else if self.thread_works_in(path) {
                    Some("its thread is working")
                } else if self.has_command_in(path) {
                    Some("a command runs in a terminal there")
                } else if self.cleanups.removing.contains(path) {
                    Some("it's being removed")
                } else {
                    None
                };
                if let Some(refusal) = refusal {
                    return self.respond(client, id, Err(anyhow!(refusal)));
                }
                vec![path.clone()]
            }
            None => self
                .pastures()
                .into_iter()
                .filter(|path| {
                    !self.thread_works_in(path)
                        && !self.has_command_in(path)
                        && !self.cleanups.removing.contains(path)
                })
                .collect(),
        };
        self.spawn_then(clean_pastures(pastures), move |server, cleaned| {
            let failure = path.is_some().then(|| {
                cleaned
                    .iter()
                    .find_map(|(_, result)| result.as_ref().err())
                    .map(|error| anyhow!("{error:#}"))
            });
            let freed = server.build_output_cleaned(cleaned);
            let response = match failure.flatten() {
                Some(error) => Err(error),
                None => Ok(Response::BuildOutputCleaned(freed)),
            };
            server.respond(client, id, response);
        });
    }

    /// The pastures the cleanup rule cleans now: those whose threads have had no activity for
    /// as long as it says. One no thread works in has no activity to go by, and stays as it is.
    pub(super) fn idle_pastures(&self, rules: &CleanupRules) -> Vec<PathBuf> {
        let Some(after) = rules.idle_build_output.after() else {
            return Vec::new();
        };
        let now = SystemTime::now();
        self.projects
            .projects()
            .iter()
            .flat_map(|project| &project.workspaces)
            .filter(|workspace| workspace.kind == WorkspaceKind::Pasture)
            .map(|workspace| workspace.path.clone())
            .filter(|path| {
                path.exists()
                    && !self.cleanups.removing.contains(path)
                    && !self.thread_works_in(path)
                    && !self.has_command_in(path)
                    && self
                        .last_activity_in(path)
                        .is_some_and(|at| now.duration_since(at).unwrap_or_default() >= after)
            })
            .collect()
    }

    /// Takes what cleaning freed off the pastures' sizes, and has them measured again.
    pub(super) fn build_output_cleaned(&mut self, cleaned: Cleaned) -> u64 {
        let mut total = 0;
        for (path, result) in cleaned {
            match result {
                Ok(freed) => {
                    if freed > 0 {
                        log::info!("cleaned {} of build output in {}", freed, path.display());
                    }
                    total += freed;
                    if let Some(checkout) = self
                        .storage
                        .checkouts
                        .iter_mut()
                        .find(|checkout| checkout.path == path)
                    {
                        checkout.bytes = checkout.bytes.saturating_sub(freed);
                        checkout.build_bytes = 0;
                    }
                }
                Err(error) => {
                    log::warn!(
                        "couldn't clean the build output of {}: {error:#}",
                        path.display()
                    );
                }
            }
        }
        self.measure_checkouts_again();
        total
    }

    /// Every pasture: its project's, or one a removed project left.
    fn pastures(&self) -> Vec<PathBuf> {
        let mut pastures: Vec<PathBuf> = self
            .projects
            .projects()
            .iter()
            .flat_map(|project| &project.workspaces)
            .filter(|workspace| workspace.kind == WorkspaceKind::Pasture)
            .map(|workspace| workspace.path.clone())
            .chain(
                self.storage
                    .checkouts
                    .iter()
                    .filter(|checkout| checkout.kind == WorkspaceKind::Pasture)
                    .map(|checkout| checkout.path.clone()),
            )
            .filter(|path| path.exists())
            .collect();
        pastures.sort();
        pastures.dedup();
        pastures
    }

    /// The threads working in the folder, with their subthreads.
    fn threads_in(&self, path: &Path) -> Vec<ThreadId> {
        let mut threads = self.projects.threads_in_folder(path);
        for thread_id in self.workspace_users(path) {
            threads.extend(self.projects.thread_and_subthreads(thread_id));
        }
        threads
    }

    fn thread_works_in(&self, path: &Path) -> bool {
        self.threads_in(path)
            .into_iter()
            .any(|thread_id| self.needs_agent(thread_id) || self.has_workspace_setup(thread_id))
    }

    /// The last activity of a thread working in the folder.
    fn last_activity_in(&self, path: &Path) -> Option<SystemTime> {
        self.threads_in(path)
            .into_iter()
            .filter_map(|thread_id| self.projects.thread(thread_id))
            .filter_map(|thread| thread.last_activity_at.or(thread.created_at))
            .max()
    }
}

/// Cleans each pasture on a blocking thread.
pub(super) async fn clean_pastures(pastures: Vec<PathBuf>) -> Cleaned {
    if pastures.is_empty() {
        return Vec::new();
    }
    tokio::task::spawn_blocking(move || {
        pastures
            .into_iter()
            .map(|path| {
                let result = workspaces::clean_build_output(&path);
                (path, result)
            })
            .collect()
    })
    .await
    .log_err()
    .unwrap_or_default()
}
