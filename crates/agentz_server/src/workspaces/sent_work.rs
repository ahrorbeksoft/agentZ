//! A worktree or pasture for work that came from another machine (`moves/work`): at a commit
//! rather than a branch here, on the branch it had there when that can be used.

use std::path::{Path, PathBuf};

use agentz_protocol::thread_move::{BranchTaken, MoveNote};
use agentz_protocol::workspace::PastureSupport;
use anyhow::{Context as _, Result};
use projects::WorkspaceKind;
use serde::{Deserialize, Serialize};

use super::checkout_workers::worktree_add;
use super::losses::forget_paused_operations;
use super::pastures::{Switch, copy_project, pasture_support, switch_copy};
use super::setup_commands::{PostClone, SetupCommands};
use super::{folder_name, free_branch, has_branch, local_branches, origin_default, remove_folder};
use crate::git::{NO_HOOKS, git};

/// The branch the work goes on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct SentBranch {
    pub name: String,
    /// The commit it was at here, which it goes back to if the work can't be made; `None` for a
    /// branch that wasn't here.
    pub was_at: Option<String>,
    /// What the user is told when it isn't the one the work had.
    pub note: Option<MoveNote>,
}

/// A pasture for work from one where this machine makes them of the project without copying
/// all of it, and a worktree otherwise.
pub(crate) async fn workspace_kind_for(
    repo: &Path,
    data_dir: &Path,
    kind: WorkspaceKind,
) -> WorkspaceKind {
    // A linked worktree's `.git` is a file, and a folder in the repository has none.
    let makes_pastures = kind == WorkspaceKind::Pasture
        && repo.join(".git").is_dir()
        && pasture_support(repo, data_dir).await == PastureSupport::CopyOnWrite;
    if makes_pastures {
        WorkspaceKind::Pasture
    } else {
        WorkspaceKind::Worktree
    }
}

/// The branch for work at `head` that was on `had`, in a worktree of `repo`: the same, unless
/// it's checked out, has commits of its own here, or is the repository's default branch, which
/// the project's own folder couldn't check out then. `repo` has the commit already.
async fn branch_in(
    repo: &Path,
    data_dir: &Path,
    kind: WorkspaceKind,
    had: Option<&str>,
    head: &str,
    title_branch: &str,
) -> Result<SentBranch> {
    let taken = match had {
        None => Some(BranchTaken::Detached),
        // A pasture's branches are its own.
        Some(_) if kind == WorkspaceKind::Pasture => None,
        Some(branch) => branch_taken(repo, branch, head).await?,
    };
    if let (Some(branch), None) = (had, &taken) {
        let was_at = if kind == WorkspaceKind::Worktree && has_branch(repo, branch).await {
            let commit = git(repo, &["rev-parse", &format!("refs/heads/{branch}")], &[]).await?;
            Some(commit.trim().to_string())
        } else {
            None
        };
        return Ok(SentBranch {
            name: branch.to_string(),
            was_at,
            note: None,
        });
    }
    let name = free_branch(repo, data_dir, kind, title_branch).await?;
    Ok(SentBranch {
        note: taken.map(|why| MoveNote::OwnBranch {
            branch: name.clone(),
            had: had.map(str::to_string),
            why,
        }),
        name,
        was_at: None,
    })
}

async fn branch_taken(repo: &Path, branch: &str, head: &str) -> Result<Option<BranchTaken>> {
    let reference = format!("refs/heads/{branch}");
    let holder = git(
        repo,
        &["for-each-ref", "--format=%(worktreepath)", &reference],
        &[],
    )
    .await?;
    let holder = holder.trim_end_matches(['\r', '\n']);
    if !holder.is_empty() {
        return Ok(Some(BranchTaken::CheckedOut {
            folder: PathBuf::from(holder),
        }));
    }
    if origin_default(repo).await.as_deref() == Some(branch) {
        return Ok(Some(BranchTaken::DefaultBranch));
    }
    if has_branch(repo, branch).await {
        let only_moves_on = git(
            repo,
            &["merge-base", "--is-ancestor", &reference, head],
            &[],
        )
        .await
        .is_ok();
        return Ok((!only_moves_on).then_some(BranchTaken::HasOtherCommits));
    }
    // git keeps branches as files: `fix` can't be beside `fix/cart`.
    let nests = local_branches(repo).await?.iter().any(|other| {
        other.starts_with(&format!("{branch}/")) || branch.starts_with(&format!("{other}/"))
    });
    Ok(nests.then_some(BranchTaken::HasOtherCommits))
}

