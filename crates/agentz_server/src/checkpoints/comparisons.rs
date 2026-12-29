//! What a diff's scope compares ([`Checkpoints::compare`]): the two sides git is given, by
//! their ids where they have them, so a client that shows the same comparison already is told
//! so without another diff. A folder's snapshot made only to compare it goes to a folder of
//! its own ([`TemporaryObjects`]), and nothing of it stays in the repository.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::Path;

use agentz_protocol::diff::{DiffCounts, DiffScope, DiffStatus, FinishedTurn};
use anyhow::{Context as _, Result};

use super::{Checkpoints, EMPTY_TREE};
use crate::git::{base_ref, git, git_limited, is_repository};

/// What a scope compares, and what else its diff says.
pub(super) struct Comparison {
    pub status: DiffStatus,
    pub finished_turns: Vec<FinishedTurn>,
    /// The last revert can still be undone.
    pub undo_revert: bool,
    pub base_ref: Option<String>,
    /// What `git diff` is given: two commits or trees, or one range. `None` when there's
    /// nothing to compare.
    sides: Option<Vec<String>>,
    /// The sides are ids, so the same ones always compare alike.
    by_id: bool,
    objects: Option<TemporaryObjects>,
}

impl Comparison {
    /// Tells it from any other: a client's copy with the same one is up to date. `None` when
    /// that can't be told, as for the folder of a sparse checkout.
    pub(super) fn version(&self, scope: DiffScope) -> Option<u64> {
        if self.sides.is_some() && !self.by_id {
            return None;
        }
        let mut hasher = DefaultHasher::new();
        format!(
            "{scope:?} {:?} {:?} {} {:?} {:?}",
            self.status, self.finished_turns, self.undo_revert, self.base_ref, self.sides
        )
        .hash(&mut hasher);
        Some(hasher.finish())
    }

    /// Runs `git diff` between the sides, printing them as `format` (`--patch`, `--numstat`),
    /// up to `limit` bytes. `None` when there's nothing to compare. Returns whether the output
    /// was cut short.
    pub(super) async fn diff(
        &self,
        cwd: &Path,
        format: &str,
        limit: usize,
    ) -> Result<Option<(String, bool)>> {
        let Some(sides) = &self.sides else {
            return Ok(None);
        };
        let mut args = vec![
            "-c",
            "core.quotePath=false",
            // A user may have it on, and a blank line of context then has no mark to read.
            "-c",
            "diff.suppressBlankEmpty=false",
            "diff",
            format,
            "--find-renames",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
        ];
        args.extend(sides.iter().map(String::as_str));
        let env = self.objects.as_ref().map(TemporaryObjects::env);
        git_limited(cwd, &args, env.as_ref().map_or(&[], |env| env), limit)
            .await
            .map(Some)
    }
}

/// A folder in the repository's object store for what's written only to be compared: git reads
/// the repository's objects through it, and it goes with everything in it once the comparison
/// is over. A snapshot of a folder an agent works in writes each changed file whole, which in
/// the repository itself only `git gc` would remove, weeks later.
pub(super) struct TemporaryObjects {
    folder: tempfile::TempDir,
    alternates: String,
}

impl TemporaryObjects {
    /// `common_dir` is the repository's `.git`.
    pub(super) fn new(common_dir: &Path) -> Result<Self> {
        let objects = common_dir.join("objects");
        // Git's own name for such folders, so `git gc` removes one a crash left behind.
        let folder = tempfile::Builder::new()
            .prefix("tmp_objdir-agentz-")
            .tempdir_in(&objects)
            .with_context(|| format!("making a folder in {}", objects.display()))?;
        // Quoted, since the variable is a list and a path may hold its separator.
        let objects = objects.to_string_lossy();
        let alternates = format!("\"{}\"", objects.replace('\\', "\\\\").replace('"', "\\\""));
        Ok(Self { folder, alternates })
    }

    pub(super) fn env(&self) -> Vec<(&str, &str)> {
        let mut env = vec![("GIT_ALTERNATE_OBJECT_DIRECTORIES", self.alternates.as_str())];
        env.extend(
            self.folder
                .path()
                .to_str()
                .map(|folder| ("GIT_OBJECT_DIRECTORY", folder)),
        );
        env
    }
}

