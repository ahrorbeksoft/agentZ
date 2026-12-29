//! Revert, Edit from Here with the files put back, and Undo Revert: what the turns after a
//! checkpoint changed goes back to it, and they no longer count. What that takes away stays under
//! `refs/agentz/revert-undo` until the thread's next turn: the folder as it was
//! (`pre-revert`), the turns' checkpoints (`turns/…`), and the folder as the revert left it
//! (`reverted`), which tells whether it was changed since.

use std::collections::HashSet;

use agentz_protocol::diff::DiffScope;
use anyhow::{Context as _, Result};
use util::ResultExt as _;

use super::refs::{CheckpointRef, RefChanges, commit_of};
use super::{Checkpoints, Snapshot};
use crate::git::git;

/// What undoing a revert came to.
#[derive(Debug, PartialEq)]
pub(crate) enum Undo {
    Done,
    /// These files changed since the revert, so undoing it would lose that.
    ChangedSince(Vec<String>),
}

/// Where a revert goes back to.
struct Point<'a> {
    /// The checkpoint to put back.
    commit: String,
    /// The last turn's end: what differs between the two is the turns', and what was changed
    /// since is the user's. `None` where that can't be told.
    end: Option<String>,
    /// The checkpoints of the turns taken back.
    dropped: Vec<&'a CheckpointRef>,
}

impl Checkpoints {
    /// The folder as it was just before the latest revert.
    fn revert_undo_ref(&self) -> String {
        format!("{}/pre-revert", self.undo_prefix)
    }

    /// The folder as the latest revert left it.
    fn reverted_ref(&self) -> String {
        format!("{}/reverted", self.undo_prefix)
    }

    /// Where the checkpoints of the turns the latest revert dropped are kept, by their own names.
    fn revert_undo_turns(&self) -> String {
        format!("{}/turns", self.undo_prefix)
    }

    /// Takes back what the scope's turns changed, and drops their checkpoints, so they no longer
    /// count (t3code's `restoreCheckpoint`). The latest turn's changes are those since it
    /// started, as its diff shows them.
    pub(crate) async fn restore(&self, scope: DiffScope) -> Result<()> {
        let refs = self.refs(&[&self.prefix, &self.undo_prefix]).await?;
        let turns = match self.latest_in(&refs) {
            None | Some(0) => anyhow::bail!("no turn has finished yet"),
            Some(latest) => latest,
        };
        let (before, target) = match scope {
            DiffScope::All => (0, None),
            DiffScope::LatestTurn => (turns - 1, commit_of(&refs, &self.turn_start_ref(turns))),
            DiffScope::Turn(turn) if turn == turns => {
                (turns - 1, commit_of(&refs, &self.turn_start_ref(turns)))
            }
            DiffScope::Turn(_)
            | DiffScope::WorkingTree
            | DiffScope::Branch
            | DiffScope::AgainstBase => {
                anyhow::bail!("only the latest turn or all of them can be reverted")
            }
        };
        let target = target
            .or_else(|| commit_of(&refs, &self.turn_ref(before)))
            .with_context(|| format!("turn {before} has no checkpoint"))?;
        let point = Point {
            commit: target,
            end: commit_of(&refs, &self.turn_ref(turns)),
            dropped: self.after(&refs, before),
        };
        self.revert_to(point, &refs).await
    }

    /// Puts the folder back as it was when the message at `entry` was sent, but for what was
    /// changed by hand after the last turn, and drops the checkpoints taken since, as Revert
    /// does, keeping them for [`Self::undo_restore`] until the edited message's turn starts.
    pub(crate) async fn restore_message(&self, entry: usize) -> Result<()> {
        let commit = self.message_commit(entry).await?;
        let refs = self.refs(&[&self.prefix, &self.undo_prefix]).await?;
        self.revert_to(self.message_point(commit, &refs), &refs)
            .await
    }

    /// The files [`Self::restore_message`] would put back, untracked ones included, relative to
    /// the folder. None without a checkpoint.
    pub(crate) async fn changed_since_message(&self, entry: usize) -> Result<Vec<String>> {
        let Ok(commit) = self.message_commit(entry).await else {
            return Ok(Vec::new());
        };
        let Some(now) = self.snapshot(Some(&commit)).await? else {
            return Ok(Vec::new());
        };
        let refs = self.refs(&[&self.prefix]).await?;
        let point = self.message_point(commit, &refs);
        let target = self.snapshot_at(&point.commit).await?;
        let turns = self.turns_files(&point).await?;
        self.to_put_back(&now, &target, turns.as_ref()).await
    }

