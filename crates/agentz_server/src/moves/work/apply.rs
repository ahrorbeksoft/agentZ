//! Making a thread a folder from the work another machine sent.
//!
//! What's about to be made is noted ([`WorkUndo`]) before it is, so whatever fails, a crash of
//! the server included, [`undo`] leaves the repository's branches, worktrees and refs as they
//! were. The folder is compared with what was sent before anything goes by it.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use agentz_protocol::thread_move::{MoveId, MoveNote};
use anyhow::{Context as _, Result, bail};
use projects::{Workspace, WorkspaceKind};
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use super::back::{Back, WentBack, go_back, put_back};
use super::{
    MOVE_REF_ROOT, PrivateIndexes, SentWork, delete_refs, differing, files_count, git_with_input,
    listed, update_refs, with_private, write_tree,
};
use crate::checkpoints::Checkpoints;
use crate::git::{NO_HOOKS, git, ref_exists};
use crate::workspaces::{self, SentBranch};

/// How long asking the project's remote for commits it lacks may take.
const FETCH_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the submodules may take. The other machine waits with the thread shut meanwhile, and
/// they can be fetched later as well.
const SUBMODULES_TIMEOUT: Duration = Duration::from_secs(120);
/// Without one of the newest commits sent here, the remote is asked for them first.
const NEWEST: usize = 20;

pub(crate) struct ApplyWork<'a> {
    pub id: &'a MoveId,
    /// The project's folder here.
    pub repo: &'a Path,
    pub data_dir: &'a Path,
    pub sent: &'a SentWork,
    pub bundle: &'a Path,
    /// The branch it gets when it can't have the one it had.
    pub title_branch: &'a str,
    /// Folders an earlier try had begun when its server died. Its git may still run, and as it
    /// fails it deletes what's at that name.
    pub not_again: &'a [PathBuf],
    /// The thread's checkpoints, in the folder it's given.
    pub checkpoints: &'a (dyn Fn(PathBuf) -> Checkpoints + Sync),
    /// The folder it left here before, for one that comes back.
    pub back: Option<&'a Back>,
    /// Keeps what's about to be made, on disk, before it is.
    pub note_undo: &'a (dyn Fn(&WorkUndo) -> Result<()> + Sync),
    /// The step to fail at (tests).
    #[cfg(test)]
    pub fail_at: Option<&'static str>,
    /// Makes a pasture where the disk would copy the project in full (tests).
    #[cfg(test)]
    pub copies_in_full: bool,
}

/// The folder made.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Applied {
    pub workspace: Workspace,
    pub note: Option<MoveNote>,
    /// It's the one the thread left.
    pub went_back: bool,
}

/// What a move made of a thread's folder, to take away again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct WorkUndo {
    pub(super) id: MoveId,
    /// Where the move's refs are.
    pub(super) repo: PathBuf,
    made: Option<Made>,
    #[serde(default)]
    pub(super) went_back: Option<WentBack>,
    /// The thread's own refs of the time before it left, which the ones it comes with replace.
    #[serde(default)]
    old_refs: Option<OldRefs>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct OldRefs {
    repository: PathBuf,
    prefixes: Vec<String>,
    /// Each with its commit.
    refs: Vec<(String, String)>,
}

