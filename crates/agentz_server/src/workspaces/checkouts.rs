//! The repository a folder is in and its checkouts, and what a new workspace of it can start
//! from.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use agentz_protocol::workspace::{GitBranch, PastureSupport, ProjectGit};
use anyhow::Result;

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

/// The repository `folder` is in, with what `folder` has checked out.
pub(crate) async fn repository_git(folder: &Path, data_dir: &Path) -> Result<ProjectGit> {
    anyhow::ensure!(
        is_repository(folder).await,
        "{} isn't in a git repository",
        folder.display()
    );
    let root = main_checkout(folder).await?;
    let mut git = project_git(&root, data_dir).await;
    git.branch = current_branch(folder).await.ok().flatten();
    Ok(git)
}

/// The branches the repository's checkouts have, as `git worktree list` says.
pub(super) async fn checked_out_branches(repo: &Path) -> Result<HashSet<String>> {
    let output = git(repo, &["worktree", "list", "--porcelain"], &[]).await?;
    Ok(parse_worktree_branches(&output))
}

/// herdr's `parse_worktree_list_porcelain`, for the branches. A checkout that was deleted
/// (prunable) has none.
pub(super) fn parse_worktree_branches(output: &str) -> HashSet<String> {
    output
        .split("\n\n")
        .filter(|entry| !entry.lines().any(|line| line.starts_with("prunable")))
        .filter_map(|entry| entry.lines().find_map(|line| line.strip_prefix("branch ")))
        .map(|branch| branch.strip_prefix("refs/heads/").unwrap_or(branch))
        .map(str::to_string)
        .collect()
}

/// The project's branches and how a pasture of it would be made.
pub(crate) async fn project_git(repo: &Path, data_dir: &Path) -> ProjectGit {
    if !is_repository(repo).await {
        return ProjectGit::default();
    }
    let branch = current_branch(repo).await.ok().flatten();
    let local = local_branches(repo).await.unwrap_or_default();
    let remote = origin_branches(repo).await.unwrap_or_default();
    let checked_out = checked_out_branches(repo).await.unwrap_or_default();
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
