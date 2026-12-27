//! What a workspace has that would go with it: a git operation paused halfway, uncommitted
//! changes, and commits kept nowhere else. A worktree's branch and stashes are its repository's
//! and stay. A pasture is a repository of its own, so its other branches, its tags, a detached
//! `HEAD` and its stashes go too. Submodules' repositories are inside either, and are looked at
//! as t3code's storage cleanup does (`submoduleRemoval`).

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use projects::{Workspace, WorkspaceKind};
use util::ResultExt as _;

use super::commits::head_commit;
use super::plural;
use crate::git::{command, git};

/// Reads mustn't take git's index lock from under the user's own commands.
const NO_LOCKS: [(&str, &str); 1] = [("GIT_OPTIONAL_LOCKS", "0")];
/// Commits given to one git command at a time, well within the system's argument limit.
const COMMITS_PER_COMMAND: usize = 200;
/// Branches named at most, before "and 2 more".
const NAMED_BRANCHES: usize = 3;

/// What git keeps in its folder while an operation is paused, and what it's called. The status
/// can be clean meanwhile, with nothing at `HEAD` that isn't pushed: the operation has the
/// rest, local edits in its autostash included (t3code's `PAUSED_OPERATION_STATES`).
const PAUSED_OPERATION_STATES: [(&str, &str); 8] = [
    ("rebase-merge", "rebase"),
    ("rebase-apply", "rebase"),
    ("MERGE_HEAD", "merge"),
    ("MERGE_AUTOSTASH", "merge"),
    ("CHERRY_PICK_HEAD", "cherry-pick"),
    ("REVERT_HEAD", "revert"),
    // The rest of a pick or revert of several commits, once `git commit` ended a conflict.
    ("sequencer", "cherry-pick or revert"),
    ("BISECT_LOG", "bisect"),
];

/// Something removing a workspace would lose.
#[derive(Debug, PartialEq)]
pub(crate) enum Loss {
    Paused {
        operation: &'static str,
        submodule: Option<String>,
    },
    /// Files with uncommitted changes, new ones included.
    Changes(usize),
    /// Commits only the workspace has, by the branches and tags they're on.
    Commits {
        on: Vec<String>,
        /// It's a project's, which was asked for them too.
        of_project: bool,
    },
    /// A worktree's, made with no branch checked out. Its branches are the project's.
    CommitsOnNoBranch,
    Stashes(usize),
    SubmoduleCommits(String),
    /// A worktree's submodules, which git doesn't remove without being told to.
    Submodules,
}

impl Loss {
    /// As Settings › Storage says why a workspace stays: "A rebase is paused".
    pub(crate) fn reason(&self) -> String {
        match self {
            Self::Paused {
                operation,
                submodule: None,
            } => format!("A {operation} is paused"),
            Self::Paused {
                operation,
                submodule: Some(submodule),
            } => format!("A {operation} is paused in the submodule {submodule}"),
            Self::Changes(1) => "Has uncommitted changes (1 file)".into(),
            Self::Changes(count) => format!("Has uncommitted changes ({count} files)"),
            Self::SubmoduleCommits(submodule) => {
                format!("The submodule {submodule} has commits not pushed")
            }
            Self::Commits { .. }
            | Self::CommitsOnNoBranch
            | Self::Stashes(_)
            | Self::Submodules => format!("Has {}", self.noun()),
        }
    }

    /// As the question before removing it anyway lists it: "a paused rebase".
    pub(super) fn noun(&self) -> String {
        match self {
            Self::Paused {
                operation,
                submodule: None,
            } => format!("a paused {operation}"),
            Self::Paused {
                operation,
                submodule: Some(submodule),
            } => format!("a paused {operation} in the submodule {submodule}"),
            Self::Changes(count) => plural(*count, "uncommitted change"),
            Self::Commits { on, of_project } => format!(
                "commits on {} {}",
                named(on),
                if *of_project {
                    "the project doesn't have"
                } else {
                    "no remote has"
                }
            ),
            Self::CommitsOnNoBranch => "commits on no branch".into(),
            Self::Stashes(1) => "1 stash".into(),
            Self::Stashes(count) => format!("{count} stashes"),
            Self::SubmoduleCommits(submodule) => {
                format!("commits not pushed in the submodule {submodule}")
            }
            Self::Submodules => "submodules checked out".into(),
        }
    }
}