impl WorkUndo {
    /// Notes the refs under `prefixes`, to have them back.
    pub(super) async fn keep_refs(&mut self, repository: &Path, prefixes: &[&str]) -> Result<()> {
        let prefixes: Vec<String> = prefixes.iter().map(|prefix| format!("{prefix}/")).collect();
        let mut args = vec!["for-each-ref", "--format=%(refname) %(objectname)"];
        args.extend(prefixes.iter().map(String::as_str));
        let refs = git(repository, &args, &[])
            .await?
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(name, commit)| (name.to_string(), commit.to_string()))
            .collect();
        self.old_refs = Some(OldRefs {
            repository: repository.to_path_buf(),
            prefixes,
            refs,
        });
        Ok(())
    }

    /// Takes the noted refs away, as the thread comes with its own.
    pub(super) async fn forget_kept_refs(&self, repository: &Path) -> Result<()> {
        for prefix in self.old_refs.iter().flat_map(|old| &old.prefixes) {
            delete_refs(repository, prefix).await?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Made {
    kind: WorkspaceKind,
    path: PathBuf,
    branch: SentBranch,
}

/// Which of `commits` the repository has with all their history, asking its remote first when
/// it has none of the newest.
pub(crate) async fn has_commits(repo: &Path, commits: &[String]) -> Result<Vec<String>> {
    let has = reachable(repo, commits).await?;
    let has_newest = commits
        .iter()
        .take(NEWEST)
        .any(|commit| has.contains(commit));
    if has_newest || commits.is_empty() {
        return Ok(has);
    }
    // Without the network the bundle brings more.
    match tokio::time::timeout(FETCH_TIMEOUT, workspaces::fetch_all_quietly(repo)).await {
        Ok(fetched) => {
            fetched.log_err();
        }
        Err(_) => log::info!("asking {}'s remote took too long", repo.display()),
    }
    reachable(repo, commits).await
}

/// The commits a ref of the repository reaches, in their order.
async fn reachable(repo: &Path, commits: &[String]) -> Result<Vec<String>> {
    let hashes: Vec<&String> = commits
        .iter()
        .filter(|commit| commit.len() >= 40 && commit.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .collect();
    let asked: String = hashes.iter().map(|commit| format!("{commit}\n")).collect();
    let known = git_with_input(
        repo,
        &["cat-file", "--batch-check=%(objecttype) %(objectname)"],
        &[],
        asked.as_bytes(),
    )
    .await?;
    let known = String::from_utf8_lossy(&known).into_owned();
    let known: Vec<&str> = known
        .lines()
        .filter_map(|line| line.strip_prefix("commit "))
        .collect();
    if known.is_empty() {
        return Ok(Vec::new());
    }
    let mut revisions = known.join("\n");
    revisions.push('\n');
    let unnamed = git_with_input(
        repo,
        &["rev-list", "--stdin", "--not", "--all"],
        &[],
        revisions.as_bytes(),
    )
    .await?;
    let unnamed = String::from_utf8_lossy(&unnamed).into_owned();
    let unnamed: std::collections::HashSet<&str> = unnamed.lines().collect();
    Ok(hashes
        .into_iter()
        .filter(|commit| known.contains(&commit.as_str()) && !unnamed.contains(commit.as_str()))
        .cloned()
        .collect())
}

impl WorkUndo {
    /// The folder it was making.
    pub(crate) fn folder(&self) -> Option<&Path> {
        self.made.as_ref().map(|made| made.path.as_path())
    }
}

/// Makes the folder, or nothing.
pub(crate) async fn apply(work: ApplyWork<'_>) -> Result<Applied> {
    let mut undone = WorkUndo {
        id: work.id.clone(),
        repo: work.repo.to_path_buf(),
        made: None,
        went_back: None,
        old_refs: None,
    };
    let applied = make(&work, &mut undone).await;
    if applied.is_err() {
        undo(&undone).await.log_err();
    }
    applied
}

async fn make(work: &ApplyWork<'_>, undo: &mut WorkUndo) -> Result<Applied> {
    let ApplyWork {
        repo,
        data_dir,
        sent,
        ..
    } = *work;
    sent.check(repo).await?;
    (work.note_undo)(undo)?;
    if let Some(applied) = go_back(work, undo).await? {
        return Ok(applied);
    }
    let kind = workspaces::workspace_kind_for(repo, data_dir, sent.kind).await;
    #[cfg(test)]
    let kind = if work.copies_in_full { sent.kind } else { kind };
    // A worktree's branch is chosen by the commits, which the repository has to have.
    if kind == WorkspaceKind::Worktree {
        work.step("fetch")?;
        take_in(repo, work).await?;
    }
    work.step("branch")?;
    let (path, branch) = workspaces::place_for_sent(
        repo,
        data_dir,
        kind,
        sent.branch.as_deref(),
        &sent.head,
        work.title_branch,
        work.not_again,
    )
    .await?;
    let checkpoints = (work.checkpoints)(path.clone());
    let prefixes = checkpoints.ref_prefixes();
    undo.made = Some(Made {
        kind,
        path: path.clone(),
        branch: branch.clone(),
    });
    // A pasture is a repository of its own, whose copy has none of them.
    if kind == WorkspaceKind::Worktree {
        undo.keep_refs(repo, &prefixes).await?;
    }
    (work.note_undo)(undo)?;
    work.step("folder")?;
    match kind {
        WorkspaceKind::Worktree => {
            workspaces::make_worktree(repo, &path, &branch, &sent.head).await?
        }
        WorkspaceKind::Pasture => {
            workspaces::copy_for_pasture(repo, &path).await?;
            work.step("fetch")?;
            take_in(&path, work).await?;
            workspaces::put_on_branch(&path, &branch.name, &sent.head).await?;
        }
    }
    work.fill(&path, kind == WorkspaceKind::Pasture).await?;
    if kind == WorkspaceKind::Pasture {
        workspaces::finish_sent_pasture(repo, &path).await?;
    }
    undo.forget_kept_refs(&path).await?;
    work.name_refs(&path, &branch.name).await?;
    let holder = if kind == WorkspaceKind::Pasture {
        &path
    } else {
        repo
    };
    delete_refs(holder, &format!("{MOVE_REF_ROOT}/{}/", work.id.0)).await?;
    work.step("done")?;
    Ok(Applied {
        note: branch.note,
        went_back: false,
        workspace: Workspace {
            kind,
            path,
            branch: Some(branch.name),
            base: base_of(repo).await,
            created_at: SystemTime::now(),
            removed: false,
        },
    })
}

impl ApplyWork<'_> {
    /// Writes what was sent over the commit the folder is at, and checks that it's all there.
    /// `is_copy` for one with other files in it already, whose new ones go.
    pub(super) async fn fill(&self, path: &Path, is_copy: bool) -> Result<()> {
        let sent = self.sent;
        self.step("files")?;
        git(
            path,
            &with_private(&["read-tree", "--reset", "-u", &sent.tree]),
            &[],
        )
        .await
        .context("writing its files")?;
        if is_copy {
            // The copy brought the new files somebody has in the project here, which aren't
            // this thread's. Ignored ones stay: they're why it's a pasture.
            git(path, &with_private(&["clean", "-fdq"]), &[]).await?;
        }
        self.step("index")?;
        git(
            path,
            &with_private(&["read-tree", "--reset", &sent.index_tree]),
            &[],
        )
        .await?;
        // Fills in the files' times; it fails for each that differs from the index.
        git(
            path,
            &with_private(&["update-index", "-q", "--refresh"]),
            &[],
        )
        .await
        .ok();
        self.step("submodules")?;
        match tokio::time::timeout(SUBMODULES_TIMEOUT, workspaces::init_submodules(path)).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                log::warn!("submodules in {} are empty: {error:#}", path.display())
            }
            Err(_) => {
                log::warn!("submodules in {} took too long", path.display());
                // Half a one would read as changed.
                git(path, &["submodule", "deinit", "--all", "--force"], &[])
                    .await
                    .log_err();
            }
        }
        self.step("compare")?;
        compare(path, sent).await
    }

    /// The branch's upstream, and the thread's checkpoints by the thread's own refs.
    pub(super) async fn name_refs(&self, path: &Path, branch: &str) -> Result<()> {
        self.step("refs")?;
        if let Some(upstream) = &self.sent.upstream
            && ref_exists(path, &format!("refs/remotes/{upstream}")).await
        {
            let upstream = format!("--set-upstream-to={upstream}");
            git(path, &["branch", &upstream, branch], &[])
                .await
                .log_err();
        }
        let checkpoints = (self.checkpoints)(path.to_path_buf());
        let prefixes = checkpoints.ref_prefixes();
        let mut create = String::new();
        for reference in &self.sent.refs {
            let prefix = prefixes
                .get(reference.root)
                .context("a checkpoint of a kind this server doesn't know")?;
            create.push_str(&format!(
                "update {prefix}/{} {}\n",
                reference.name, reference.commit
            ));
        }
        update_refs(path, &create).await
    }
}

