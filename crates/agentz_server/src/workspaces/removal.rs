//! Removing a workspace: asking when it has work that would go with it, then its folder whole or
//! not at all, and git's entry of its worktree alone.
//!
//! - The folder is renamed first, in one step, and deleted under its new name. The server
//!   stopping halfway, or a file that can't be deleted, then never leaves half a checkout where
//!   a thread would go on working, and nothing is ever moved back over what was written there
//!   meanwhile (t3code's `worktreeContentsWorker.ts` moves files one by one for the same). What
//!   is left of one is deleted later ([`delete_leftovers`]).
//! - `git worktree prune` forgets every worktree whose folder is missing, those on a drive that
//!   isn't connected too, which are broken once it's back. So only the one asked about is
//!   forgotten (t3code's `pruneWorktrees`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use agentz_protocol::workspace::WorkspaceRemoval;
use anyhow::{Context as _, Result};
use projects::{Workspace, WorkspaceKind};
use util::ResultExt as _;

use super::losses::{Loss, losses};
use super::{CheckedOut, folder_name, remove_folder, short_id};
use crate::git::git;

/// A workspace's folder while it's deleted.
const LEFTOVER_PREFIX: &str = ".removed-";
/// Windows doesn't rename a folder a process works in, and an agent there takes a moment to end.
const RENAME_TRIES: u32 = 20;
const RENAME_RETRY_DELAY: Duration = Duration::from_millis(250);

/// Deletes the workspace's folder, keeping its branch (herdr). Without `force`, a workspace with
/// work that would be lost is left alone and the reason returned.
pub(crate) async fn remove(
    repo: &Path,
    workspace: &Workspace,
    force: bool,
) -> Result<WorkspaceRemoval> {
    if !force && let Some(reason) = why_ask(repo, workspace).await? {
        return Ok(WorkspaceRemoval::NeedsConfirmation(reason));
    }
    delete(repo, workspace).await?;
    Ok(WorkspaceRemoval::Removed)
}