/// `a`, `a and b`, or `a, b, c and 2 more`.
fn named(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] if rest.len() < NAMED_BRANCHES => {
            format!("{} and {last}", rest.join(", "))
        }
        names => format!(
            "{} and {} more",
            names[..NAMED_BRANCHES].join(", "),
            names.len() - NAMED_BRANCHES
        ),
    }
}

/// A repository to ask git about: the folder's, or a submodule's by its git folder. That one is
/// read with the workspace as its working tree, since its own setting may name a folder that's
/// gone, where git refuses to run (t3code).
struct Repository {
    folder: PathBuf,
    git_dir: Option<PathBuf>,
}

impl Repository {
    fn at(folder: &Path) -> Self {
        Self {
            folder: folder.to_path_buf(),
            git_dir: None,
        }
    }

    fn arguments(&self, args: &[&str]) -> Vec<String> {
        let mut arguments = Vec::new();
        if let Some(git_dir) = &self.git_dir {
            arguments.push(format!("--git-dir={}", git_dir.display()));
            arguments.push(format!("--work-tree={}", self.folder.display()));
        }
        arguments.extend(args.iter().map(|arg| arg.to_string()));
        arguments
    }

    async fn git(&self, args: &[&str]) -> Result<String> {
        let arguments = self.arguments(args);
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        git(&self.folder, &arguments, &NO_LOCKS).await
    }

    async fn exit_code(&self, args: &[&str]) -> Option<i32> {
        let arguments = self.arguments(args);
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        child_process::output(&mut command(&self.folder, &arguments, &NO_LOCKS))
            .await
            .log_err()?
            .status
            .code()
    }

    /// Its git folder, resolved: a linked worktree's is its own in the repository's.
    async fn git_dir(&self) -> Result<PathBuf> {
        let git_dir = self.git(&["rev-parse", "--absolute-git-dir"]).await?;
        let git_dir = Path::new(git_dir.trim_end_matches(['\r', '\n']));
        dunce::canonicalize(git_dir).with_context(|| format!("resolving {}", git_dir.display()))
    }
}

/// What removing the workspace would lose, the first thing being the one to tell. `repo` is its
/// project's folder, or its own for a pasture no project keeps, whose commits only the remotes
/// may have then, as they may when the project's folder is gone.
pub(crate) async fn losses(repo: &Path, workspace: &Workspace) -> Result<Vec<Loss>> {
    let path = &workspace.path;
    let own = Repository::at(path);
    let git_dir = own.git_dir().await?;
    let project = (repo != path && repo.exists()).then(|| Repository::at(repo));

    let mut losses = Vec::new();
    if let Some(operation) = paused_operation(&own, &git_dir).await {
        losses.push(Loss::Paused {
            operation,
            submodule: None,
        });
    }
    let changed = changed_files(path).await?;
    if changed > 0 {
        losses.push(Loss::Changes(changed));
    }
    match workspace.kind {
        WorkspaceKind::Worktree => {
            if has_commits_on_no_branch(&own).await? {
                losses.push(Loss::CommitsOnNoBranch);
            }
        }
        WorkspaceKind::Pasture => {
            let OwnCommits { on, stashes } = own_commits(&own, project.as_ref()).await?;
            if !on.is_empty() {
                losses.push(Loss::Commits {
                    on,
                    of_project: project.is_some(),
                });
            }
            if stashes > 0 {
                losses.push(Loss::Stashes(stashes));
            }
        }
    }
    let submodules = submodules(&own, &git_dir, project.as_ref()).await?;
    let has_submodules = !submodules.is_empty();
    for submodule in submodules {
        if let Some(operation) = paused_operation(&submodule.repository, &submodule.git_dir).await {
            losses.push(Loss::Paused {
                operation,
                submodule: Some(submodule.name.clone()),
            });
        }
        let OwnCommits { on, stashes } =
            own_commits(&submodule.repository, submodule.projects.as_ref()).await?;
        if !on.is_empty() || stashes > 0 {
            losses.push(Loss::SubmoduleCommits(submodule.name));
        }
    }
    if has_submodules && workspace.kind == WorkspaceKind::Worktree {
        losses.push(Loss::Submodules);
    }
    Ok(losses)
}

/// Files with uncommitted changes, whatever the user's git settings leave out of the status:
/// new files, and submodules'.
async fn changed_files(folder: &Path) -> Result<usize> {
    let status = git(
        folder,
        &[
            "status",
            "--porcelain",
            "--untracked-files=normal",
            "--ignore-submodules=none",
        ],
        &NO_LOCKS,
    )
    .await?;
    Ok(status.lines().count())
}