/// What the project's folder is on: what a workspace made here would start from.
async fn base_of(repo: &Path) -> Option<String> {
    workspaces::current_branch(repo).await.log_err().flatten()
}

/// Brings the bundle's commits into the repository, named by the move's own refs.
pub(super) async fn take_in(repository: &Path, work: &ApplyWork<'_>) -> Result<()> {
    let refs = format!("{MOVE_REF_ROOT}/{}/*", work.id.0);
    let bundle = work.bundle.to_string_lossy();
    git(
        repository,
        &[
            NO_HOOKS[0],
            NO_HOOKS[1],
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-auto-gc",
            "--no-write-fetch-head",
            "--no-recurse-submodules",
            &bundle,
            &format!("+{refs}:{refs}"),
        ],
        &[],
    )
    .await
    .context("reading the commits and changes it was sent")?;
    // The trees the folder is made of came with it.
    for (commit, tree) in [
        (&work.sent.index_commit, &work.sent.index_tree),
        (&work.sent.tree_commit, &work.sent.tree),
    ] {
        let has = git(
            repository,
            &["rev-parse", &format!("{commit}^{{tree}}")],
            &[],
        )
        .await?;
        anyhow::ensure!(has.trim() == *tree, "it was sent other files than it named");
    }
    Ok(())
}

