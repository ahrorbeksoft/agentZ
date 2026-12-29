//! Checkpoints: a thread's working tree saved as hidden git refs around each turn, so its
//! changes can be shown per turn and for the whole thread. A port of t3code's `CheckpointStore`
//! and its git driver.
//!
//! - Turn 0 is the baseline, taken before the thread's first turn. Each finished turn then
//!   takes the next number. Each later turn also keeps where it started ([`turn_starts`]), for
//!   its own diff. The refs are the record, so nothing else is saved and a restart loses
//!   nothing.
//! - A checkpoint is a commit of the whole tree, made with a private index and stored under
//!   `refs/agentz/checkpoints/<machine>/<thread>/<turn>`. Branches, the user's index and the
//!   working tree are never touched.
//! - Folders outside a git repository get none. Sparse checkouts are skipped too: rebuilding
//!   their index could record the files outside the cone as deleted.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use agent_thread::TurnPoint;
use agentz_protocol::diff::{DiffScope, DiffStatus, FinishedTurn};
use anyhow::{Context as _, Result};
use projects::{TaskChanges, ThreadId};

use crate::git::{NO_HOOKS, base_ref, git, git_limited, is_repository};

mod file_changes;
mod messages;
mod turn_starts;

pub(crate) const REF_ROOT: &str = "refs/agentz/checkpoints";
/// Where each user message's turn started from ([`messages`]).
const MESSAGE_REF_ROOT: &str = "refs/agentz/messages";
/// Where a revert keeps what it took away until the thread's next turn.
const REVERT_UNDO_REF_ROOT: &str = "refs/agentz/revert-undo";
/// Git's empty tree, what an unborn branch's working tree is compared with.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
/// t3code's limit. Larger patches are cut short.
const MAX_PATCH_BYTES: usize = 10_000_000;
/// Git renames objects and refs into place without flushing them by default, so a crash can
/// leave empty files that break later commands. Checkpoint writes flush first (t3code).
const DURABLE_WRITE: [&str; 4] = [
    "-c",
    "core.fsync=objects,reference",
    "-c",
    "core.fsyncMethod=fsync",
];
/// The private index isn't one the user's hooks are told of (`post-index-change`) either.
const INDEX_CONFIG: [&str; 4] = ["-c", "core.fsmonitor=false", NO_HOOKS[0], NO_HOOKS[1]];
const AUTHOR: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "agentZ"),
    ("GIT_AUTHOR_EMAIL", "agentz@users.noreply.github.com"),
    ("GIT_COMMITTER_NAME", "agentZ"),
    ("GIT_COMMITTER_EMAIL", "agentz@users.noreply.github.com"),
];

/// One thread's checkpoints, in the folder its agent works in.
#[derive(Clone, Debug)]
pub(crate) struct Checkpoints {
    cwd: PathBuf,
    prefix: String,
    /// The refs of the checkpoints messages' turns started from, by entry ([`messages`]).
    message_prefix: String,
    /// The refs the latest revert keeps for Undo Revert.
    undo_prefix: String,
    /// Whether turns take start checkpoints ([`turn_starts`]).
    turn_starts: bool,
    /// The thread is alone in a worktree or pasture made for it.
    own_workspace: bool,
}

/// A diff between two checkpoints, as git prints it.
#[derive(Default)]
pub(crate) struct RawDiff {
    pub status: DiffStatus,
    pub turns: u32,
    pub patch: String,
    pub truncated: bool,
    pub finished_turns: Vec<FinishedTurn>,
    pub base_ref: Option<String>,
    /// Lines added and removed, counted by git when the patch was cut short, since the patch
    /// then misses some.
    pub totals: Option<(u32, u32)>,
    /// The last revert can still be undone.
    pub undo_revert: bool,
}

/// How much a diff changes, without the diff.
pub(crate) struct ChangeCount {
    pub status: DiffStatus,
    pub changes: TaskChanges,
    pub base_ref: Option<String>,
}

impl Checkpoints {
    pub(crate) fn new(cwd: PathBuf, machine_id: &str, thread_id: ThreadId) -> Self {
        let machine: String = machine_id
            .chars()
            .filter(|character| character.is_ascii_alphanumeric() || *character == '-')
            .collect();
        Self {
            cwd,
            prefix: format!("{REF_ROOT}/{machine}/{}", thread_id.0),
            message_prefix: format!("{MESSAGE_REF_ROOT}/{machine}/{}", thread_id.0),
            undo_prefix: format!("{REVERT_UNDO_REF_ROOT}/{machine}/{}", thread_id.0),
            turn_starts: true,
            own_workspace: false,
        }
    }

    /// For a thread alone in a worktree or pasture of its own.
    pub(crate) fn in_own_workspace(mut self) -> Self {
        self.own_workspace = true;
        self
    }

    /// For turns seen only once they've started, a terminal agent's: a start checkpoint taken
    /// then could hold the turn's first edits and leave them out of its diff.
    pub(crate) fn without_turn_starts(mut self) -> Self {
        self.turn_starts = false;
        self
    }

    fn turn_ref(&self, turn: u32) -> String {
        format!("{}/{turn}", self.prefix)
    }

    /// The folder as it was just before the latest revert.
    fn revert_undo_ref(&self) -> String {
        format!("{}/pre-revert", self.undo_prefix)
    }

