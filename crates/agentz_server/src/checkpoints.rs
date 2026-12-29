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
//! - What git can't add, such as a repository with no commit yet, is left out of a checkpoint
//!   and named in it, so that putting files back leaves it alone ([`put_back`]).
//! - Folders outside a git repository get none. Sparse checkouts are skipped too: rebuilding
//!   their index could record the files outside the cone as deleted.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use agent_thread::TurnPoint;
use agentz_protocol::diff::{DiffScope, DiffStatus, FinishedTurn};
use anyhow::{Context as _, Result};
use projects::{TaskChanges, ThreadId};

use crate::git::{NO_HOOKS, base_ref, git, git_limited, git_output, git_with_input, is_repository};

mod file_changes;
mod messages;
mod put_back;
mod refs;
mod reverts;
mod turn_starts;

use refs::{RefChanges, commit_of};
pub(crate) use reverts::Undo;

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
/// The private index isn't one the user's hooks are told of (`post-index-change`) either, and
/// what's done with it stays out of submodules, whose files no checkpoint has.
const INDEX_CONFIG: [&str; 6] = [
    "-c",
    "core.fsmonitor=false",
    NO_HOOKS[0],
    NO_HOOKS[1],
    "-c",
    "submodule.recurse=false",
];
/// The line of a checkpoint's message that lists what git couldn't add to it.
const LEFT_OUT: &str = "Left out: ";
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

    /// What the thread's refs are under: its turns' checkpoints, its messages' and what its
    /// last revert took away.
    pub(crate) fn ref_prefixes(&self) -> [&str; 3] {
        [&self.prefix, &self.message_prefix, &self.undo_prefix]
    }

    fn turn_ref(&self, turn: u32) -> String {
        format!("{}/{turn}", self.prefix)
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
    }

    /// The agent gets a turn's message only after this, so it starts as few git processes as it
    /// can: what it reads of the repository and of the thread's refs is read once, and the refs
    /// are written at once.
    async fn try_on_turn(&self, point: TurnPoint) -> Result<()> {
        let Ok(repository) = self.repository().await else {
            return Ok(());
        };
        let refs = self.refs(&[&self.prefix, &self.undo_prefix]).await?;
        let latest = self.latest_in(&refs);
        let mut changed = RefChanges::default();
        let reference = match (point, latest) {
            (TurnPoint::Starting { .. }, None) => {
                if self.own_workspace {
                    self.settle_index().await;
                }
                Some(self.turn_ref(0))
            }
            (TurnPoint::Starting { .. }, Some(latest)) if self.turn_starts => {
                self.turn_start_to_take(&refs, latest + 1)
            }
            (TurnPoint::Ended, Some(latest)) => Some(self.turn_ref(latest + 1)),
            // Without a baseline (it failed, or the folder wasn't a repository yet) a turn's
            // checkpoint would have nothing to compare with.
            (TurnPoint::Starting { .. }, Some(_)) | (TurnPoint::Ended, None) => None,
        };
        let taken = match &reference {
            Some(reference) => self.take(&repository, reference).await,
            None => Ok(None),
        };
        if let (Some(reference), Ok(Some(commit))) = (&reference, &taken) {
            changed.set(reference.clone(), commit.clone());
        }
        if let TurnPoint::Starting { message } = point {
            // A new turn is the point past which the last revert can't be taken back.
            changed.delete_all(&self.under(&refs, &self.undo_prefix));
            if let Some(latest) = latest
                && reference.is_some()
            {
                // A stale start from a turn that never ended, and was reverted past, can't
                // stand for this one's.
                changed.delete_all(&self.after(&refs, latest + 1));
            }
            // Where the message's turn started from: the checkpoint just taken, the one it has
            // from starting before, or the last turn's end where that failed.
            let taken = taken.as_ref().ok().cloned().flatten();
            let started_from = taken.or_else(|| {
                let latest = latest?;
                commit_of(&refs, &self.turn_start_ref(latest + 1))
                    .or_else(|| commit_of(&refs, &self.turn_ref(latest)))
            });
            if let (Some(entry), Some(commit)) = (message, started_from) {
                changed.set(self.message_ref(entry), commit);
            }
        }
        self.update_refs(&changed).await?;
        taken.map(|_| ())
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
        Ok(self.latest_in(&self.refs(&[&self.prefix]).await?))
    }

    /// Makes the checkpoint `reference` will name. `None` for a sparse checkout.
    async fn take(&self, repository: &Repository, reference: &str) -> Result<Option<String>> {
        let Some(snapshot) = self.snapshot_in(repository, None).await? else {
            return Ok(None);
        };
        if !snapshot.left_out.is_empty() {
            log::warn!(
                "git can't add {} in {} to its checkpoints",
                snapshot.left_out.join(", "),
                self.cwd.display()
            );
        }
        let message = format!("agentZ checkpoint {reference}");
        Ok(Some(self.commit(&snapshot, &message).await?))
    }

    async fn commit(&self, snapshot: &Snapshot, subject: &str) -> Result<String> {
        let mut message = format!("{subject}\n");
        if !snapshot.left_out.is_empty() {
            message.push_str(&format!(
                "\n{LEFT_OUT}{}\n",
                serde_json::to_string(&snapshot.left_out)?
            ));
        }
        let mut commit_tree = Vec::from(DURABLE_WRITE);
        commit_tree.extend(["commit-tree", &snapshot.tree]);
        let commit = git_with_input(&self.cwd, &commit_tree, &AUTHOR, message.as_bytes()).await?;
        let commit = String::from_utf8_lossy(&commit).trim().to_string();
        anyhow::ensure!(!commit.is_empty(), "git commit-tree printed no commit");
        Ok(commit)
    }

    /// The snapshot a checkpoint's commit was made of.
    async fn snapshot_at(&self, commit: &str) -> Result<Snapshot> {
        let shown = git(
            &self.cwd,
            &[
                "-c",
                "log.showSignature=false",
                "show",
                "--no-patch",
                "--format=%T%n%B",
                commit,
                "--",
            ],
            &[],
        )
        .await?;
        let mut lines = shown.lines();
        let tree = lines.next().unwrap_or_default().trim().to_string();
        anyhow::ensure!(!tree.is_empty(), "git show printed no tree");
        let left_out = lines
            .find_map(|line| line.strip_prefix(LEFT_OUT))
            .map(serde_json::from_str)
            .transpose()?
            .unwrap_or_default();
        Ok(Snapshot { tree, left_out })
    }

    /// Where the folder's repository is, and what it's at. An error for a folder that's in none.
    async fn repository(&self) -> Result<Repository> {
        // Without a commit yet, git prints the rest and fails.
        let output = git_output(
            &self.cwd,
            &[
                "rev-parse",
                "--path-format=absolute",
                "--is-inside-work-tree",
                "--git-common-dir",
                "--git-path",
                "index",
                "HEAD^{commit}",
            ],
            &[],
            None,
        )
        .await?;
        let printed = String::from_utf8_lossy(&output.stdout).into_owned();
        let mut lines = printed
            .lines()
            // git before 2.31 takes it for something to print.
            .filter(|line| *line != "--path-format=absolute");
        let (Some("true"), Some(common_dir), Some(index)) =
            (lines.next(), lines.next(), lines.next())
        else {
            anyhow::bail!("{} isn't in a git repository", self.cwd.display());
        };
        Ok(Repository {
            common_dir: self.cwd.join(common_dir),
            index: self.cwd.join(index),
            head: lines
                .next()
                .filter(|_| output.status.success())
                .map(str::to_string),
        })
    }

    /// The tree of the folder as it is now, untracked files included. `None` for a sparse
    /// checkout.
    async fn snapshot_tree(&self) -> Result<Option<String>> {
        Ok(self.snapshot(None).await?.map(|snapshot| snapshot.tree))
    }

    async fn snapshot(&self, holding: Option<&str>) -> Result<Option<Snapshot>> {
        self.snapshot_in(&self.repository().await?, holding).await
    }

    /// The folder as it is now, untracked files included, written with a private index. With
    /// `holding`, a checkpoint about to be put back, also the files it has that git has come to
    /// ignore: writing them would lose what they hold now. `None` for a sparse checkout, whose
    /// index can't be rebuilt safely.
    async fn snapshot_in(
        &self,
        repository: &Repository,
        holding: Option<&str>,
    ) -> Result<Option<Snapshot>> {
        let cwd = &self.cwd;
        if self.is_sparse().await {
            return Ok(None);
        }
        let index = PrivateIndex::new(&repository.common_dir);
        let mut env = Vec::from(index.env());
        env.extend(AUTHOR);
        if repository.head.is_some()
            && !reuse_index(cwd, &repository.index, &index.path, &env).await
        {
            remove_if_present(&index.path).await?;
            let mut read_tree = Vec::from(INDEX_CONFIG);
            read_tree.extend(["read-tree", "HEAD"]);
            git(cwd, &read_tree, &env).await?;
        }
        let left_out = self.add_all(&env).await?;
        if let Some(holding) = holding {
            self.add_ignored(holding, &left_out, &env).await?;
        }
        let mut write_tree = Vec::from(INDEX_CONFIG);
        write_tree.extend(DURABLE_WRITE);
        write_tree.push("write-tree");
        let tree = git(cwd, &write_tree, &env).await?.trim().to_string();
        anyhow::ensure!(!tree.is_empty(), "git write-tree printed no tree");
        Ok(Some(Snapshot { tree, left_out }))
    }

    async fn is_sparse(&self) -> bool {
        git(&self.cwd, &["config", "--bool", "core.sparseCheckout"], &[])
            .await
            .is_ok_and(|sparse| sparse.trim() == "true")
    }

    /// Adds the folder's files to the private index, and returns those git couldn't: a
    /// repository with no commit yet, or a file the server may not read, mustn't cost the
    /// others their checkpoint.
    async fn add_all(&self, env: &[(&str, &str)]) -> Result<Vec<String>> {
        let mut add = Vec::from(INDEX_CONFIG);
        add.extend(DURABLE_WRITE);
        add.extend(["add", "-A", "--ignore-errors", "--", "."]);
        let output = git_output(&self.cwd, &add, env, None).await?;
        match output.status.code() {
            Some(0) => Ok(Vec::new()),
            Some(1) => {
                let mut list = Vec::from(INDEX_CONFIG);
                list.extend([
                    "ls-files",
                    "--others",
                    "--modified",
                    "--directory",
                    // What a turn makes in an empty folder is the turn's like any other.
                    "--no-empty-directory",
                    "--exclude-standard",
                    "-z",
                    "--",
                    ".",
                ]);
                let left = git(&self.cwd, &list, env).await?;
                Ok(left
                    .split('\0')
                    .filter(|path| !path.is_empty())
                    .map(str::to_string)
                    .collect())
            }
            _ => anyhow::bail!(
                "git add failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        }
    }

    /// Adds the files `checkpoint` has that are in the folder and not in the private index,
    /// where git ignores them now.
    async fn add_ignored(
        &self,
        checkpoint: &str,
        left_out: &[String],
        env: &[(&str, &str)],
    ) -> Result<()> {
        let missing = git_with_input(
            &self.cwd,
            &[
                "diff-index",
                "--cached",
                "--diff-filter=D",
                "--no-renames",
                "--relative",
                "--name-only",
                "-z",
                checkpoint,
            ],
            env,
            &[],
        )
        .await?;
        let there: Vec<Vec<u8>> = missing
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty() && !is_left_out(left_out, path))
            .filter(|path| {
                let path = put_back::path_of(path);
                self.cwd
                    .join(&path)
                    .symlink_metadata()
                    .is_ok_and(|metadata| !metadata.is_dir())
                    && !put_back::is_behind_a_link(&self.cwd, &path)
            })
            .map(<[u8]>::to_vec)
            .collect();
        if there.is_empty() {
            return Ok(());
        }
        let mut add = vec!["--literal-pathspecs"];
        add.extend(INDEX_CONFIG);
        add.extend(DURABLE_WRITE);
        add.extend([
            "add",
            "--force",
            "--pathspec-from-file=-",
            "--pathspec-file-nul",
        ]);
        git_with_input(&self.cwd, &add, env, &put_back::lines_of(&there)).await?;
        Ok(())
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
}

/// The folder's repository.
struct Repository {
    common_dir: PathBuf,
    /// The user's index.
    index: PathBuf,
    /// The commit checked out, if there's one.
    head: Option<String>,
}

/// The folder as it was at some moment.
struct Snapshot {
    tree: String,
    /// What git couldn't add to the tree, by its path from the folder, a folder's ending in
    /// `/`. The tree hasn't it, or has it as it is at `HEAD`.
    left_out: Vec<String>,
}

impl Snapshot {
    fn leaves_out(&self, path: &[u8]) -> bool {
        is_left_out(&self.left_out, path)
    }
}

fn is_left_out(left_out: &[String], path: &[u8]) -> bool {
    left_out.iter().any(|left_out| {
        path == left_out.as_bytes()
            || (left_out.ends_with('/') && path.starts_with(left_out.as_bytes()))
    })
}

/// An index of agentZ's own beside the user's, deleted once it's done with.
struct PrivateIndex {
    path: PathBuf,
    /// The path as git's environment takes it.
    value: String,
}

impl PrivateIndex {
    fn new(common_dir: &Path) -> Self {
        let path = common_dir.join(format!("agentz-checkpoint-index-{}", uuid::Uuid::new_v4()));
        let value = path.to_string_lossy().into_owned();
        Self { path, value }
    }

    fn env(&self) -> [(&str, &str); 1] {
        [("GIT_INDEX_FILE", &self.value)]
    }
}

impl Drop for PrivateIndex {
    fn drop(&mut self) {
        // A killed git can leave its lock behind.
        for path in [self.path.clone(), self.path.with_extension("lock")] {
            match std::fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    log::error!("failed to remove {}: {error}", path.display());
                }
                _ => {}
            }
        }
    }
}

