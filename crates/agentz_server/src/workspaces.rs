//! Worktrees and pastures, made and removed by the server on its machine.
//!
//! - **Worktrees** are t3code's: `git branch <branch> <base>`, `git worktree add <folder>
//!   <branch>`, then submodules, under `<data dir>/worktrees/<repo>/<branch>`.
//! - **Pastures** port cow's `create` (MIT, `references/cow/src/commands/create.rs`): a
//!   copy-on-write clone of the whole folder under `<data dir>/pastures/<repo>/<branch>`, its
//!   git fixed up and runtime files removed, undone if any step fails. cow's `sync`, `extract
//!   --branch` and `remove` move work between a pasture and its project.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context as _, Result};
use projects::{Workspace, WorkspaceKind};
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use crate::git::{git, is_repository};

mod branches;
mod checkout_workers;
mod checkouts;
mod commits;
mod free_branch;
mod losses;
mod pastures;
pub(crate) mod project_skills;
mod removal;
mod sent_work;
mod setup_commands;
mod sync;
#[cfg(test)]
mod tests;

pub(crate) use branches::{
    branch_for_title, current_branch, fetch_base, fetch_origin, local_branches, origin_branch_has,
    origin_default, rename_branch, temporary_branch,
};
use branches::{fetch_quietly, has_branch};
pub(crate) use checkouts::{main_checkout, project_git, repository_and_base, repository_git};
pub(crate) use commits::{has_commit, head_commit, pasture_unpushed_commits, unpushed_commits};
pub(crate) use free_branch::free_branch;
pub(crate) use losses::{Loss, losses, paused_operation_in, unsent_in_submodules};
use pastures::{Switch, copy_project, create_pasture, finish_pasture, switch_copy};
pub(crate) use pastures::{clean_build_output, is_build_output};
pub(crate) use removal::{
    delete, delete_leftovers, is_leftover, is_whole_or_cleared, may_be_away, remove, why_ask,
};
use removal::{forget_deleted_worktree_of, forget_worktree, set_aside};
pub(crate) use sent_work::{
    SentBranch, copy_for_pasture, finish_sent_pasture, make_worktree, place_for_sent,
    put_on_branch, unmake, workspace_kind_for,
};
use setup_commands::PostClone;
pub(crate) use setup_commands::{CommandProgress, CommandsStopped, SetupCommands};
pub(crate) use sync::{bring_back, sync};

pub(crate) struct NewWorkspace {
    pub kind: WorkspaceKind,
    /// The project's folder.
    pub repo: PathBuf,
    pub data_dir: PathBuf,
    pub base: Option<String>,
    pub branch: Option<String>,
    /// Fills its submodules too; otherwise [`init_submodules`] does, as a step of its own.
    pub submodules: bool,
}

/// Makes a worktree or pasture of the project on a new branch.
pub(crate) async fn create(new: NewWorkspace) -> Result<Workspace> {
    create_with(new, &SetupCommands::unwatched()).await
}

/// [`create`], telling how the project's setup commands go, which it can end.
pub(crate) async fn create_with(new: NewWorkspace, commands: &SetupCommands) -> Result<Workspace> {
    let repo = &new.repo;
    anyhow::ensure!(
        is_repository(repo).await,
        "{} isn't a git repository",
        repo.display()
    );
    let base = match new.base.filter(|base| !base.trim().is_empty()) {
        Some(base) => base,
        None => current_branch(repo).await?.unwrap_or_else(|| "HEAD".into()),
    };
    git(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{}^{{commit}}", qualify_branch(repo, &base).await),
        ],
        &[],
    )
    .await
    .with_context(|| format!("there's no branch or commit `{base}`"))?;
    let branch = match new.branch.filter(|branch| !branch.trim().is_empty()) {
        Some(branch) => branch.trim().to_string(),
        None => temporary_branch(),
    };
    git(repo, &["check-ref-format", "--branch", &branch], &[])
        .await
        .with_context(|| format!("`{branch}` isn't a valid branch name"))?;
    // git's own failure would say less (t3code checks first, too).
    anyhow::ensure!(
        !has_branch(repo, &branch).await,
        "the branch `{branch}` already exists; choose another name"
    );
    let path = workspace_path(&new.data_dir, new.kind, repo, &branch);
    anyhow::ensure!(
        !path.exists(),
        "{} already exists; remove it or choose another branch name",
        path.display()
    );
    let parent = path
        .parent()
        .context("the workspace folder has no parent")?;
    tokio::fs::create_dir_all(parent)
        .await
        .with_context(|| format!("creating {}", parent.display()))?;
    // Agents report their folder resolved (`/private/tmp`, not `/tmp`), as projects are stored.
    let path = match path.file_name() {
        Some(name) => tokio::fs::canonicalize(parent)
            .await
            .map(|path| dunce::simplified(&path).join(name))?,
        None => path,
    };
    match new.kind {
        WorkspaceKind::Worktree => create_worktree(repo, &path, &branch, &base).await?,
        WorkspaceKind::Pasture => {
            if let Err(error) = create_pasture(repo, &path, &branch, &base, commands).await {
                discard(&path).await;
                return Err(error);
            }
        }
    }
    // Best effort: a submodule that can't be fetched mustn't cost the thread its workspace
    // (t3code).
    if new.submodules
        && let Err(error) = init_submodules(&path).await
    {
        log::warn!("submodules in {} are empty: {error:#}", path.display());
    }
    Ok(Workspace {
        kind: new.kind,
        path,
        branch: Some(branch),
        base: Some(base),
        created_at: SystemTime::now(),
        removed: false,
    })
}

