//! A thread's checkpoints, taken as its turns start and end: the diff of what it changed, and
//! restoring its files to before a turn.

use std::path::PathBuf;

use agentz_protocol::diff::{DiffScope, RestoreAvailability, ThreadDiff};
use agentz_protocol::{ErrorResponse, Response, ServerMessage};
use anyhow::{Context as _, Result};
use projects::ThreadId;
use util::ResultExt as _;

use crate::checkpoints::{Checkpoints, RawDiff, Undo};

use super::{ClientId, Input, Server};

impl Server {
    /// The thread's checkpoints, in the folder it works in: a terminal thread's are where its
    /// shell is, as the agent CLIs it runs work there.
    pub(super) fn checkpoints(&self, thread_id: ThreadId) -> Option<Checkpoints> {
        Some(Checkpoints::new(
            self.terminal_folder(thread_id)
                .or_else(|| self.projects.thread_folder(thread_id))?,
            &self.machine.id,
            thread_id,
        ))
    }

    /// A checkpoint is the whole folder, so restoring is only for a thread alone in its own
    /// worktree or pasture, with its own subthreads (t3code's isolation rule).
    pub(super) fn restore_availability(&self, thread_id: ThreadId) -> RestoreAvailability {
        let Some(folder) = self.projects.thread_folder(thread_id) else {
            return RestoreAvailability::Unavailable("There's no such thread.".into());
        };
        let Some(workspace) = self.projects.thread_workspace(thread_id) else {
            return RestoreAvailability::Unavailable(
                "Restoring files needs a thread in its own worktree or pasture. The project's \
                 folder may hold changes from other threads and from you."
                    .into(),
            );
        };
        let is_shared = self
            .projects
            .threads_in_folder(&folder)
            .into_iter()
            .any(|other| other != thread_id && self.projects.root_thread(other) != thread_id);
        if is_shared {
            return RestoreAvailability::Unavailable(format!(
                "Another thread works in this {} too, so its files may hold that thread's \
                 changes.",
                workspace.kind.label().to_lowercase()
            ));
        }
        RestoreAvailability::Available
    }

    /// The thread's checkpoints, for putting its files back now: not while a turn runs there, a
    /// subthread's included, which would be writing them.
    pub(super) fn checkpoints_for_restore(&self, thread_id: ThreadId) -> Result<Checkpoints> {
        if let RestoreAvailability::Unavailable(reason) = self.restore_availability(thread_id) {
            anyhow::bail!(reason);
        }
        let checkpoints = self.checkpoints(thread_id).context("no such thread")?;
        let folder = self
            .projects
            .thread_folder(thread_id)
            .context("no such thread")?;
        anyhow::ensure!(
            !self
                .projects
                .threads_in_folder(&folder)
                .into_iter()
                .any(|thread| self.projects.is_thread_working(thread)),
            "a turn is running there; wait for it to end, or stop it"
        );
        Ok(checkpoints)
    }

    pub(super) fn restore_checkpoint(
        &mut self,
        client: ClientId,
        id: u64,
        thread_id: ThreadId,
        scope: DiffScope,
    ) {
        let checkpoints = match self.checkpoints_for_restore(thread_id) {
            Ok(checkpoints) => checkpoints,
            Err(error) => return self.respond(client, id, Err(error)),
        };
        self.changing_folder(thread_id);
        self.spawn_then(
            async move {
                checkpoints.restore(scope).await?;
                thread_diff(&checkpoints, scope, RestoreAvailability::Available).await
            },
            move |server, diff| {
                server.folder_changed(thread_id);
                server.respond(client, id, diff.map(Response::ThreadDiff))
            },
        );
    }

    pub(super) fn undo_revert(
        &mut self,
        client: ClientId,
        id: u64,
        thread_id: ThreadId,
        scope: DiffScope,
        discard_changes: bool,
    ) {
        let checkpoints = match self.checkpoints_for_restore(thread_id) {
            Ok(checkpoints) => checkpoints,
            Err(error) => return self.respond(client, id, Err(error)),
        };
        self.changing_folder(thread_id);
        self.spawn_then(
            async move {
                match checkpoints.undo_restore(discard_changes).await? {
                    Undo::Done => thread_diff(&checkpoints, scope, RestoreAvailability::Available)
                        .await
                        .map(Response::ThreadDiff),
                    Undo::ChangedSince(files) => Ok(Response::ChangedFiles(files)),
                }
            },
            move |server, answer| {
                server.folder_changed(thread_id);
                server.respond(client, id, answer)
            },
        );
    }