/// Starts the private index from a copy of the user's, so `git add` can trust the file stats it
/// already has instead of hashing every file. Resetting it to `HEAD` keeps those stats only
/// for files that match `HEAD` (t3code). Returns false when the copy can't be used.
async fn reuse_index(cwd: &Path, source: &Path, index: &Path, env: &[(&str, &str)]) -> bool {
    let attempt = async {
        let modified = tokio::fs::metadata(source).await?.modified()?;
        tokio::fs::copy(source, index).await?;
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

    pub(super) async fn run(cwd: &Path, args: &[&str]) -> String {
        git(cwd, args, &[]).await.expect("git runs")
    }

    pub(super) async fn repository() -> tempfile::TempDir {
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
        checkpoints.undo_restore(false).await.expect("undoes it");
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
        let env = [("GIT_INDEX_FILE", probe_value.as_str())];
        assert!(reuse_index(cwd, &cwd.join(".git/index"), &probe, &env).await);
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

        checkpoints.undo_restore(false).await.expect("undo restore");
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
        assert!(checkpoints.undo_restore(false).await.is_err());
        assert_eq!(
            run(cwd, &["for-each-ref", "refs/agentz/revert-undo"]).await,
            ""
        );
    }

    #[tokio::test]
    async fn repositories_without_commits_and_plain_folders() {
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