    /// A reverted turn's own checkpoint, kept to put its diff back too.
    fn revert_undo_turn_ref(&self, turn: u32) -> String {
        format!("{}/turns/{turn}", self.undo_prefix)
    }

    /// A reverted turn's start checkpoint ([`turn_starts`]), kept with its own.
    fn revert_undo_turn_start_ref(&self, turn: u32) -> String {
        format!(
            "{}/turns/{turn}{}",
            self.undo_prefix,
            turn_starts::START_SUFFIX
        )
    }

    /// Takes the baseline before the first turn, a start checkpoint as each later one starts,
    /// and a checkpoint after every turn.
    pub(crate) async fn on_turn(&self, point: TurnPoint) {
        if let Err(error) = self.try_on_turn(point).await {
            log::error!(
                "failed to take a checkpoint in {}: {error:#}",
                self.cwd.display()
            );
        }
        if let TurnPoint::Starting {
            message: Some(entry),
        } = point
            && let Err(error) = self.mark_message(entry).await
        {
            log::error!(
                "failed to mark the checkpoint of message {entry} in {}: {error:#}",
                self.cwd.display()
            );
        }
    }

    async fn try_on_turn(&self, point: TurnPoint) -> Result<()> {
        if !is_repository(&self.cwd).await {
            return Ok(());
        }
        if matches!(point, TurnPoint::Starting { .. }) {
            // A new turn is the point past which the last revert can't be taken back.
            self.clear_revert_undo().await?;
        }
        match (point, self.latest().await?) {
            (TurnPoint::Starting { .. }, None) => {
                if self.own_workspace {
                    self.settle_index().await;
                }
                self.capture(&self.turn_ref(0)).await
            }
            (TurnPoint::Starting { .. }, Some(latest)) if self.turn_starts => {
                self.capture_turn_start(latest + 1).await
            }
            (TurnPoint::Ended, Some(latest)) => self.capture(&self.turn_ref(latest + 1)).await,
            // Without a baseline (it failed, or the folder wasn't a repository yet) a turn's
            // checkpoint would have nothing to compare with.
            (TurnPoint::Starting { .. }, Some(_)) | (TurnPoint::Ended, None) => Ok(()),
        }
    }

    /// Has git note the files as they are. In a worktree or pasture just made they're as new
    /// as its index, or newer, so git can't trust what the index says of them and hashes every
    /// one at each checkpoint, until something writes the index again. agentZ's own reads never
    /// do, so a plain `git status` does it once, before the agent works there and may be using
    /// git itself.
    async fn settle_index(&self) {
        let mut status = Vec::from(NO_HOOKS);
        status.extend(["status", "--porcelain"]);
        if let Err(error) = git(&self.cwd, &status, &[]).await {
            log::warn!("failed to read {}'s files: {error:#}", self.cwd.display());
        }
    }

    /// The newest checkpoint's turn, or `None` without a baseline.
    pub(crate) async fn latest(&self) -> Result<Option<u32>> {
        let output = git(
            &self.cwd,
            &[
                "for-each-ref",
                "--format=%(refname)",
                &format!("{}/", self.prefix),
            ],
            &[],
        )
        .await?;
        Ok(output
            .lines()
            .filter_map(|name| name.rsplit('/').next()?.parse::<u32>().ok())
            .max())
    }

    async fn capture(&self, reference: &str) -> Result<()> {
        let Some(tree) = self.snapshot_tree().await? else {
            return Ok(());
        };
        let message = format!("agentZ checkpoint {reference}");
        let commit = self.commit_tree(&tree, &message).await?;
        self.update_ref(reference, &commit).await
    }

    async fn commit_tree(&self, tree: &str, message: &str) -> Result<String> {
        let mut commit_tree = Vec::from(DURABLE_WRITE);
        commit_tree.extend(["commit-tree", tree, "-m", message]);
        let commit = git(&self.cwd, &commit_tree, &AUTHOR).await?;
        let commit = commit.trim().to_string();
        anyhow::ensure!(!commit.is_empty(), "git commit-tree printed no commit");
        Ok(commit)
    }

    /// The folder as it is now, untracked files included, as a tree written with a private
    /// index. `None` for a sparse checkout, whose index can't be rebuilt safely.
    async fn snapshot_tree(&self) -> Result<Option<String>> {
        let cwd = &self.cwd;
        let sparse = git(cwd, &["config", "--bool", "core.sparseCheckout"], &[])
            .await
            .unwrap_or_default();
        if sparse.trim() == "true" {
            return Ok(None);
        }
        let common_dir = git(cwd, &["rev-parse", "--git-common-dir"], &[]).await?;
        let common_dir = cwd.join(common_dir.trim());
        let index = common_dir.join(format!("agentz-checkpoint-index-{}", uuid::Uuid::new_v4()));
        let result = self.write_tree_with_index(&index).await;
        // A killed git can leave the private index's lock behind.
        for path in [index.clone(), index.with_extension("lock")] {
            match tokio::fs::remove_file(&path).await {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => log::error!("failed to remove {}: {error}", path.display()),
            }
        }
        result.map(Some)
    }

