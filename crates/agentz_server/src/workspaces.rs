//! Worktrees and pastures, made and removed by the server on its machine.
//!
//! - **Worktrees** are t3code's: `git worktree add -b <branch> <folder> <base>`, then
//!   submodules, under `<data dir>/worktrees/<repo>/<branch>`.
//! - **Pastures** port cow's `create` (MIT, `references/cow/src/commands/create.rs`): a
//!   copy-on-write clone of the whole folder under `<data dir>/pastures/<repo>/<branch>`, its
//!   git fixed up and runtime files removed, undone if any step fails. cow's `sync`, `extract
//!   --branch` and `remove` move work between a pasture and its project.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use agentz_protocol::workspace::WorkspaceRemoval;
use anyhow::{Context as _, Result};
use projects::{Workspace, WorkspaceKind};

use crate::git::{git, is_repository};

mod branches;
mod checkouts;
mod commits;
mod pastures;
pub(crate) mod project_skills;
mod sync;
#[cfg(test)]
mod tests;

use branches::has_branch;
pub(crate) use branches::{
    branch_for_title, current_branch, fetch_base, fetch_origin, origin_branch_has, origin_default,
    rename_branch, temporary_branch,
};
pub(crate) use checkouts::{main_checkout, project_git, repository_and_base, repository_checkouts};
pub(crate) use commits::{
    changed_files, has_commit, has_own_commits, has_unpushed_commits, head_commit,
    pasture_unpushed_commits, unpushed_commits,
};
pub(crate) use pastures::{clean_build_output, is_build_output};
use pastures::{copy_project, create_pasture, finish_pasture, switch_copy};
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
        git(
            repo,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("refs/heads/{branch}")
            ],
            &[]
        )
        .await
        .is_err(),
        "the branch `{branch}` already exists; choose another name"
    );
    let folder = folder_name(new.kind);
    let repo_name = repo
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "project".into());
    let path = new
        .data_dir
        .join(folder)
        .join(repo_name)
        .join(branch.replace('/', "-"));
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
            if let Err(error) = create_pasture(repo, &path, &branch, &base).await {
                remove_folder(&path).await.ok();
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

async fn create_worktree(repo: &Path, path: &Path, branch: &str, base: &str) -> Result<()> {
    let path_arg = path.to_string_lossy();
    let base = &qualify_branch(repo, base).await;
    // Without `--no-track`, a branch from `origin/main` would push to origin's `main`.
    git(
        repo,
        &[
            "worktree",
            "add",
            "--no-track",
            "-b",
            branch,
            &path_arg,
            base,
        ],
        &[],
    )
    .await?;
    Ok(())
}

/// `git worktree add` leaves submodules empty, and a pasture's switch may leave them behind.
pub(crate) async fn init_submodules(path: &Path) -> Result<()> {
    if !has_submodules(path) {
        return Ok(());
    }
    git(path, &["submodule", "update", "--init", "--recursive"], &[]).await?;
    Ok(())
}

pub(crate) fn has_submodules(folder: &Path) -> bool {
    folder.join(".gitmodules").exists()
}

/// Deletes the workspace's folder, keeping its branch (herdr). Without `force`, a workspace with
/// work that would be lost is left alone and the reason returned.
pub(crate) async fn remove(
    repo: &Path,
    workspace: &Workspace,
    force: bool,
) -> Result<WorkspaceRemoval> {
    let path = &workspace.path;
    match workspace.kind {
        WorkspaceKind::Worktree => {
            if !path.exists() {
                git(repo, &["worktree", "prune"], &[]).await?;
                return Ok(WorkspaceRemoval::Removed);
            }
            let path_arg = path.to_string_lossy();
            let mut args = vec!["worktree", "remove"];
            if force {
                args.push("--force");
            }
            args.push(&path_arg);
            match git(repo, &args, &[]).await {
                Ok(_) => Ok(WorkspaceRemoval::Removed),
                Err(error) if !force => Ok(WorkspaceRemoval::NeedsConfirmation(format!(
                    "{error:#}. Removing it anyway loses its changed and untracked files."
                ))),
                Err(error) => Err(error),
            }
        }
        WorkspaceKind::Pasture => {
            if !force && path.exists() {
                let mut losses = Vec::new();
                let status = git(path, &["status", "--porcelain"], &[]).await?;
                let changed = status.lines().count();
                if changed > 0 {
                    losses.push(plural(changed, "uncommitted change"));
                }
                if has_own_commits(repo, path).await {
                    losses.push("commits the project doesn't have".to_string());
                }
                if !losses.is_empty() {
                    return Ok(WorkspaceRemoval::NeedsConfirmation(format!(
                        "This pasture has {}. Removing it loses them; bring its branch to the \
                         project first to keep its commits.",
                        losses.join(" and ")
                    )));
                }
            }
            if path.exists() {
                remove_folder(path).await?;
            }
            Ok(WorkspaceRemoval::Removed)
        }
    }
}

/// Makes a worktree or pasture of the repository `folder` is in, from what `folder` has
/// checked out unless `base` says otherwise. Returns the repository's main checkout with it.
pub(crate) async fn create_from(
    folder: &Path,
    kind: WorkspaceKind,
    base: Option<String>,
    branch: Option<String>,
    data_dir: PathBuf,
) -> Result<(PathBuf, Workspace)> {
    let (repo, base) = repository_and_base(folder, base).await?;
    let workspace = create(NewWorkspace {
        kind,
        repo: repo.clone(),
        data_dir,
        base: Some(base),
        branch,
        submodules: true,
    })
    .await?;
    Ok((repo, workspace))
}

/// Makes a workspace a cleanup removed again at its folder (t3code): a worktree on its branch,
/// a pasture as a new copy of the project on it. A branch that's gone starts again from `head`,
/// the commit it was at, if the project has it, or else from the workspace's base.
pub(crate) async fn recreate(repo: &Path, workspace: &Workspace, head: Option<&str>) -> Result<()> {
    let path = &workspace.path;
    anyhow::ensure!(!path.exists(), "{} already exists", path.display());
    let branch = workspace
        .branch
        .as_deref()
        .context("the workspace had no branch to check out")?;
    let parent = path
        .parent()
        .context("the workspace folder has no parent")?;
    tokio::fs::create_dir_all(parent)
        .await
        .with_context(|| format!("creating {}", parent.display()))?;
    let start = match head {
        Some(head) if has_commit(repo, head).await => head.to_string(),
        _ => workspace.base.clone().unwrap_or_else(|| "HEAD".into()),
    };
    match workspace.kind {
        WorkspaceKind::Worktree => {
            // The removed worktree's entry, if its folder went some other way.
            git(repo, &["worktree", "prune"], &[]).await?;
            if has_branch(repo, branch).await {
                let path_arg = path.to_string_lossy();
                git(repo, &["worktree", "add", &path_arg, branch], &[]).await?;
            } else {
                create_worktree(repo, path, branch, &start).await?;
            }
        }
        WorkspaceKind::Pasture => {
            let made = async {
                copy_project(repo, path).await?;
                switch_copy(path, branch, &start, true).await?;
                finish_pasture(repo, path).await
            };
            if let Err(error) = made.await {
                remove_folder(path).await.ok();
                return Err(error);
            }
        }
    }
    Ok(())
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