/// The operation paused in the repository, a rebase before the pick it stopped at.
async fn paused_operation(repository: &Repository, git_dir: &Path) -> Option<&'static str> {
    let paused = PAUSED_OPERATION_STATES
        .iter()
        .find(|(state, _)| git_dir.join(state).symlink_metadata().is_ok());
    if let Some((_, operation)) = paused {
        return Some(operation);
    }
    // Refs in a reftable have a single stopped pick or revert among them, with no file
    // (t3code's `pausedOperationRef`).
    if git_dir.join("reftable").exists() {
        for (reference, operation) in [
            ("CHERRY_PICK_HEAD", "cherry-pick"),
            ("REVERT_HEAD", "revert"),
        ] {
            // 2 says there's no such ref. Any other failure may hide one.
            if repository
                .exit_code(&["show-ref", "--exists", reference])
                .await
                != Some(2)
            {
                return Some(operation);
            }
        }
    }
    None
}

/// Drops the paused operations a copy of the project came with, which are the project's to
/// finish: on its own branch the copy would only look as if one were its own.
pub(super) async fn forget_paused_operations(copy: &Path) -> Result<()> {
    let git_dir = copy.join(".git");
    for (state, _) in PAUSED_OPERATION_STATES {
        let state = git_dir.join(state);
        let Ok(metadata) = tokio::fs::symlink_metadata(&state).await else {
            continue;
        };
        if metadata.is_dir() {
            super::remove_folder(&state).await?;
        } else {
            tokio::fs::remove_file(&state)
                .await
                .with_context(|| format!("removing {}", state.display()))?;
        }
    }
    Ok(())
}

/// Whether a worktree's `HEAD` is detached at commits only it holds.
async fn has_commits_on_no_branch(worktree: &Repository) -> Result<bool> {
    if head_commit(&worktree.folder).await.is_none() {
        return Ok(false);
    }
    let own = worktree
        .git(&[
            "rev-list",
            "--max-count=1",
            "HEAD",
            "--not",
            "--branches",
            "--tags",
            "--remotes",
        ])
        .await?;
    Ok(!own.trim().is_empty())
}

struct OwnCommits {
    /// The branches and tags with some, or "no branch" for a detached `HEAD`.
    on: Vec<String>,
    stashes: usize,
}

/// The commits only `repository` has: neither the project's (`other`) nor, as last fetched or
/// pushed there, a remote.
async fn own_commits(repository: &Repository, other: Option<&Repository>) -> Result<OwnCommits> {
    let mut tips: Vec<(String, String)> = Vec::new();
    // A tag of its own has its commit after the tag's.
    let refs = repository
        .git(&[
            "for-each-ref",
            "--format=%(objecttype) %(objectname) %(*objecttype) %(*objectname) %(refname)",
            "refs/heads",
            "refs/tags",
        ])
        .await?;
    for line in refs.lines() {
        let fields: Vec<&str> = line.splitn(5, ' ').collect();
        let &[kind, commit, tagged_kind, tagged_commit, name] = fields.as_slice() else {
            continue;
        };
        let commit = match (kind, tagged_kind) {
            ("commit", _) => commit,
            (_, "commit") => tagged_commit,
            // A tag of a file, say.
            _ => continue,
        };
        let name = match name.strip_prefix("refs/heads/") {
            Some(branch) => branch.to_string(),
            None => format!(
                "the tag {}",
                name.strip_prefix("refs/tags/").unwrap_or(name)
            ),
        };
        tips.push((name, commit.to_string()));
    }
    let is_detached = repository
        .git(&["symbolic-ref", "--quiet", "HEAD"])
        .await
        .is_err();
    if is_detached
        && let Ok(head) = repository
            .git(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])
            .await
    {
        tips.push(("no branch".into(), head.trim().to_string()));
    }
    let stashes: BTreeSet<String> = repository
        .git(&["stash", "list", "--format=%H"])
        .await?
        .split_whitespace()
        .map(str::to_string)
        .collect();

    let commits: BTreeSet<&str> = tips
        .iter()
        .map(|(_, commit)| commit.as_str())
        .chain(stashes.iter().map(String::as_str))
        .collect();
    let missing = missing_commits(other, commits).await;
    let mut unpushed = HashSet::new();
    for commit in &missing {
        if stashes.contains(*commit) {
            continue;
        }
        let beyond_remotes = repository
            .git(&["rev-list", "--max-count=1", commit, "--not", "--remotes"])
            .await?;
        if !beyond_remotes.trim().is_empty() {
            unpushed.insert(commit.to_string());
        }
    }
    let stashes = stashes
        .iter()
        .filter(|stash| missing.contains(stash.as_str()))
        .count();
    Ok(OwnCommits {
        on: tips
            .into_iter()
            .filter(|(_, commit)| unpushed.contains(commit))
            .map(|(name, _)| name)
            .collect(),
        stashes,
    })
}