    async fn write_tree_with_index(&self, index: &Path) -> Result<String> {
        let cwd = &self.cwd;
        let index_value = index.to_string_lossy().into_owned();
        let mut env = vec![("GIT_INDEX_FILE", index_value.as_str())];
        env.extend(AUTHOR);
        let has_head = git(
            cwd,
            &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
            &[],
        )
        .await
        .is_ok();
        if has_head && !reuse_index(cwd, index, &env).await {
            remove_if_present(index).await?;
            let mut read_tree = Vec::from(INDEX_CONFIG);
            read_tree.extend(["read-tree", "HEAD"]);
            git(cwd, &read_tree, &env).await?;
        }
        let mut add = Vec::from(INDEX_CONFIG);
        add.extend(DURABLE_WRITE);
        add.extend(["add", "-A", "--", "."]);
        git(cwd, &add, &env).await?;
        let mut write_tree = Vec::from(INDEX_CONFIG);
        write_tree.extend(DURABLE_WRITE);
        write_tree.push("write-tree");
        let tree = git(cwd, &write_tree, &env).await?;
        let tree = tree.trim().to_string();
        anyhow::ensure!(!tree.is_empty(), "git write-tree printed no tree");
        Ok(tree)
    }

    /// What the scope compares: the checkpoints that bound the turns, or the folder as it is
    /// (t3code's working tree and branch changes). `None` with nothing to compare, `diff`
    /// saying why.
    async fn compared(
        &self,
        scope: DiffScope,
        diff: &mut RawDiff,
    ) -> Result<Option<(String, String)>> {
        if !is_repository(&self.cwd).await {
            diff.status = DiffStatus::NotRepository;
            return Ok(None);
        }
        diff.finished_turns = self.finished_turns().await?;
        diff.turns = diff.finished_turns.last().map_or(0, |turn| turn.number);
        let range = match scope {
            DiffScope::LatestTurn | DiffScope::All | DiffScope::Turn(_) => {
                let turns = diff.turns;
                let to = match scope {
                    DiffScope::Turn(turn) if turn >= 1 && turn <= turns => turn,
                    _ => turns,
                };
                if to == 0 {
                    diff.status = DiffStatus::NoTurns;
                    return Ok(None);
                }
                let from = match scope {
                    DiffScope::All => self.turn_ref(0),
                    _ => self.single_turn_start(to).await?,
                };
                Some((
                    format!("{from}^{{commit}}"),
                    format!("{}^{{commit}}", self.turn_ref(to)),
                ))
            }
            DiffScope::WorkingTree => {
                let head = git(
                    &self.cwd,
                    &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
                    &[],
                )
                .await
                .map(|head| head.trim().to_string())
                .unwrap_or(EMPTY_TREE.to_string());
                match self.snapshot_tree().await? {
                    Some(tree) => Some((head, tree)),
                    // A sparse checkout's tracked changes only.
                    None => Some((head, String::new())),
                }
            }
            DiffScope::Branch => {
                diff.base_ref = base_ref(&self.cwd, false).await;
                diff.base_ref
                    .as_ref()
                    .map(|base| (format!("{base}...HEAD"), String::new()))
            }
            DiffScope::AgainstBase => {
                diff.base_ref = base_ref(&self.cwd, true).await;
                match &diff.base_ref {
                    None => None,
                    Some(base) => {
                        // Where the branch left the base, as `base...HEAD` does, so the base's
                        // newer commits don't show as removed.
                        let fork_point = git(&self.cwd, &["merge-base", base, "HEAD"], &[])
                            .await
                            .map(|commit| commit.trim().to_string())
                            .unwrap_or_else(|_| base.clone());
                        match self.snapshot_tree().await? {
                            Some(tree) => Some((fork_point, tree)),
                            // A sparse checkout's tracked changes only.
                            None => Some((fork_point, String::new())),
                        }
                    }
                }
            }
        };
        Ok(range)
    }

    /// The patch for the scope.
    pub(crate) async fn diff(&self, scope: DiffScope) -> Result<RawDiff> {
        let mut diff = RawDiff::default();
        let compared = self.compared(scope, &mut diff).await?;
        if diff.status != DiffStatus::NotRepository {
            diff.undo_revert = self.has_revert_undo().await?;
        }
        let Some((from, to)) = compared else {
            return Ok(diff);
        };
        let args = diff_args("--patch", &from, &to);
        let (patch, truncated) = git_limited(&self.cwd, &args, MAX_PATCH_BYTES).await?;
        diff.patch = patch;
        diff.truncated = truncated;
        if truncated {
            // The cut patch misses lines, so git counts them all.
            let changes = self.numstat(&from, &to).await?;
            diff.totals = Some((changes.additions, changes.deletions));
        }
        Ok(diff)
    }

    /// [`Self::diff`]'s files and lines, counted by git without making the patch.
    pub(crate) async fn count_changes(&self, scope: DiffScope) -> Result<ChangeCount> {
        let mut diff = RawDiff::default();
        let changes = match self.compared(scope, &mut diff).await? {
            Some((from, to)) => self.numstat(&from, &to).await?,
            None => TaskChanges::default(),
        };
        Ok(ChangeCount {
            status: diff.status,
            changes,
            base_ref: diff.base_ref,
        })
    }

    async fn numstat(&self, from: &str, to: &str) -> Result<TaskChanges> {
        let numstat = git(&self.cwd, &diff_args("--numstat", from, to), &[]).await?;
        Ok(numstat_totals(&numstat))
    }

