//! The repository a folder is in and its checkouts: git's worktrees and the pastures recorded
//! on its project, and what a new workspace of it can start from.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use agentz_protocol::workspace::{
    Checkout, GitBranch, PastureSupport, ProjectGit, RepositoryCheckouts,
};
use anyhow::Result;
use projects::{Workspace, WorkspaceKind};

use super::branches::{current_branch, local_branches, origin_branches, origin_default_branch};
use super::pastures::pasture_support;
use crate::git::{git, is_repository};

/// The repository's main checkout, also from inside one of its worktrees.
pub(crate) async fn main_checkout(folder: &Path) -> Result<PathBuf> {
    let common_dir = git(
        folder,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        &[],
    )
    .await?;
    let common_dir = PathBuf::from(common_dir.trim());
    if common_dir.file_name().is_some_and(|name| name == ".git")
        && let Some(root) = common_dir.parent()
    {
        return Ok(root.to_path_buf());
    }
    // A bare repository's or a separate git dir's checkout: the folder's own top.
    let top_level = git(folder, &["rev-parse", "--show-toplevel"], &[]).await?;
    Ok(PathBuf::from(top_level.trim()))
}

/// The main checkout of the repository `folder` is in, and what a new branch starts from:
/// `base`, or what `folder` has checked out (its commit when it's detached).
pub(crate) async fn repository_and_base(
    folder: &Path,
    base: Option<String>,
) -> Result<(PathBuf, String)> {
    anyhow::ensure!(
        is_repository(folder).await,
        "{} isn't in a git repository",
        folder.display()
    );
    let repo = main_checkout(folder).await?;
    let base = match base.filter(|base| !base.trim().is_empty()) {
        Some(base) => base,
        None => match current_branch(folder).await? {
            Some(branch) => branch,
            None => git(folder, &["rev-parse", "HEAD"], &[])
                .await?
                .trim()
                .to_string(),
        },
    };
    Ok((repo, base))
}

/// The repository `folder` is in, with what `folder` has checked out, and its checkouts:
/// git's worktrees, then the pastures recorded on a project at its main checkout.
pub(crate) async fn repository_checkouts(
    folder: &Path,
    data_dir: &Path,
    project_workspaces: &[(PathBuf, Vec<Workspace>)],
) -> Result<RepositoryCheckouts> {
    anyhow::ensure!(
        is_repository(folder).await,
        "{} isn't in a git repository",
        folder.display()
    );
    let root = main_checkout(folder).await?;
    let mut git = project_git(&root, data_dir).await;
    git.branch = current_branch(folder).await.ok().flatten();
    let mut checkouts = worktrees(&root).await?;
    let pastures = project_workspaces
        .iter()
        .filter(|(path, _)| *path == root)
        .flat_map(|(_, workspaces)| workspaces)
        .filter(|workspace| workspace.kind == WorkspaceKind::Pasture && workspace.path.exists());
    for pasture in pastures {
        let branch = current_branch(&pasture.path).await.ok().flatten();
        checkouts.push(Checkout {
            path: pasture.path.clone(),
            branch: branch.or_else(|| pasture.branch.clone()),
            kind: Some(WorkspaceKind::Pasture),
        });
    }
    Ok(RepositoryCheckouts {
        git,
        checkouts,
        data_dir: String::new(),
    })
}

/// The repository's checkouts as `git worktree list` has them, the main one first. Bare and
/// prunable (deleted) ones are left out.
pub(crate) async fn worktrees(repo: &Path) -> Result<Vec<Checkout>> {
    let output = git(repo, &["worktree", "list", "--porcelain"], &[]).await?;
    Ok(parse_worktree_list(&output))
}

/// herdr's `parse_worktree_list_porcelain`.
pub(super) fn parse_worktree_list(output: &str) -> Vec<Checkout> {
    let mut checkouts = Vec::new();
    for (index, entry) in output.split("\n\n").enumerate() {
        let mut path = None;
        let mut branch = None;
        let mut is_skipped = false;
        for line in entry.lines() {
            if let Some(value) = line.strip_prefix("worktree ") {
                path = Some(PathBuf::from(value));
            } else if let Some(value) = line.strip_prefix("branch ") {
                branch = Some(
                    value
                        .strip_prefix("refs/heads/")
                        .unwrap_or(value)
                        .to_string(),
                );
            } else if line == "bare" || line.starts_with("prunable") {
                is_skipped = true;
            }
        }
        if let Some(path) = path.filter(|_| !is_skipped) {
            let kind = (index > 0).then_some(WorkspaceKind::Worktree);
            checkouts.push(Checkout { path, branch, kind });
        }
    }
    checkouts
}

/// The project's branches and how a pasture of it would be made.
pub(crate) async fn project_git(repo: &Path, data_dir: &Path) -> ProjectGit {
    if !is_repository(repo).await {
        return ProjectGit::default();
    }
    let branch = current_branch(repo).await.ok().flatten();
    let local = local_branches(repo).await.unwrap_or_default();
    let remote = origin_branches(repo).await.unwrap_or_default();
    let checked_out: HashSet<String> = worktrees(repo)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|checkout| checkout.branch)
        .collect();
    let has_origin = git(repo, &["remote", "get-url", "origin"], &[])
        .await
        .is_ok();
    let default_branch = match origin_default_branch(repo).await {
        Some(branch) => Some(branch),
        None => ["main", "master"]
            .into_iter()
            .find(|name| local.iter().any(|branch| branch == name))
            .map(str::to_string),
    };
    let branches = local
        .into_iter()
        .map(|name| GitBranch {
            is_checked_out: checked_out.contains(&name),
            name,
            is_remote: false,
        })
        .chain(remote.into_iter().map(|name| GitBranch {
            name,
            is_remote: true,
            is_checked_out: false,
        }))
        .collect();
    let pastures = if repo.join(".git").is_dir() {
        pasture_support(repo, data_dir).await
    } else {
        PastureSupport::Unsupported(
            "Pastures are made from a repository's own checkout, not a worktree.".into(),
        )
    };
    ProjectGit {
        is_repository: true,
        branch,
        default_branch,
        has_origin,
        branches,
        pastures,
    }
}