    pub(super) fn file_changes(
        &mut self,
        client: ClientId,
        id: u64,
        thread_id: ThreadId,
        path: PathBuf,
    ) {
        let Some(checkpoints) = self.checkpoints(thread_id) else {
            return self.respond(client, id, Err(anyhow::anyhow!("no such thread")));
        };
        self.spawn_then(
            async move { checkpoints.file_changes(&path).await },
            move |server, changes| server.respond(client, id, changes.map(Response::FileChanges)),
        );
    }

    /// Deletes the checkpoints of threads about to go, once the returned work runs. Before
    /// their workspaces are removed: git reads them there.
    pub(super) fn delete_checkpoints(
        &self,
        threads: &[ThreadId],
    ) -> impl Future<Output = ()> + Send + use<> {
        let checkpoints: Vec<(Checkpoints, Option<PathBuf>)> = threads
            .iter()
            .filter_map(|thread_id| {
                Some((
                    self.checkpoints(*thread_id)?,
                    self.thread_repository(*thread_id),
                ))
            })
            .collect();
        async move {
            for (checkpoints, repository) in checkpoints {
                checkpoints.delete_from(repository).await.log_err();
            }
        }
    }

    /// The checkout the thread's worktree or pasture was made from, or its project's folder,
    /// whose repository has its checkpoints when its own folder is gone.
    fn thread_repository(&self, thread_id: ThreadId) -> Option<PathBuf> {
        let thread = self.projects.thread(thread_id)?;
        let folder = thread.workspace.as_ref();
        self.projects
            .projects()
            .iter()
            .find(|project| {
                project
                    .workspaces
                    .iter()
                    .any(|workspace| Some(&workspace.path) == folder)
            })
            .or_else(|| self.projects.project(thread.project_id))
            .map(|project| project.path.clone())
    }

    pub(super) fn thread_diff(
        &mut self,
        client: ClientId,
        id: u64,
        thread_id: ThreadId,
        scope: DiffScope,
        known: Option<u64>,
    ) {
        let restore = self.restore_availability(thread_id);
        self.answer_with_checkpoints(client, id, thread_id, |checkpoints| async move {
            let diff = checkpoints.diff_unless(scope, known).await?;
            Ok(match diff {
                Some(diff) => Response::ThreadDiff(parsed_diff(diff, scope, restore)),
                None => Response::ThreadDiffUnchanged,
            })
        });
    }

    pub(super) fn thread_changes(
        &mut self,
        client: ClientId,
        id: u64,
        thread_id: ThreadId,
        scope: DiffScope,
    ) {
        self.answer_with_checkpoints(client, id, thread_id, |checkpoints| async move {
            let counted = checkpoints.count_changes(scope).await?;
            Ok(Response::ThreadChanges {
                changes: counted.changes,
                base_ref: counted.base_ref,
            })
        });
    }

    /// Answers with what `read` finds in the thread's checkpoints, off the server's task. The
    /// answer goes alone: reading them changed nothing to send.
    fn answer_with_checkpoints<F>(
        &mut self,
        client: ClientId,
        id: u64,
        thread_id: ThreadId,
        read: impl FnOnce(Checkpoints) -> F,
    ) where
        F: Future<Output = Result<Response>> + Send + 'static,
    {
        let Some(checkpoints) = self.checkpoints(thread_id) else {
            let result = Err(ErrorResponse {
                message: "no such thread".into(),
            });
            return self.send(client, ServerMessage::Response { id, result });
        };
        let answer = read(checkpoints);
        let inputs = self.inputs.clone();
        self.runtime.spawn(async move {
            let result = answer.await.map_err(|error| ErrorResponse {
                message: format!("{error:#}"),
            });
            inputs
                .unbounded_send(Input::Respond { client, id, result })
                .ok();
        });
    }
}

/// The thread's changes in the scope, with the patch parsed into files.
async fn thread_diff(
    checkpoints: &Checkpoints,
    scope: DiffScope,
    restore: RestoreAvailability,
) -> Result<ThreadDiff> {
    let diff = checkpoints.diff(scope).await?;
    Ok(parsed_diff(diff, scope, restore))
}

fn parsed_diff(diff: RawDiff, scope: DiffScope, restore: RestoreAvailability) -> ThreadDiff {
    let files = agentz_protocol::diff::parse_patch(&diff.patch);
    let (added, removed) = diff.totals.unwrap_or_else(|| {
        files.iter().fold((0, 0), |(added, removed), file| {
            (added + file.additions, removed + file.deletions)
        })
    });
    ThreadDiff {
        status: diff.status,
        turns: diff.turns,
        files,
        truncated: diff.truncated,
        // Only turns can be reverted.
        restore: if scope.is_turns() {
            restore
        } else {
            RestoreAvailability::Unavailable("Only turns' changes can be reverted.".into())
        },
        finished_turns: diff.finished_turns,
        base_ref: diff.base_ref,
        added,
        removed,
        undo_revert: diff.undo_revert,
        version: diff.version,
    }
}