    /// The turns with a checkpoint after them, oldest first, with when each was taken.
    async fn finished_turns(&self) -> Result<Vec<FinishedTurn>> {
        let output = git(
            &self.cwd,
            &[
                "for-each-ref",
                "--format=%(refname) %(committerdate:unix)",
                &format!("{}/", self.prefix),
            ],
            &[],
        )
        .await?;
        let mut turns: Vec<FinishedTurn> = output
            .lines()
            .filter_map(|line| {
                let (name, time) = line.split_once(' ')?;
                let number = name.rsplit('/').next()?.parse::<u32>().ok()?;
                let finished_at = time
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .map(|seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds));
                (number > 0).then_some(FinishedTurn {
                    number,
                    finished_at,
                })
            })
            .collect();
        turns.sort_by_key(|turn| turn.number);
        Ok(turns)
    }

    /// Puts the folder back as it was at the scope's first checkpoint, and drops the later ones,
    /// so the restored turns no longer count. What the revert takes away stays under
    /// `refs/agentz/revert-undo` until the thread's next turn, so Undo Revert can bring back both
    /// the files and the turns' checkpoints. t3code's `restoreCheckpoint`: ignored files stay.
    pub(crate) async fn restore(&self, scope: DiffScope) -> Result<()> {
        let turns = match self.latest().await? {
            None | Some(0) => anyhow::bail!("no turn has finished yet"),
            Some(latest) => latest,
        };
        let target = match scope {
            DiffScope::LatestTurn => turns - 1,
            DiffScope::Turn(turn) if turn == turns => turns - 1,
            DiffScope::All => 0,
            DiffScope::Turn(_)
            | DiffScope::WorkingTree
            | DiffScope::Branch
            | DiffScope::AgainstBase => {
                anyhow::bail!("only the latest turn or all of them can be reverted")
            }
        };
        self.clear_revert_undo().await?;
        let mut reverted = Vec::new();
        for turn in target + 1..=turns {
            let commit = self.commit_at(&self.turn_ref(turn)).await?;
            reverted.push((self.revert_undo_turn_ref(turn), commit));
        }
        // Their start checkpoints go with them, and come back with them, so an undone revert's
        // turns diff as they did.
        let starts = self.turn_starts_after(target).await?;
        for (turn, _) in &starts {
            let commit = self.commit_at(&self.turn_start_ref(*turn)).await?;
            reverted.push((self.revert_undo_turn_start_ref(*turn), commit));
        }
        let Some(tree) = self.snapshot_tree().await? else {
            anyhow::bail!("a sparse checkout can't keep the pre-revert checkpoint")
        };
        let undo_ref = self.revert_undo_ref();
        let message = format!("agentZ pre-revert {undo_ref}");
        let pre_revert = self.commit_tree(&tree, &message).await?;

        // Write the undo refs first: should putting the files back fail, clearing them leaves no
        // undo for a revert that never happened.
        self.update_ref(&undo_ref, &pre_revert).await?;
        for (reference, commit) in &reverted {
            self.update_ref(reference, commit).await?;
        }
        let target_commit = self.commit_at(&self.turn_ref(target)).await?;
        if let Err(error) = self.put_back(&target_commit).await {
            // The revert never happened, so its undo must not be offered either.
            if let Err(cleanup) = self.clear_revert_undo().await {
                log::error!("failed to clear an unused revert checkpoint: {cleanup:#}");
            }
            return Err(error);
        }
        // Once the files are back, keep the undo refs even if dropping a reverted ref fails:
        // Undo Revert can still put the folder back as it was.
        for turn in target + 1..=turns {
            self.delete_ref(&self.turn_ref(turn)).await?;
        }
        for (_, name) in starts {
            self.delete_ref(&name).await?;
        }
        Ok(())
    }

    /// Brings back the folder as it was just before the latest revert, and the reverted turns'
    /// checkpoint refs with it.
    pub(crate) async fn undo_restore(&self) -> Result<()> {
        anyhow::ensure!(
            self.has_revert_undo().await?,
            "there's no reverted turn to bring back"
        );
        let pre_revert = self.commit_at(&self.revert_undo_ref()).await?;
        let refs = git(
            &self.cwd,
            &[
                "for-each-ref",
                "--format=%(refname)",
                &format!("{}/turns/", self.undo_prefix),
            ],
            &[],
        )
        .await?;
        let mut turns = Vec::new();
        for name in refs.lines() {
            let Some(last) = name.rsplit('/').next() else {
                continue;
            };
            let reference = match last.strip_suffix(turn_starts::START_SUFFIX) {
                Some(number) => number.parse().ok().map(|turn| self.turn_start_ref(turn)),
                None => last.parse().ok().map(|turn| self.turn_ref(turn)),
            };
            let Some(reference) = reference else {
                continue;
            };
            turns.push((reference, self.commit_at(name).await?));
        }
        self.put_back(&pre_revert).await?;
        for (reference, commit) in turns {
            self.update_ref(&reference, &commit).await?;
        }
        self.clear_revert_undo().await
    }

    async fn has_revert_undo(&self) -> Result<bool> {
        let refs = git(
            &self.cwd,
            &[
                "for-each-ref",
                "--format=%(refname)",
                &self.revert_undo_ref(),
            ],
            &[],
        )
        .await?;
        let undo_ref = self.revert_undo_ref();
        Ok(refs.lines().any(|name| name == undo_ref))
    }

    async fn clear_revert_undo(&self) -> Result<()> {
        let refs = git(
            &self.cwd,
            &[
                "for-each-ref",
                "--format=%(refname)",
                &format!("{}/", self.undo_prefix),
            ],
            &[],
        )
        .await?;
        for name in refs.lines() {
            self.delete_ref(name).await?;
        }
        Ok(())
    }

    async fn commit_at(&self, reference: &str) -> Result<String> {
        let commit = git(
            &self.cwd,
            &["rev-parse", "--verify", &format!("{reference}^{{commit}}")],
            &[],
        )
        .await?;
        Ok(commit.trim().to_string())
    }

    async fn update_ref(&self, reference: &str, commit: &str) -> Result<()> {
        let mut update_ref = Vec::from(DURABLE_WRITE);
        update_ref.extend(NO_HOOKS);
        update_ref.extend(["update-ref", reference, commit]);
        git(&self.cwd, &update_ref, &[]).await?;
        Ok(())
    }

    async fn delete_ref(&self, reference: &str) -> Result<()> {
        let mut update_ref = Vec::from(NO_HOOKS);
        update_ref.extend(["update-ref", "-d", reference]);
        git(&self.cwd, &update_ref, &[]).await?;
        Ok(())
    }

    /// Puts the folder back as it was at `commit`, one of its checkpoints. Ignored files stay.
    async fn put_back(&self, commit: &str) -> Result<()> {
        let tracked = git(
            &self.cwd,
            &[
                "ls-files",
                "--cached",
                &format!("--with-tree={commit}"),
                "-z",
                "--",
                ".",
            ],
            &[],
        )
        .await?;
        // An empty index and checkpoint have nothing for the pathspec to match.
        if !tracked.is_empty() {
            git(
                &self.cwd,
                &[
                    "restore",
                    "--source",
                    commit,
                    "--worktree",
                    "--staged",
                    "--",
                    ".",
                ],
                &[],
            )
            .await?;
        }
        git(&self.cwd, &["clean", "-fd", "--", "."], &[]).await?;
        let has_head = git(
            &self.cwd,
            &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
            &[],
        )
        .await
        .is_ok();
        if has_head {
            git(&self.cwd, &["reset", "--quiet", "--", "."], &[]).await?;
        }
        Ok(())
    }

    /// Removes the thread's checkpoints, as when it's deleted.
    pub(crate) async fn delete(&self) -> Result<()> {
        if !is_repository(&self.cwd).await {
            return Ok(());
        }
        let refs = git(
            &self.cwd,
            &[
                "for-each-ref",
                "--format=%(refname)",
                &format!("{}/", self.prefix),
                &format!("{}/", self.message_prefix),
                &format!("{}/", self.undo_prefix),
            ],
            &[],
        )
        .await?;
        for name in refs.lines() {
            self.delete_ref(name).await?;
        }
        Ok(())
    }
}