/// Which of `commits` the repository doesn't have. A commit it has comes with all before it.
async fn missing_commits<'a>(
    repository: Option<&Repository>,
    commits: BTreeSet<&'a str>,
) -> BTreeSet<&'a str> {
    let Some(repository) = repository else {
        return commits;
    };
    let mut missing = commits.clone();
    let commits: Vec<&str> = commits.into_iter().collect();
    for commits in commits.chunks(COMMITS_PER_COMMAND) {
        let mut args = vec!["rev-list", "--no-walk", "--ignore-missing"];
        args.extend(commits);
        // Commits it can't be asked for may be lost.
        let Some(present) = repository.git(&args).await.log_err() else {
            continue;
        };
        for commit in present.split_whitespace() {
            missing.remove(commit);
        }
    }
    missing
}

struct Submodule {
    name: String,
    git_dir: PathBuf,
    repository: Repository,
    /// The project's repository of the same submodule.
    projects: Option<Repository>,
}

/// The submodules' repositories inside the workspace, those not checked out now included:
/// under `modules` in its git folder, or in the submodule's own folder.
async fn submodules(
    own: &Repository,
    git_dir: &Path,
    project: Option<&Repository>,
) -> Result<Vec<Submodule>> {
    let modules = git_dir.join("modules");
    if !modules.exists() && !super::has_submodules(&own.folder) {
        return Ok(Vec::new());
    }
    let mut pending = vec![modules.clone()];
    let checked_out = own
        .git(&[
            "submodule",
            "foreach",
            "--recursive",
            "--quiet",
            "git rev-parse --absolute-git-dir",
        ])
        .await
        .context("reading its submodules")?;
    pending.extend(checked_out.lines().map(PathBuf::from));
    let found = tokio::task::spawn_blocking(move || repositories_in(pending))
        .await
        .context("reading its submodules")??;

    let folder = dunce::canonicalize(&own.folder)
        .with_context(|| format!("resolving {}", own.folder.display()))?;
    let project = match project {
        Some(project) => Some((project.folder.clone(), project.git_dir().await?)),
        None => None,
    };
    Ok(found
        .into_iter()
        .map(|submodule| {
            // Where the project has its own of it: a pasture is a copy, and a worktree's git
            // folder has `modules` as the repository's does.
            let projects = project.as_ref().and_then(|(project, project_git_dir)| {
                let theirs = match submodule.strip_prefix(git_dir) {
                    Ok(inside) => project_git_dir.join(inside),
                    Err(_) => project.join(submodule.strip_prefix(&folder).ok()?),
                };
                theirs.exists().then(|| Repository {
                    folder: project.clone(),
                    git_dir: Some(theirs),
                })
            });
            let name = submodule
                .strip_prefix(&modules)
                .or_else(|_| submodule.strip_prefix(&folder))
                .unwrap_or(&submodule)
                .to_string_lossy()
                .replace('\\', "/")
                .replace("/modules/", "/");
            Submodule {
                name: name.strip_suffix("/.git").unwrap_or(&name).to_string(),
                repository: Repository {
                    folder: own.folder.clone(),
                    git_dir: Some(submodule.clone()),
                },
                git_dir: submodule,
                projects,
            }
        })
        .collect())
}

/// The git folders in `pending` and under them, by name. A submodule named `libs/parser` keeps
/// its in `modules/libs/parser`, and its own submodules' in `modules` there.
fn repositories_in(mut pending: Vec<PathBuf>) -> Result<BTreeSet<PathBuf>> {
    let mut found = BTreeSet::new();
    let mut seen = HashSet::new();
    while let Some(folder) = pending.pop() {
        if !folder.exists() {
            continue;
        }
        let folder = dunce::canonicalize(&folder)
            .with_context(|| format!("resolving {}", folder.display()))?;
        if !seen.insert(folder.clone()) {
            continue;
        }
        if folder.join("HEAD").exists() {
            pending.push(folder.join("modules"));
            found.insert(folder);
            continue;
        }
        let entries =
            std::fs::read_dir(&folder).with_context(|| format!("reading {}", folder.display()))?;
        for entry in entries {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                pending.push(entry.path());
            }
        }
    }
    Ok(found)
}