/// A folder nothing is at yet for a workspace of `repo` on `branch`, and which isn't among
/// `not_again`.
async fn free_folder(
    repo: &Path,
    data_dir: &Path,
    kind: WorkspaceKind,
    branch: &str,
    not_again: &[PathBuf],
) -> Result<PathBuf> {
    let repo_name = repo
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "project".into());
    let parent = data_dir.join(folder_name(kind)).join(repo_name);
    tokio::fs::create_dir_all(&parent)
        .await
        .with_context(|| format!("creating {}", parent.display()))?;
    // Resolved, as `create` gives workspaces' folders.
    let parent = tokio::fs::canonicalize(&parent)
        .await
        .map(|parent| dunce::simplified(&parent).to_path_buf())?;
    let name = branch.replace('/', "-");
    let mut folder = parent.join(&name);
    let mut suffix = 2;
    while folder.symlink_metadata().is_ok() || not_again.contains(&folder) {
        folder = parent.join(format!("{name}-{suffix}"));
        suffix += 1;
    }
    Ok(folder)
}

/// Where the work will be: nothing is made yet.
pub(crate) async fn place_for_sent(
    repo: &Path,
    data_dir: &Path,
    kind: WorkspaceKind,
    had: Option<&str>,
    head: &str,
    title_branch: &str,
    not_again: &[PathBuf],
) -> Result<(PathBuf, SentBranch)> {
    let branch = branch_in(repo, data_dir, kind, had, head, title_branch).await?;
    let folder = free_folder(repo, data_dir, kind, &branch.name, not_again).await?;
    Ok((folder, branch))
}

/// Makes the worktree, at `head` on `branch`.
pub(crate) async fn make_worktree(
    repo: &Path,
    path: &Path,
    branch: &SentBranch,
    head: &str,
) -> Result<()> {
    let path_arg = path.to_string_lossy();
    match &branch.was_at {
        Some(was_at) => {
            let reference = format!("refs/heads/{}", branch.name);
            let args = [
                NO_HOOKS[0],
                NO_HOOKS[1],
                "update-ref",
                "-m",
                "agentZ: moved here with its thread",
                &reference,
                head,
                was_at,
            ];
            git(repo, &args, &[]).await?;
            worktree_add(repo, &[&path_arg, &branch.name]).await?;
        }
        None => {
            worktree_add(repo, &["--no-track", "-b", &branch.name, &path_arg, head]).await?;
        }
    }
    Ok(())
}

/// Copies the project for a pasture, as it is: [`put_on_branch`] follows once the copy has the
/// commits.
pub(crate) async fn copy_for_pasture(repo: &Path, path: &Path) -> Result<()> {
    copy_project(repo, path).await?;
    // The project's to finish; a merge halfway would keep the copy from its branch.
    forget_paused_operations(path).await
}

/// Puts a pasture's copy on `branch` at `head`.
pub(crate) async fn put_on_branch(path: &Path, branch: &str, head: &str) -> Result<()> {
    switch_copy(path, Switch::Reset(branch), head).await
}

/// The rest of making a pasture, once its files are in place.
pub(crate) async fn finish_sent_pasture(repo: &Path, path: &Path) -> Result<()> {
    let commands = SetupCommands::unwatched();
    let post_clone = PostClone::read(repo, &commands).await?;
    super::finish_pasture(path, post_clone, &commands).await
}

/// Takes a workspace that couldn't be finished away again, with its branch as it was.
pub(crate) async fn unmake(
    repo: &Path,
    path: &Path,
    kind: WorkspaceKind,
    branch: &SentBranch,
) -> Result<()> {
    if path.symlink_metadata().is_ok() {
        remove_folder(path).await?;
    }
    if kind == WorkspaceKind::Pasture {
        return Ok(());
    }
    // git keeps one locked while it makes it, and a git that was killed left it so.
    git(
        repo,
        &["worktree", "unlock", "--", &path.to_string_lossy()],
        &[],
    )
    .await
    .ok();
    super::forget_worktree(repo, path).await;
    if !has_branch(repo, &branch.name).await {
        return Ok(());
    }
    match &branch.was_at {
        Some(was_at) => {
            let reference = format!("refs/heads/{}", branch.name);
            let args = [NO_HOOKS[0], NO_HOOKS[1], "update-ref", &reference, was_at];
            git(repo, &args, &[]).await?;
        }
        None => {
            git(repo, &["branch", "-D", &branch.name], &[]).await?;
        }
    }
    Ok(())
}