    fn message_point<'a>(&self, commit: String, refs: &'a [CheckpointRef]) -> Point<'a> {
        let latest = self.latest_in(refs);
        // The last turn before the message. A Revert since may have dropped the checkpoint, and
        // then the later ones stay.
        let before = refs
            .iter()
            .filter(|reference| reference.commit == commit)
            .find_map(|reference| self.turn_of(reference))
            .map(|(turn, is_start)| {
                if is_start {
                    turn.saturating_sub(1)
                } else {
                    turn
                }
            });
        // A turn that began and never ended, as the server stopped meanwhile, has no checkpoint
        // of what it changed.
        let has_ended = latest
            .is_some_and(|latest| commit_of(refs, &self.turn_start_ref(latest + 1)).is_none());
        let end = latest
            .filter(|latest| has_ended && before.is_some_and(|before| *latest > before))
            .and_then(|latest| commit_of(refs, &self.turn_ref(latest)));
        Point {
            commit,
            end,
            dropped: before
                .map(|before| self.after(refs, before))
                .unwrap_or_default(),
        }
    }

    /// The files the turns after the point changed, `None` for all that differ now.
    async fn turns_files(&self, point: &Point<'_>) -> Result<Option<HashSet<Vec<u8>>>> {
        match &point.end {
            Some(end) => Ok(Some(self.differing(&point.commit, end).await?)),
            None => Ok(None),
        }
    }

    async fn revert_to(&self, point: Point<'_>, refs: &[CheckpointRef]) -> Result<()> {
        let turns = self.turns_files(&point).await?;
        let Point {
            commit, dropped, ..
        } = point;
        let target = self.snapshot_at(&commit).await?;
        let now = self
            .snapshot(Some(&commit))
            .await?
            .context("a sparse checkout can't keep the pre-revert checkpoint")?;
        let earlier = self.under(refs, &self.undo_prefix);

        // The undo is written first, so nothing is changed that couldn't be brought back.
        let undo_ref = self.revert_undo_ref();
        let pre_revert = self
            .commit(&now, &format!("agentZ pre-revert {undo_ref}"))
            .await?;
        let mut undo = RefChanges::default();
        undo.delete_all(&earlier);
        undo.set(undo_ref, pre_revert.clone());
        for reference in &dropped {
            undo.set(
                reference
                    .name
                    .replacen(&self.prefix, &self.revert_undo_turns(), 1),
                reference.commit.clone(),
            );
        }
        self.update_refs(&undo).await?;

        if let Err(failed) = self.put_back(&now, &target, turns.as_ref()).await {
            if !failed.is_undone {
                return Err(failed
                    .error
                    .context("some files went back already; Undo Revert brings them back"));
            }
            // The revert never happened, so its undo mustn't be offered, and the one of the
            // revert before it still is.
            self.keep_undo(&earlier).await.log_err();
            return Err(failed.error);
        }
        // Once the files are back, the undo stays even if dropping the reverted turns fails:
        // Undo Revert can still put the folder back as it was.
        let mut done = RefChanges::default();
        done.delete_all(&dropped);
        if let Some(reverted) = self.reverted(&pre_revert).await.log_err() {
            done.set(self.reverted_ref(), reverted);
        }
        self.update_refs(&done).await
    }

    /// The folder as the revert left it, to compare with when it's undone.
    async fn reverted(&self, pre_revert: &str) -> Result<String> {
        let snapshot = self.snapshot(Some(pre_revert)).await?;
        let snapshot = snapshot.context("the checkout became sparse")?;
        self.commit(&snapshot, "agentZ reverted").await
    }

    /// Makes `refs` all the undo there is.
    async fn keep_undo(&self, refs: &[&CheckpointRef]) -> Result<()> {
        let mut changes = RefChanges::default();
        changes.delete_all(
            &self
                .refs(&[&self.undo_prefix])
                .await?
                .iter()
                .collect::<Vec<_>>(),
        );
        for reference in refs {
            changes.set(reference.name.clone(), reference.commit.clone());
        }
        self.update_refs(&changes).await
    }

    /// Brings back the folder as it was just before the latest revert, and the reverted turns'
    /// checkpoint refs with it. Files changed since the revert are in no checkpoint, so without
    /// `discard_changes` it stops where there are some.
    pub(crate) async fn undo_restore(&self, discard_changes: bool) -> Result<Undo> {
        let refs = self.refs(&[&self.undo_prefix]).await?;
        let pre_revert = commit_of(&refs, &self.revert_undo_ref())
            .context("there's no reverted turn to bring back")?;
        let target = self.snapshot_at(&pre_revert).await?;
        let now = self
            .snapshot(Some(&pre_revert))
            .await?
            .context("a sparse checkout can't go back to a checkpoint")?;
        if !discard_changes && let Some(reverted) = commit_of(&refs, &self.reverted_ref()) {
            let changed = self.changed_files(&reverted, &now).await?;
            if !changed.is_empty() {
                return Ok(Undo::ChangedSince(changed));
            }
        }
        if let Err(failed) = self.put_back(&now, &target, None).await {
            return Err(failed.error);
        }
        let turns = self.revert_undo_turns();
        let mut changes = RefChanges::default();
        for reference in self.under(&refs, &turns) {
            changes.set(
                reference.name.replacen(&turns, &self.prefix, 1),
                reference.commit.clone(),
            );
        }
        changes.delete_all(&refs.iter().collect::<Vec<_>>());
        self.update_refs(&changes).await?;
        Ok(Undo::Done)
    }

    /// The files of the folder that differ between a checkpoint and a snapshot.
    async fn changed_files(&self, from: &str, to: &Snapshot) -> Result<Vec<String>> {
        let names = git(
            &self.cwd,
            &[
                "-c",
                "core.quotePath=false",
                "diff",
                "--name-only",
                "--no-renames",
                "-z",
                from,
                &to.tree,
            ],
            &[],
        )
        .await?;
        Ok(names
            .split('\0')
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .collect())
    }

    pub(super) async fn has_revert_undo(&self) -> Result<bool> {
        let undo_ref = self.revert_undo_ref();
        let refs = git(
            &self.cwd,
            &["for-each-ref", "--format=%(refname)", &undo_ref],
            &[],
        )
        .await?;
        Ok(refs.lines().any(|name| name == undo_ref))
    }

    /// Removes the thread's checkpoints, as when it's deleted.
    pub(crate) async fn delete(&self) -> Result<()> {
        if self.repository().await.is_err() {
            return Ok(());
        }
        let refs = self
            .refs(&[&self.prefix, &self.message_prefix, &self.undo_prefix])
            .await?;
        let mut changes = RefChanges::default();
        changes.delete_all(&refs.iter().collect::<Vec<_>>());
        self.update_refs(&changes).await
    }
}