/// The folder has what was sent, file for file: one that can't keep some names (two that
/// differ only in case, one Windows has no way to write) is no place for the thread.
async fn compare(path: &Path, sent: &SentWork) -> Result<()> {
    let (tree, index_tree) = trees_of_sent(path, sent).await?;
    let mut lost = Vec::new();
    for (sent, now) in [(&sent.tree, &tree), (&sent.index_tree, &index_tree)] {
        for file in differing(path, sent, now).await? {
            // Line endings alone are this machine's git's to choose.
            let numbers = git(
                path,
                &[
                    "diff",
                    "--numstat",
                    "--ignore-cr-at-eol",
                    "--no-renames",
                    sent,
                    now,
                    "--",
                    &format!(":(top,literal){file}"),
                ],
                &[],
            )
            .await?;
            let only_line_endings = {
                let exists = git(path, &["cat-file", "-e", &format!("{now}:{file}")], &[])
                    .await
                    .is_ok();
                exists && (numbers.trim().is_empty() || numbers.starts_with("0\t0\t"))
            };
            if !only_line_endings && !lost.contains(&file) {
                lost.push(file);
            }
        }
    }
    if lost.is_empty() {
        return Ok(());
    }
    bail!(
        "{} can't be kept there as they are here: {}.",
        files_count(lost.len()),
        listed(&lost)
    )
}

/// What the folder and its index hold of what was sent, as trees. Read by the names that were
/// sent, as this machine may ignore some of them.
async fn trees_of_sent(path: &Path, sent: &SentWork) -> Result<(String, String)> {
    let index = git(
        path,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
        &[],
    )
    .await?;
    let mut indexes = PrivateIndexes::new(path).await?;
    let index = indexes
        .copy_of(Path::new(index.trim_end_matches(['\r', '\n'])))
        .await?;
    let index = index.to_string_lossy().into_owned();
    let env = [("GIT_INDEX_FILE", index.as_str())];
    let index_tree = write_tree(path, &env).await?;
    // Only what differs from the index is read again.
    git(
        path,
        &with_private(&["read-tree", "--reset", &sent.tree]),
        &env,
    )
    .await?;
    git(path, &with_private(&["add", "-u", ":(top)"]), &env).await?;
    Ok((write_tree(path, &env).await?, index_tree))
}

/// Takes what a move made away again.
pub(crate) async fn undo(undo: &WorkUndo) -> Result<()> {
    if let Some(made) = &undo.made {
        workspaces::unmake(&undo.repo, &made.path, made.kind, &made.branch).await?;
        // The project's folder of worktrees, if this was its only one.
        if made.kind == WorkspaceKind::Worktree
            && let Some(parent) = made.path.parent()
        {
            std::fs::remove_dir(parent).ok();
        }
    }
    if let Some(back) = &undo.went_back {
        put_back(back).await?;
    }
    if let Some(old) = &undo.old_refs {
        undo.forget_kept_refs(&old.repository).await?;
        let create: String = old
            .refs
            .iter()
            .map(|(name, commit)| format!("update {name} {commit}\n"))
            .collect();
        update_refs(&old.repository, &create).await?;
    }
    // Last, as they name what the folder was.
    delete_refs(&undo.repo, &format!("{MOVE_REF_ROOT}/{}/", undo.id.0)).await
}

impl ApplyWork<'_> {
    #[cfg(test)]
    pub(super) fn step(&self, name: &'static str) -> Result<()> {
        anyhow::ensure!(self.fail_at != Some(name), "failed at {name}");
        Ok(())
    }

    #[cfg(not(test))]
    pub(super) fn step(&self, _: &'static str) -> Result<()> {
        Ok(())
    }
}