/// Starts the private index from a copy of the user's, so `git add` can trust the file stats it
/// already has instead of hashing every file. Resetting it to `HEAD` keeps those stats only
/// for files that match `HEAD` (t3code). Returns false when the copy can't be used.
async fn reuse_index(cwd: &Path, index: &Path, env: &[(&str, &str)]) -> bool {
    let attempt = async {
        let source = git(
            cwd,
            &["rev-parse", "--path-format=absolute", "--git-path", "index"],
            &[],
        )
        .await?;
        let source = PathBuf::from(source.trim());
        let modified = tokio::fs::metadata(&source).await?.modified()?;
        tokio::fs::copy(&source, index).await?;
        let mut read_tree = Vec::from(INDEX_CONFIG);
        read_tree.extend(["read-tree", "--reset", "HEAD"]);
        git(cwd, &read_tree, env).await?;
        // `read-tree` rewrote the index just now. Dating it back below the user's index keeps
        // git's racy-file check: files changed in the same second as that index get hashed.
        let since_epoch = modified.duration_since(SystemTime::UNIX_EPOCH)?;
        let seconds = since_epoch
            .saturating_sub(Duration::from_millis(1))
            .as_secs();
        anyhow::ensure!(seconds > 0, "the index has no usable timestamp");
        let dated = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        std::fs::File::options()
            .write(true)
            .open(index)?
            .set_times(
                std::fs::FileTimes::new()
                    .set_accessed(dated)
                    .set_modified(dated),
            )?;
        // Files marked assume-unchanged (lowercase tags) or skip-worktree (`S`) would keep
        // stale contents, so such an index is rebuilt from scratch.
        let tags = git(cwd, &["ls-files", "-v", "-z"], env).await?;
        let flagged = tags.split('\0').any(|record| {
            record
                .bytes()
                .next()
                .is_some_and(|tag| tag.is_ascii_lowercase() || tag == b'S')
        });
        anyhow::Ok(!flagged)
    };
    attempt.await.unwrap_or(false)
}

async fn remove_if_present(path: &Path) -> Result<()> {
    match tokio::fs::remove_file(path).await {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("removing {}", path.display())),
    }
}

/// `git diff` for what's compared, as `format` shows it. The patch and the counts agree on
/// renames and on what's binary.
fn diff_args<'a>(format: &'a str, from: &'a str, to: &'a str) -> Vec<&'a str> {
    let mut args = vec![
        "-c",
        "core.quotePath=false",
        "diff",
        format,
        "--find-renames",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        from,
    ];
    if !to.is_empty() {
        args.push(to);
    }
    args
}