impl Checkpoints {
    /// The scope's sides: the checkpoints that bound the turns, or the folder as it is (t3code's
    /// working tree and branch changes).
    pub(super) async fn compare(&self, scope: DiffScope) -> Result<Comparison> {
        let cwd = &self.cwd;
        let mut comparison = Comparison {
            status: DiffStatus::Ready,
            finished_turns: Vec::new(),
            undo_revert: false,
            base_ref: None,
            sides: None,
            by_id: true,
            objects: None,
        };
        if !is_repository(cwd).await {
            comparison.status = DiffStatus::NotRepository;
            return Ok(comparison);
        }
        comparison.undo_revert = self.has_revert_undo().await?;
        comparison.finished_turns = self.finished_turns().await?;
        match scope {
            DiffScope::LatestTurn | DiffScope::All | DiffScope::Turn(_) => {
                let turns = comparison
                    .finished_turns
                    .last()
                    .map_or(0, |turn| turn.number);
                let to = match scope {
                    DiffScope::Turn(turn) if turn >= 1 && turn <= turns => turn,
                    _ => turns,
                };
                if to == 0 {
                    comparison.status = DiffStatus::NoTurns;
                    return Ok(comparison);
                }
                let from = match scope {
                    DiffScope::All => self.turn_ref(0),
                    _ => self.single_turn_start(to).await?,
                };
                comparison.sides = Some(vec![
                    format!("{from}^{{commit}}"),
                    format!("{}^{{commit}}", self.turn_ref(to)),
                ]);
                // Refs, which a revert moves. Turns' diffs aren't asked for again meanwhile.
                comparison.by_id = false;
            }
            DiffScope::WorkingTree => {
                let head = git(
                    cwd,
                    &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
                    &[],
                )
                .await
                .map(|head| head.trim().to_string())
                .unwrap_or(EMPTY_TREE.to_string());
                self.compare_folder(&mut comparison, head).await?;
            }
            DiffScope::Branch => {
                comparison.base_ref = base_ref(cwd, false).await;
                if let Some(base) = &comparison.base_ref {
                    let base_commit = format!("{base}^{{commit}}");
                    let ids = git(
                        cwd,
                        &["rev-parse", "--verify", &base_commit, "HEAD^{commit}"],
                        &[],
                    )
                    .await
                    .ok();
                    let ids = ids.as_ref().and_then(|ids| ids.trim().split_once('\n'));
                    comparison.by_id = ids.is_some();
                    let (base, head) = ids.unwrap_or((base, "HEAD"));
                    comparison.sides = Some(vec![format!("{base}...{head}")]);
                }
            }
            DiffScope::AgainstBase => {
                comparison.base_ref = base_ref(cwd, true).await;
                if let Some(base) = &comparison.base_ref {
                    // Where the branch left the base, as `base...HEAD` does, so the base's
                    // newer commits don't show as removed.
                    let fork_point = git(cwd, &["merge-base", base, "HEAD"], &[]).await.ok();
                    let by_id = fork_point.is_some();
                    let from =
                        fork_point.map_or_else(|| base.clone(), |commit| commit.trim().to_string());
                    self.compare_folder(&mut comparison, from).await?;
                    comparison.by_id &= by_id;
                }
            }
        }
        Ok(comparison)
    }

    /// Compares `from` with the folder as it is now, untracked files included.
    async fn compare_folder(&self, comparison: &mut Comparison, from: String) -> Result<()> {
        match self.temporary_snapshot().await? {
            Some((tree, objects)) => {
                comparison.sides = Some(vec![from, tree]);
                comparison.objects = Some(objects);
            }
            // A sparse checkout's tracked changes only.
            None => {
                comparison.sides = Some(vec![from]);
                comparison.by_id = false;
            }
        }
        Ok(())
    }