/// The base as a branch's full name when the repository has that branch: git reads a name a
/// branch and a tag share as the tag (t3code's `qualifyBranchName`).
async fn qualify_branch(repo: &Path, base: &str) -> String {
    if !base.starts_with("refs/") && has_branch(repo, base).await {
        format!("refs/heads/{base}")
    } else {
        base.to_string()
    }
}

/// Makes the branch, then its worktree. In one step it couldn't be told whose branch is left
/// when that fails: of two threads asking for one name at once, the one that lost would delete
/// the other's.
async fn create_worktree(repo: &Path, path: &Path, branch: &str, base: &str) -> Result<()> {
    let base = &qualify_branch(repo, base).await;
    // Without `--no-track`, a branch from `origin/main` would push to origin's `main`.
    git(repo, &["branch", "--no-track", "--", branch, base], &[]).await?;
    let added = add_worktree(repo, path, At::Branch(branch)).await;
    if added.is_err() {
        // Left behind, it would keep the same name from being tried again.
        git(repo, &["branch", "-D", "--", branch], &[])
            .await
            .log_err();
    }
    added
}

/// What a worktree has checked out as it's made.
enum At<'a> {
    Branch(&'a str),
    Commit(&'a str),
}

/// `git worktree add`. git runs the user's `post-checkout` hook once the files are there, and
/// fails if that does (git-lfs's does without git-lfs): the worktree is kept then, as git keeps
/// it. After any other failure git has deleted the folder.
async fn add_worktree(repo: &Path, path: &Path, at: At<'_>) -> Result<()> {
    let path_arg = path.to_string_lossy();
    let args = match at {
        At::Branch(branch) => vec![path_arg.as_ref(), branch],
        At::Commit(commit) => vec!["--detach", path_arg.as_ref(), commit],
    };
    let Err(error) = checkout_workers::worktree_add(repo, &args).await else {
        return Ok(());
    };
    if path.join(".git").exists() && head_commit(path).await.is_some() {
        log::warn!(
            "{} was made, but not all went well: {error:#}",
            path.display()
        );
        return Ok(());
    }
    forget_worktree(repo, path).await;
    Err(error)
}

/// `git worktree add` leaves submodules empty, and a pasture's switch may leave them behind.
pub(crate) async fn init_submodules(path: &Path) -> Result<()> {
    if !has_submodules(path) {
        return Ok(());
    }
    // Nobody can answer a login prompt for the server.
    let env = [("GIT_TERMINAL_PROMPT", "0")];
    git(
        path,
        &["submodule", "update", "--init", "--recursive"],
        &env,
    )
    .await?;
    Ok(())
}

pub(crate) fn has_submodules(folder: &Path) -> bool {
    folder.join(".gitmodules").exists()
}

/// What a workspace had checked out when a cleanup removed it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct CheckedOut {
    /// The commit it was at.
    #[serde(default)]
    pub head: Option<String>,
    /// The branch it was on, which its agent may have switched to since the workspace was made.
    #[serde(default)]
    pub branch: Option<String>,
    /// It was on no branch. Neither is known of one removed before these were noted.
    #[serde(default)]
    pub is_detached: bool,
}

impl CheckedOut {
    /// What the folder has checked out.
    pub(crate) async fn of(folder: &Path) -> Self {
        let branch = current_branch(folder).await;
        Self {
            head: head_commit(folder).await,
            is_detached: matches!(branch, Ok(None)),
            branch: branch.ok().flatten(),
        }
    }
}