/// What to tell before removing the workspace anyway: all it would lose, or that git keeps it.
/// `repo` is its project's folder, or its own for a pasture no project keeps.
pub(crate) async fn why_ask(repo: &Path, workspace: &Workspace) -> Result<Option<String>> {
    if !workspace.path.exists() {
        return Ok(None);
    }
    if workspace.kind == WorkspaceKind::Worktree
        && let Some(locked) = worktree_lock(repo, &workspace.path).await?
    {
        return Ok(Some(locked));
    }
    let kind = workspace.kind.label().to_lowercase();
    let losses = match losses(repo, workspace).await {
        Ok(losses) => losses,
        // It may have anything, but it can be removed: a broken repository would stay for good.
        Err(error) => {
            return Ok(Some(format!(
                "Couldn't read what this {kind} has: {error:#}. Removing it loses whatever it has."
            )));
        }
    };
    let nouns: Vec<String> = losses.iter().map(Loss::noun).collect();
    let them = match losses.as_slice() {
        [Loss::Paused { .. } | Loss::Changes(1) | Loss::Stashes(1) | Loss::Worktrees(1)] => "that",
        _ => "them",
    };
    let listed = match nouns.as_slice() {
        [] => return Ok(None),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    let to_keep = if losses.iter().any(|loss| {
        matches!(
            loss,
            Loss::Commits {
                of_project: true,
                ..
            }
        )
    }) {
        "; bring its branch to the project first to keep its commits"
    } else {
        ""
    };
    Ok(Some(format!(
        "This {kind} has {listed}. Removing it loses {them}{to_keep}."
    )))
}

/// Deletes the workspace's folder, whatever it has.
pub(crate) async fn delete(repo: &Path, workspace: &Workspace) -> Result<()> {
    let is_worktree = workspace.kind == WorkspaceKind::Worktree;
    if !workspace.path.exists() {
        if is_worktree {
            forget_worktree(repo, &workspace.path).await;
        }
        return Ok(());
    }
    let path = &resolved(&workspace.path)?;
    if is_worktree && let Some(locked) = worktree_lock(repo, path).await? {
        anyhow::bail!(locked);
    }
    let aside = set_aside(path).await?;
    if is_worktree {
        forget_worktree(repo, path).await;
    }
    match remove_folder(&aside).await {
        // Not there at all: the hourly look for leftovers was as quick.
        Err(error) if aside.exists() => {
            Err(error.context("it's removed, but some of its files couldn't be deleted"))
        }
        _ => Ok(()),
    }
}

/// Whether a workspace a server stopped in the middle of making again ([`super::recreate`]) is
/// whole after all: another thread may work there by now. What's only part of one is cleared,
/// to be made anew.
pub(crate) async fn is_whole_or_cleared(
    repo: &Path,
    workspace: &Workspace,
    was: &CheckedOut,
    has_commands: bool,
) -> Result<bool> {
    let path = &workspace.path;
    if path.exists() {
        let is_whole = match workspace.kind {
            WorkspaceKind::Worktree => {
                // An error when the folder isn't the repository's to clear.
                worktree_lock(repo, path).await?;
                // git writes the index once every file is there. Its lock says less: the user
                // may have locked a whole one.
                let index = git(path, &["rev-parse", "--git-path", "index"], &[]).await?;
                path.join(index.trim()).exists()
            }
            // The copy goes to what was checked out once it's whole.
            // Not when setup commands were to run in it: whether they did isn't known.
            WorkspaceKind::Pasture if has_commands => false,
            WorkspaceKind::Pasture => {
                let now = CheckedOut::of(path).await;
                if was.is_detached {
                    now.is_detached && now.head == was.head
                } else {
                    now.branch.as_ref() == was.branch.as_ref().or(workspace.branch.as_ref())
                }
            }
        };
        if is_whole {
            return Ok(true);
        }
        let aside = set_aside(path).await?;
        // What can't be deleted now is with the hourly leftovers.
        remove_folder(&aside).await.log_err();
    }
    if workspace.kind == WorkspaceKind::Worktree {
        let path = path.to_string_lossy();
        // The lock of the checkout that was cut short, or none if it hadn't come that far.
        if let Err(error) = git(repo, &["worktree", "unlock", &path], &[]).await {
            log::info!("{path} had no lock to take off: {error:#}");
        }
    }
    Ok(false)
}

/// Renames the folder to one beside it that's only to be deleted.
pub(super) async fn set_aside(path: &Path) -> Result<PathBuf> {
    let aside = path.with_file_name(format!("{LEFTOVER_PREFIX}{}", short_id()));
    let mut tries = 1;
    loop {
        match tokio::fs::rename(path, &aside).await {
            Ok(()) => return Ok(aside),
            Err(_) if cfg!(windows) && tries < RENAME_TRIES => {
                tries += 1;
                tokio::time::sleep(RENAME_RETRY_DELAY).await;
            }
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("moving {} aside to delete it", path.display()));
            }
        }
    }
}

/// Deletes what removals that stopped halfway left of workspaces in the data folder. A worktree
/// made elsewhere leaves its rest beside it, where nothing looks for it.
pub(crate) async fn delete_leftovers(data_dir: &Path) {
    let folders = [WorkspaceKind::Worktree, WorkspaceKind::Pasture]
        .map(|kind| data_dir.join(folder_name(kind)));
    let found = tokio::task::spawn_blocking(move || {
        let inside = |folder: PathBuf| {
            std::fs::read_dir(folder)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path())
        };
        folders
            .into_iter()
            .flat_map(inside)
            .flat_map(inside)
            .filter(|path| path.file_name().is_some_and(is_leftover))
            .collect::<Vec<_>>()
    })
    .await
    .log_err()
    .unwrap_or_default();
    for leftover in found {
        match remove_folder(&leftover).await {
            Ok(()) => log::info!("deleted the rest of a workspace, {}", leftover.display()),
            Err(error) => log::warn!("couldn't delete the rest of a workspace: {error:#}"),
        }
    }
}