/// The files, and the lines added and removed in them all, of `git diff --numstat` output,
/// whose binary files count `-`.
fn numstat_totals(numstat: &str) -> TaskChanges {
    numstat.lines().fold(TaskChanges::default(), |total, line| {
        let mut columns = line.split('\t');
        let mut count = || {
            columns
                .next()
                .and_then(|count| count.parse::<u32>().ok())
                .unwrap_or(0)
        };
        TaskChanges {
            files: total.files + 1,
            additions: total.additions + count(),
            deletions: total.deletions + count(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn run(cwd: &Path, args: &[&str]) -> String {
        git(cwd, args, &[]).await.expect("git runs")
    }

    async fn repository() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("a temporary directory");
        run(dir.path(), &["init", "-q", "-b", "main"]).await;
        run(dir.path(), &["config", "user.name", "Test"]).await;
        run(dir.path(), &["config", "user.email", "test@example.com"]).await;
        std::fs::write(dir.path().join("README.md"), "one\ntwo\n").expect("a file");
        run(dir.path(), &["add", "."]).await;
        run(dir.path(), &["commit", "-q", "-m", "first"]).await;
        dir
    }

    /// t3code's cd0bfd703: a checkpoint isn't the user's git command, so none of its ref updates
    /// and none of its private index run their hooks, which run for their own.
    #[cfg(unix)]
    #[tokio::test]
    async fn checkpoints_run_none_of_the_repositorys_hooks() {
        use std::os::unix::fs::PermissionsExt as _;

        let repository = repository().await;
        let cwd = repository.path();
        let log = cwd.join(".git/hook.log");
        std::fs::create_dir_all(cwd.join(".git/hooks")).expect("a folder");
        for name in ["reference-transaction", "post-index-change"] {
            let hook = cwd.join(".git/hooks").join(name);
            let script = format!("#!/bin/sh\necho {name} >> '{}'\n", log.display());
            std::fs::write(&hook, script).expect("a hook");
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755))
                .expect("a hook");
        }
        let checkpoints = Checkpoints::new(cwd.to_path_buf(), "mac", ThreadId(1));
        for (turn, text) in ["one\n", "two\n", "three\n"].iter().enumerate() {
            let message = Some(turn);
            checkpoints.on_turn(TurnPoint::Starting { message }).await;
            std::fs::write(cwd.join("notes.txt"), text).expect("a file");
            checkpoints.on_turn(TurnPoint::Ended).await;
        }
        assert_eq!(checkpoints.latest().await.expect("the turns"), Some(3));
        checkpoints
            .diff(DiffScope::WorkingTree)
            .await
            .expect("a diff");
        assert_eq!(std::fs::read_to_string(&log).unwrap_or_default(), "");

        // Putting files back changes the user's own index, but no refs of theirs.
        checkpoints
            .restore(DiffScope::LatestTurn)
            .await
            .expect("reverts");
        checkpoints.undo_restore().await.expect("undoes it");
        checkpoints.restore_message(1).await.expect("puts it back");
        checkpoints.delete().await.expect("deletes them");
        assert_eq!(run(cwd, &["for-each-ref", "refs/agentz"]).await, "");
        let ran = std::fs::read_to_string(&log).unwrap_or_default();
        assert!(!ran.contains("reference-transaction"), "{ran}");

        run(cwd, &["commit", "-q", "--allow-empty", "-m", "theirs"]).await;
        let ran = std::fs::read_to_string(&log).expect("the user's hooks run");
        assert!(ran.contains("reference-transaction"), "{ran}");
    }

    /// Every checkpoint of a thread in a new worktree hashed all its files again.
    #[tokio::test]
    async fn a_new_workspaces_files_are_noted_once() {
        let repository = repository().await;
        let cwd = repository.path();
        // Newer than the index has it, as a copied file is.
        std::fs::File::options()
            .write(true)
            .open(cwd.join("README.md"))
            .and_then(|file| file.set_modified(SystemTime::now() - Duration::from_secs(60)))
            .expect("the file's time");
        let to_hash = async || run(cwd, &["diff-files", "--name-only"]).await;
        let start = TurnPoint::Starting { message: None };
        let shared = Checkpoints::new(cwd.to_path_buf(), "mac", ThreadId(1));
        shared.on_turn(start).await;
        assert_eq!(to_hash().await, "README.md\n", "the user's index is theirs");
        let alone = Checkpoints::new(cwd.to_path_buf(), "mac", ThreadId(2)).in_own_workspace();
        alone.on_turn(start).await;
        assert_eq!(to_hash().await, "");
    }

    fn files(patch: &str) -> Vec<(String, u32, u32)> {
        agentz_protocol::diff::parse_patch(patch)
            .into_iter()
            .map(|file| (file.path, file.additions, file.deletions))
            .collect()
    }

    /// t3code's branch changes: a feature branch's commits since it left main.
    #[tokio::test]
    async fn branch_changes_are_against_the_base_branch() {
        if git(Path::new("/"), &["--version"], &[]).await.is_err() {
            return;
        }
        let repository = repository().await;
        let cwd = repository.path();
        run(cwd, &["checkout", "-q", "-b", "feature"]).await;
        std::fs::write(cwd.join("feature.txt"), "new\n").expect("a file");
        std::fs::write(cwd.join("logo.bin"), b"\0\x01").expect("a binary file");
        run(cwd, &["mv", "README.md", "GUIDE.md"]).await;
        run(cwd, &["add", "."]).await;
        run(cwd, &["commit", "-q", "-m", "feature"]).await;
        let checkpoints = Checkpoints::new(cwd.to_path_buf(), "machine-1", ThreadId(9));
        let diff = checkpoints.diff(DiffScope::Branch).await.expect("a diff");
        assert_eq!(diff.base_ref.as_deref(), Some("main"));
        assert_eq!(
            files(&diff.patch),
            [
                ("GUIDE.md".to_string(), 0, 0),
                ("feature.txt".to_string(), 1, 0),
                ("logo.bin".to_string(), 0, 0),
            ]
        );
        // Counted alone, renames and binary files count as in the patch.
        let counted = checkpoints.count_changes(DiffScope::Branch).await;
        let counted = counted.expect("a count");
        assert_eq!(counted.base_ref.as_deref(), Some("main"));
        assert_eq!(
            counted.changes,
            TaskChanges {
                files: 3,
                additions: 1,
                deletions: 0,
            }
        );
    }

    #[tokio::test]
    async fn turns_are_checkpointed_without_touching_the_branch() {
        if git(Path::new("/"), &["--version"], &[]).await.is_err() {
            return;
        }
        let repository = repository().await;
        let cwd = repository.path();
        let checkpoints = Checkpoints::new(cwd.to_path_buf(), "machine-1", ThreadId(7));
        let head = run(cwd, &["rev-parse", "HEAD"]).await;

        // A change from before the first turn belongs to the baseline.
        std::fs::write(cwd.join("README.md"), "one\ntwo\nthree\n").expect("a change");
        checkpoints
            .on_turn(TurnPoint::Starting { message: None })
            .await;
        std::fs::write(cwd.join("notes.txt"), "new\n").expect("an untracked file");
        checkpoints.on_turn(TurnPoint::Ended).await;
        checkpoints
            .on_turn(TurnPoint::Starting { message: None })
            .await;
        std::fs::remove_file(cwd.join("README.md")).expect("a deletion");
        checkpoints.on_turn(TurnPoint::Ended).await;
        assert_eq!(checkpoints.latest().await.expect("refs"), Some(2));

        let latest = checkpoints
            .diff(DiffScope::LatestTurn)
            .await
            .expect("a diff");
        assert_eq!(latest.status, DiffStatus::Ready);
        assert_eq!(latest.turns, 2);
        assert_eq!(files(&latest.patch), vec![("README.md".into(), 0, 3)]);
        let all = checkpoints.diff(DiffScope::All).await.expect("a diff");
        assert_eq!(
            files(&all.patch),
            vec![("README.md".into(), 0, 3), ("notes.txt".into(), 1, 0)]
        );

        // The branch, the index and the working tree are as they were.
        assert_eq!(run(cwd, &["rev-parse", "HEAD"]).await, head);
        assert_eq!(run(cwd, &["branch", "--list"]).await.trim(), "* main");
        assert_eq!(
            run(cwd, &["status", "--porcelain"]).await,
            " D README.md\n?? notes.txt\n"
        );
        let leftovers: Vec<_> = std::fs::read_dir(cwd.join(".git"))
            .expect("the git directory")
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("agentz"))
            .collect();
        assert!(leftovers.is_empty());

        // The user's index was reusable, so unchanged files weren't hashed again.
        let probe = cwd.join(".git").join("probe-index");
        let probe_value = probe.to_string_lossy().into_owned();
        assert!(reuse_index(cwd, &probe, &[("GIT_INDEX_FILE", probe_value.as_str())]).await);
        std::fs::remove_file(&probe).expect("the probe index");

        // Another thread's checkpoints are its own.
        let other = Checkpoints::new(cwd.to_path_buf(), "machine-1", ThreadId(70));
        assert_eq!(other.latest().await.expect("refs"), None);
        assert_eq!(
            other.diff(DiffScope::All).await.expect("a diff").status,
            DiffStatus::NoTurns
        );

        checkpoints.delete().await.expect("deleted");
        assert_eq!(checkpoints.latest().await.expect("refs"), None);
    }

    #[tokio::test]
    async fn restoring_puts_files_back_and_forgets_later_turns() {
        if git(Path::new("/"), &["--version"], &[]).await.is_err() {
            return;
        }
        let repository = repository().await;
        let cwd = repository.path();
        std::fs::write(cwd.join(".gitignore"), "build/\n").expect("a file");
        let checkpoints = Checkpoints::new(cwd.to_path_buf(), "machine-1", ThreadId(3));
        let readme = || std::fs::read_to_string(cwd.join("README.md")).unwrap_or_default();

        checkpoints
            .on_turn(TurnPoint::Starting { message: None })
            .await;
        std::fs::write(cwd.join("README.md"), "one\ntwo\nthree\n").expect("a change");
        std::fs::write(cwd.join("notes.txt"), "new\n").expect("an untracked file");
        checkpoints.on_turn(TurnPoint::Ended).await;
        checkpoints
            .on_turn(TurnPoint::Starting { message: None })
            .await;
        std::fs::remove_file(cwd.join("README.md")).expect("a deletion");
        std::fs::write(cwd.join("other.txt"), "other\n").expect("another file");
        std::fs::create_dir(cwd.join("build")).expect("an ignored folder");
        std::fs::write(cwd.join("build/out"), "out\n").expect("an ignored file");
        checkpoints.on_turn(TurnPoint::Ended).await;

        checkpoints
            .restore(DiffScope::LatestTurn)
            .await
            .expect("restores the latest turn");
        assert_eq!(readme(), "one\ntwo\nthree\n");
        assert!(cwd.join("notes.txt").exists());
        assert!(!cwd.join("other.txt").exists());
        assert!(cwd.join("build/out").exists(), "ignored files stay");
        assert_eq!(checkpoints.latest().await.expect("refs"), Some(1));
        assert_eq!(
            run(cwd, &["status", "--porcelain"]).await,
            " M README.md\n?? .gitignore\n?? notes.txt\n",
            "nothing is staged"
        );

        checkpoints
            .restore(DiffScope::All)
            .await
            .expect("restores everything");
        assert_eq!(readme(), "one\ntwo\n");
        assert!(!cwd.join("notes.txt").exists());
        assert!(cwd.join(".gitignore").exists(), "it was in the baseline");
        assert_eq!(
            checkpoints
                .diff(DiffScope::All)
                .await
                .expect("a diff")
                .status,
            DiffStatus::NoTurns
        );
        assert!(checkpoints.restore(DiffScope::All).await.is_err());
    }

    #[tokio::test]
    async fn undo_restore_brings_back_a_revert_until_the_next_turn() {
        if git(Path::new("/"), &["--version"], &[]).await.is_err() {
            return;
        }
        let repository = repository().await;
        let cwd = repository.path();
        let checkpoints = Checkpoints::new(cwd.to_path_buf(), "machine-1", ThreadId(4));

        checkpoints
            .on_turn(TurnPoint::Starting { message: None })
            .await;
        std::fs::write(cwd.join("notes.txt"), "new\n").expect("a file");
        checkpoints.on_turn(TurnPoint::Ended).await;
        checkpoints
            .on_turn(TurnPoint::Starting { message: None })
            .await;
        std::fs::remove_file(cwd.join("README.md")).expect("a deletion");
        std::fs::write(cwd.join("other.txt"), "other\n").expect("another file");
        checkpoints.on_turn(TurnPoint::Ended).await;

        checkpoints
            .restore(DiffScope::LatestTurn)
            .await
            .expect("the revert");
        assert!(!cwd.join("other.txt").exists());
        assert!(
            checkpoints
                .diff(DiffScope::LatestTurn)
                .await
                .expect("a diff")
                .undo_revert,
            "the pre-revert checkpoint is kept"
        );

        checkpoints.undo_restore().await.expect("undo restore");
        assert!(!cwd.join("README.md").exists());
        assert_eq!(
            std::fs::read_to_string(cwd.join("other.txt")).expect("the restored file"),
            "other\n"
        );
        assert_eq!(checkpoints.latest().await.expect("refs"), Some(2));
        assert!(
            !checkpoints
                .diff(DiffScope::LatestTurn)
                .await
                .expect("a diff")
                .undo_revert,
            "the undo checkpoint is spent"
        );

        checkpoints
            .restore(DiffScope::LatestTurn)
            .await
            .expect("reverting again keeps undo again");
        assert!(
            checkpoints
                .diff(DiffScope::LatestTurn)
                .await
                .expect("a diff")
                .undo_revert
        );
        checkpoints
            .on_turn(TurnPoint::Starting { message: None })
            .await;
        assert!(
            !checkpoints
                .diff(DiffScope::LatestTurn)
                .await
                .expect("a diff")
                .undo_revert,
            "the next turn drops it"
        );
        assert!(checkpoints.undo_restore().await.is_err());
        assert_eq!(
            run(cwd, &["for-each-ref", "refs/agentz/revert-undo"]).await,
            ""
        );
    }

    #[tokio::test]
    async fn repositories_without_commits_and_plain_folders() {
        if git(Path::new("/"), &["--version"], &[]).await.is_err() {
            return;
        }
        let empty = tempfile::tempdir().expect("a temporary directory");
        run(empty.path(), &["init", "-q"]).await;
        let checkpoints = Checkpoints::new(empty.path().to_path_buf(), "m", ThreadId(1));
        checkpoints
            .on_turn(TurnPoint::Starting { message: None })
            .await;
        std::fs::write(empty.path().join("a.txt"), "a\n").expect("a file");
        checkpoints.on_turn(TurnPoint::Ended).await;
        let diff = checkpoints
            .diff(DiffScope::LatestTurn)
            .await
            .expect("a diff");
        assert_eq!(files(&diff.patch), vec![("a.txt".into(), 1, 0)]);

        let plain = tempfile::tempdir().expect("a temporary directory");
        let checkpoints = Checkpoints::new(plain.path().to_path_buf(), "m", ThreadId(1));
        checkpoints
            .on_turn(TurnPoint::Starting { message: None })
            .await;
        checkpoints.on_turn(TurnPoint::Ended).await;
        let diff = checkpoints.diff(DiffScope::All).await.expect("a diff");
        assert_eq!(diff.status, DiffStatus::NotRepository);
    }
}