/// Makes a workspace a cleanup removed again at its folder (t3code), with what it had checked
/// out: a worktree on its branch, a pasture as a new copy of the project on it. A branch that's
/// gone starts again from the commit it was at, if the project has it or can fetch it, or else
/// from the workspace's base. Returns the branch it's on now, `None` for a detached `HEAD`.
/// `commands` hears how the project's setup commands go.
pub(crate) async fn recreate(
    repo: &Path,
    workspace: &Workspace,
    was: &CheckedOut,
    commands: &SetupCommands,
) -> Result<Option<String>> {
    let path = &workspace.path;
    anyhow::ensure!(!path.exists(), "{} already exists", path.display());
    let branch = match &was.branch {
        Some(branch) => Some(branch.as_str()),
        None if was.is_detached => None,
        None => Some(
            workspace
                .branch
                .as_deref()
                .context("the workspace had no branch to check out")?,
        ),
    };
    let parent = path
        .parent()
        .context("the workspace folder has no parent")?;
    tokio::fs::create_dir_all(parent)
        .await
        .with_context(|| format!("creating {}", parent.display()))?;
    let start = match was.head.as_deref() {
        Some(head) if has_or_fetches(repo, head).await? => head.to_string(),
        _ => workspace.base.clone().unwrap_or_else(|| "HEAD".into()),
    };
    match workspace.kind {
        WorkspaceKind::Worktree => recreate_worktree(repo, path, branch, &start, was).await,
        WorkspaceKind::Pasture => {
            let made = async {
                let post_clone = PostClone::read(repo, commands).await?;
                copy_project(repo, path).await?;
                let switch = match branch {
                    Some(branch) => Switch::Reset(branch),
                    None => Switch::Detach,
                };
                switch_copy(path, switch, &start).await?;
                finish_pasture(path, post_clone, commands).await
            };
            if let Err(error) = made.await {
                discard(path).await;
                return Err(error);
            }
            Ok(branch.map(str::to_string))
        }
    }
}

async fn recreate_worktree(
    repo: &Path,
    path: &Path,
    branch: Option<&str>,
    start: &str,
    was: &CheckedOut,
) -> Result<Option<String>> {
    // The removed worktree's entry, if its folder went some other way.
    forget_worktree(repo, path).await;
    if let Some(branch) = branch {
        forget_deleted_worktree_of(repo, branch).await?;
        if !has_branch(repo, branch).await {
            create_worktree(repo, path, branch, start).await?;
            return Ok(Some(branch.to_string()));
        }
        // git checks a branch out in one place only. Another checkout having it by now, its
        // work is there from its commit, on no branch.
        let is_taken = was.branch.is_some()
            && was.head.is_some()
            && checkouts::checked_out_branches(repo)
                .await?
                .contains(branch);
        if !is_taken {
            add_worktree(repo, path, At::Branch(branch)).await?;
            return Ok(Some(branch.to_string()));
        }
    }
    add_worktree(repo, path, At::Commit(start)).await?;
    Ok(None)
}

/// Whether the project has the commit, fetching it if need be: a pasture's work pushed from there
/// is on a remote before the project has it. One no remote has now, as once its branch was merged
/// and deleted, is gone, but where a remote can't be asked it may only be out of reach: the
/// workspace made without it would go on as if its work had never been.
async fn has_or_fetches(repo: &Path, commit: &str) -> Result<bool> {
    if has_commit(repo, commit).await {
        return Ok(true);
    }
    let mut failed = None;
    for remote in git(repo, &["remote"], &[]).await?.lines() {
        match fetch_quietly(repo, remote).await {
            Ok(()) if has_commit(repo, commit).await => return Ok(true),
            Ok(()) => {}
            Err(error) => failed = Some((remote.to_string(), error)),
        }
    }
    match failed {
        Some((remote, error)) => Err(error.context(format!(
            "its work is at the commit {}, which {remote} may have",
            commit.get(..10).unwrap_or(commit)
        ))),
        None => Ok(false),
    }
}

/// Asks each of the repository's remotes for its branches, without the user having asked.
pub(crate) async fn fetch_all_quietly(repo: &Path) -> Result<()> {
    for remote in git(repo, &["remote"], &[]).await?.lines() {
        fetch_quietly(repo, remote).await?;
    }
    Ok(())
}

/// Where a new workspace of the repository goes: a folder of its branch's name.
fn workspace_path(data_dir: &Path, kind: WorkspaceKind, repo: &Path, branch: &str) -> PathBuf {
    let repo_name = repo
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "project".into());
    data_dir
        .join(folder_name(kind))
        .join(repo_name)
        .join(branch.replace('/', "-"))
}

/// The data folder's folder for the kind, which keeps one folder per repository.
pub(crate) fn folder_name(kind: WorkspaceKind) -> &'static str {
    match kind {
        WorkspaceKind::Worktree => "worktrees",
        WorkspaceKind::Pasture => "pastures",
    }
}

async fn remove_folder(path: &Path) -> Result<()> {
    tokio::fs::remove_dir_all(path)
        .await
        .with_context(|| format!("removing {}", path.display()))
}

/// Deletes what was made of a workspace that couldn't be finished. Its name is free at once,
/// for the next try; what can't be deleted now, as something still writes there, is with the
/// hourly leftovers.
async fn discard(path: &Path) {
    if path.exists()
        && let Some(aside) = set_aside(path).await.log_err()
    {
        remove_folder(&aside).await.log_err();
    }
}

fn short_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..8].to_string()
}

fn plural(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}