    /// What [`Self::diff`] adds up to, counted by git, without making the patch: a thread's
    /// header, its subthreads' rows and its inspector show no more of it.
    pub(crate) async fn counts(&self, scope: DiffScope) -> Result<DiffCounts> {
        let comparison = self.compare(scope).await?;
        let numstat = comparison.diff(&self.cwd, "--numstat", usize::MAX).await?;
        let (numstat, _) = numstat.unwrap_or_default();
        let (added, removed) = super::numstat_totals(&numstat);
        Ok(DiffCounts {
            status: comparison.status,
            files: numstat.lines().count() as u32,
            added,
            removed,
            base_ref: comparison.base_ref,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{repository, run};
    use super::*;
    use crate::checkpoints::RawDiff;
    use projects::ThreadId;

    fn checkpoints(folder: &Path) -> Checkpoints {
        Checkpoints::new(folder.to_path_buf(), "machine", ThreadId(1))
    }

    /// The panel asks every few seconds while an agent works: the same changes aren't sent
    /// again, and looking at them leaves nothing in the repository.
    #[tokio::test]
    async fn the_same_changes_are_told_without_a_diff() {
        let repo = repository().await;
        let folder = repo.path();
        let checkpoints = checkpoints(folder);
        let objects = || async { run(folder, &["count-objects"]).await };
        let before = objects().await;
        std::fs::write(folder.join("new.txt"), "one\ntwo\n").expect("written");

        let ask = |known| checkpoints.diff_unless(DiffScope::WorkingTree, known);
        let diff: RawDiff = ask(None).await.expect("a diff").expect("the first");
        assert!(diff.patch.contains("+two"), "{}", diff.patch);
        assert!(diff.version.is_some());
        assert!(ask(diff.version).await.expect("a diff").is_none());

        std::fs::write(folder.join("new.txt"), "one\ntwo\nthree\n").expect("written");
        let changed = ask(diff.version).await.expect("a diff").expect("changed");
        assert!(changed.patch.contains("+three"), "{}", changed.patch);

        // A revert to undo shows in the panel too, though the patch is the same.
        let undo = format!("{}/pre-revert", checkpoints.undo_prefix);
        run(folder, &["update-ref", &undo, "HEAD"]).await;
        assert!(ask(changed.version).await.expect("a diff").is_some());

        assert_eq!(objects().await, before);
        let left: Vec<_> = std::fs::read_dir(folder.join(".git/objects"))
            .expect("the objects")
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|name| name.starts_with("tmp_"))
            .collect();
        assert_eq!(left, Vec::<String>::new());
    }

    /// The figures a thread's header shows are the panel's, a patch too large to send included.
    #[tokio::test]
    async fn counts_are_the_diffs() {
        let repo = repository().await;
        let folder = repo.path();
        let checkpoints = checkpoints(folder);
        std::fs::write(folder.join("new.txt"), "one\ntwo\n").expect("written");
        std::fs::write(folder.join("picture.bin"), [0, 159, 146, 150]).expect("written");
        let counts = checkpoints
            .counts(DiffScope::WorkingTree)
            .await
            .expect("counts");
        let diff = checkpoints
            .diff(DiffScope::WorkingTree)
            .await
            .expect("a diff");
        let files = agentz_protocol::diff::parse_patch(&diff.patch);
        assert_eq!(counts.files as usize, files.len());
        assert_eq!((counts.files, counts.added, counts.removed), (2, 2, 0));

        let none = checkpoints.counts(DiffScope::All).await.expect("counts");
        assert_eq!(none.status, DiffStatus::NoTurns);
    }

    /// Git can leave a blank line of context without its mark, as the user's config may have
    /// it do: it's still a line, and those after it keep their numbers.
    #[tokio::test]
    async fn blank_lines_stay_in_the_patch() {
        let repo = repository().await;
        let folder = repo.path();
        run(folder, &["config", "diff.suppressBlankEmpty", "true"]).await;
        std::fs::write(folder.join("blank.txt"), "one\n\ntwo\n").expect("written");
        run(folder, &["add", "."]).await;
        run(folder, &["commit", "-q", "-m", "blank"]).await;
        std::fs::write(folder.join("blank.txt"), "one\n\nthree\n").expect("written");
        let diff = checkpoints(folder)
            .diff(DiffScope::WorkingTree)
            .await
            .expect("a diff");
        let files = agentz_protocol::diff::parse_patch(&diff.patch);
        assert_eq!(files[0].first_changed_line(), Some(3));
        assert_eq!(files[0].hunks[0].lines.len(), 4);
    }
}