/// Whether a folder beside the workspaces is one being deleted.
pub(crate) fn is_leftover(name: &std::ffi::OsStr) -> bool {
    name.to_string_lossy().starts_with(LEFTOVER_PREFIX)
}

/// Why git keeps the worktree, if it's locked. An error when it isn't one of the repository's
/// worktrees, whose folder isn't ours to delete.
async fn worktree_lock(repo: &Path, path: &Path) -> Result<Option<String>> {
    anyhow::ensure!(
        repo.exists(),
        "the worktree's repository isn't there: {}",
        repo.display()
    );
    let path = resolved(path)?;
    let worktrees = git(repo, &["worktree", "list", "--porcelain"], &[]).await?;
    // The first is the main checkout.
    let worktree = worktrees
        .split("\n\n")
        .skip(1)
        .find(|entry| {
            entry
                .lines()
                .find_map(|line| line.strip_prefix("worktree "))
                .is_some_and(|listed| resolved(Path::new(listed)).is_ok_and(|it| it == path))
        })
        .with_context(|| format!("{} isn't a worktree of {}", path.display(), repo.display()))?;
    let lock = worktree
        .lines()
        .find_map(|line| line.strip_prefix("locked"))
        .map(str::trim);
    Ok(lock.map(|reason| {
        let reason = if reason.is_empty() {
            String::new()
        } else {
            format!(" ({reason})")
        };
        format!("This worktree is locked{reason}. Unlock it with `git worktree unlock` first.")
    }))
}

/// Drops git's entry of a worktree whose folder is gone, and no other's. One git doesn't have, or
/// keeps locked, stays as it is.
pub(super) async fn forget_worktree(repo: &Path, path: &Path) {
    let path_arg = path.to_string_lossy();
    // The setting has no such value, which fails the status git reads only of a folder that's
    // there: so git never deletes one here (t3code).
    let forgotten = git(
        repo,
        &[
            "-c",
            "status.showUntrackedFiles=refuse",
            "worktree",
            "remove",
            "--",
            &path_arg,
        ],
        &[],
    )
    .await;
    if let Err(error) = forgotten {
        log::info!("git kept its entry of {}: {error:#}", path.display());
    }
}

/// Drops git's entry of a worktree that has the branch, if its folder was deleted: git makes no
/// other on it. One whose drive may only be away stays, and git says where it is.
pub(super) async fn forget_deleted_worktree_of(repo: &Path, branch: &str) -> Result<()> {
    let reference = format!("refs/heads/{branch}");
    // Unlike `worktree list`, this reads no worktree's drive (t3code).
    let holder = git(
        repo,
        &["for-each-ref", "--format=%(worktreepath)", &reference],
        &[],
    )
    .await?;
    let holder = Path::new(holder.trim_end_matches(['\r', '\n']));
    if holder.is_absolute() && !holder.exists() && holder.parent().is_some_and(Path::exists) {
        forget_worktree(repo, holder).await;
    }
    Ok(())
}

/// Whether a workspace's missing folder may be on a drive that isn't connected, rather than
/// deleted. It's `<data folder>/<worktrees or pastures>/<repository>/<name>`, where `worktrees`
/// may be a drive's own folder or a link to one: without the drive, the folders it was in are
/// missing too, or a mount point is left with nothing in it.
pub(crate) fn may_be_away(path: &Path, data_dir: &Path) -> bool {
    match path.try_exists() {
        Ok(true) => return false,
        Ok(false) => {}
        // A drive that doesn't answer isn't an empty one.
        Err(_) => return true,
    }
    let Some(repository) = path.parent().filter(|repository| !repository.exists()) else {
        return false;
    };
    let Some(workspaces) = repository.parent() else {
        return false;
    };
    match std::fs::read_dir(workspaces) {
        Ok(mut entries) => entries.next().is_none(),
        // The data folder's own, deleted by hand.
        Err(_) => !resolved(data_dir)
            .is_ok_and(|data_dir| workspaces.parent() == Some(data_dir.as_path())),
    }
}

fn resolved(path: &Path) -> Result<PathBuf> {
    dunce::canonicalize(path).with_context(|| format!("resolving {}", path.display()))
}
