//! The thread inspector's git requests: branches and commits in the folder a thread works in,
//! run off the server's task.

use std::path::PathBuf;

use agentz_protocol::{Request, Response};
use anyhow::{Context as _, Result, anyhow};
use projects::ThreadId;

use super::{ClientId, Server};
use crate::{git_actions, repositories};

impl Server {
    pub(super) fn git_request(&mut self, client: ClientId, id: u64, request: Request) {
        match request {
            Request::ListBranches { thread_id } => {
                let folder = match self.git_folder(thread_id) {
                    Ok(folder) => folder,
                    Err(error) => return self.respond(client, id, Err(error)),
                };
                self.spawn_then(
                    async move { git_actions::list_branches(&folder).await },
                    move |server, branches| {
                        let response = branches.map(|branches| Response::Branches {
                            current: branches.current,
                            base_ref: branches.base_ref,
                            branches: branches.branches,
                        });
                        server.respond(client, id, response)
                    },
                );
            }
            Request::SwitchBranch {
                thread_id,
                branch,
                create,
            } => {
                let folder = match self.git_folder(thread_id) {
                    Ok(folder) => folder,
                    Err(error) => return self.respond(client, id, Err(error)),
                };
                let shown = self
                    .projects
                    .git_head_folders()
                    .any(|shown| *shown == folder);
                let working = self.other_working_threads(thread_id);
                self.changing_folder(thread_id);
                self.spawn_then(
                    async move {
                        git_actions::refuse_switch_while_working(&folder, working).await?;
                        git_actions::switch_branch(&folder, &branch, create).await?;
                        // Read here, so the branch shows before the answer rather than at the
                        // next read of every folder's.
                        let head = shown
                            .then(|| repositories::read_git_head(&folder))
                            .flatten();
                        anyhow::Ok((folder, head))
                    },
                    move |server, switched| {
                        server.folder_changed(thread_id);
                        let switched = switched.map(|(folder, head)| {
                            if let Some(head) = head {
                                server.projects.set_git_head(folder, head);
                            }
                            Response::Ok
                        });
                        server.respond(client, id, switched)
                    },
                );
            }
            Request::GitCommit {
                thread_id,
                message,
                push,
            } => {
                let folder = match self.git_folder(thread_id) {
                    Ok(folder) => folder,
                    Err(error) => return self.respond(client, id, Err(error)),
                };
                self.changing_folder(thread_id);
                self.spawn_then(
                    async move { git_actions::commit(&folder, &message, push).await },
                    move |server, committed| {
                        server.folder_changed(thread_id);
                        let response = committed.map(|committed| Response::GitCommitted {
                            sha: committed.sha,
                            pushed: committed.pushed,
                        });
                        server.respond(client, id, response)
                    },
                );
            }
            Request::GitPush { thread_id } => self.push(client, id, thread_id),
            Request::StopGitPush { thread_id } => {
                // Dropping the push ends git's (`git::command` kills it on drop).
                if let Some(stop) = self.git_pushes.remove(&thread_id) {
                    stop.send(()).ok();
                }
                self.respond(client, id, Ok(Response::Ok))
            }
            request => self.respond(client, id, Err(anyhow!("not a git request: {request:?}"))),
        }
    }

    /// The titles and folders of the threads besides `thread_id` with a turn running or
    /// about to, for a branch switch to refuse while one works in its checkout.
    fn other_working_threads(&self, thread_id: ThreadId) -> Vec<(String, PathBuf)> {
        self.threads
            .keys()
            .filter(|other| **other != thread_id && self.has_work(**other))
            .filter_map(|other| {
                let title = self
                    .projects
                    .thread(*other)
                    .map(|thread| thread.title.clone())
                    .unwrap_or_else(|| other.0.to_string());
                Some((title, self.git_folder(*other).ok()?))
            })
            .collect()
    }

    /// Pushes the thread's branch until it's done or [`Request::StopGitPush`] ends it (t3code
    /// 2becd9857; `design/upstream-features/`, topic 8 A).
    fn push(&mut self, client: ClientId, id: u64, thread_id: ThreadId) {
        let folder = match self.git_folder(thread_id) {
            Ok(folder) => folder,
            Err(error) => return self.respond(client, id, Err(error)),
        };
        if self.git_pushes.contains_key(&thread_id) {
            let error = anyhow!("The branch is being pushed already.");
            return self.respond(client, id, Err(error));
        }
        let (stop, stopped) = tokio::sync::oneshot::channel();
        self.git_pushes.insert(thread_id, stop);
        self.spawn_then(
            async move {
                tokio::select! {
                    pushed = git_actions::push_branch(&folder) => pushed.map(|()| false),
                    // Only a stop sends; a dropped sender is the server going away.
                    Ok(()) = stopped => Ok(true),
                }
            },
            move |server, pushed| {
                server.git_pushes.remove(&thread_id);
                let response = pushed.map(|stopped| Response::GitPushed { stopped });
                server.respond(client, id, response)
            },
        );
    }

    /// Where the thread works, as for its checkpoints: a terminal thread's shell's folder.
    fn git_folder(&self, thread_id: ThreadId) -> Result<PathBuf> {
        self.terminal_folder(thread_id)
            .or_else(|| self.projects.thread_folder(thread_id))
            .context("no such thread")
    }
}
