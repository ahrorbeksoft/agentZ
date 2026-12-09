//! What a workspace has that removing it would lose: uncommitted changes, and commits no
//! remote or project has.

use std::path::Path;

use anyhow::Result;

use crate::git::git;

/// Files with uncommitted changes, new ones included.
pub(crate) async fn changed_files(folder: &Path) -> Result<usize> {
    let status = git(
        folder,
        &["status", "--porcelain"],
        &[("GIT_OPTIONAL_LOCKS", "0")],
    )
    .await?;
    Ok(status.lines().count())
}

/// The commits at the folder's `HEAD` that no remote has, or `None` when the repository has no
/// remote to push to.
pub(crate) async fn unpushed_commits(folder: &Path) -> Result<Option<usize>> {
    unpushed_commits_at(folder, "HEAD").await
}

/// [`unpushed_commits`] for a pasture, as its project's remotes have them, fetched there: a
/// pasture's own remote branches are as they were when it was copied, so its branch brought
/// back to the project and pushed from there would still look unpushed (cow's `gc` asks the
/// project too). A commit the project lacks is counted as the pasture's own remotes have it.
pub(crate) async fn pasture_unpushed_commits(repo: &Path, pasture: &Path) -> Result<Option<usize>> {
    let Some(head) = head_commit(pasture).await else {
        return unpushed_commits(pasture).await;
    };
    if !has_commit(repo, &head).await {
        return unpushed_commits(pasture).await;
    }
    unpushed_commits_at(repo, &head).await
}

async fn unpushed_commits_at(folder: &Path, commit: &str) -> Result<Option<usize>> {
    let remotes = git(folder, &["remote"], &[]).await?;
    if remotes.trim().is_empty() {
        return Ok(None);
    }
    let count = git(
        folder,
        &["rev-list", "--count", commit, "--not", "--remotes"],
        &[],
    )
    .await?;
    Ok(Some(count.trim().parse()?))
}

pub(crate) async fn head_commit(folder: &Path) -> Option<String> {
    let output = git(folder, &["rev-parse", "--verify", "--quiet", "HEAD"], &[])
        .await
        .ok()?;
    Some(output.trim().to_string())
}

pub(crate) async fn has_commit(repo: &Path, commit: &str) -> bool {
    git(
        repo,
        &["cat-file", "-e", &format!("{commit}^{{commit}}")],
        &[],
    )
    .await
    .is_ok()
}

/// Whether the pasture has commits the project doesn't: at its `HEAD`, on any of its branches
/// or in a stash. A pasture is a repository of its own, so removing it loses them all, not
/// only those of the branch it's on.
pub(crate) async fn has_own_commits(repo: &Path, pasture: &Path) -> bool {
    let mut tips = std::collections::BTreeSet::new();
    tips.extend(head_commit(pasture).await);
    for args in [
        &["for-each-ref", "--format=%(objectname)", "refs/heads"][..],
        &["stash", "list", "--format=%H"][..],
    ] {
        match git(pasture, args, &[]).await {
            Ok(output) => tips.extend(output.split_whitespace().map(str::to_string)),
            // Commits it can't list may be lost.
            Err(_) => return true,
        }
    }
    if tips.is_empty() {
        return false;
    }
    // A commit the project has comes with all before it, and rev-list fails on one it lacks.
    let mut args = vec!["rev-list", "--no-walk", "--quiet"];
    args.extend(tips.iter().map(String::as_str));
    git(repo, &args, &[]).await.is_err()
}

/// For a pasture no project keeps, whose project can't say which commits are its own: those no
/// remote has, on any of its branches or in a stash.
pub(crate) async fn has_unpushed_commits(folder: &Path) -> bool {
    git(
        folder,
        &[
            "rev-list",
            "--count",
            "HEAD",
            "--branches",
            "--glob=refs/stash",
            "--not",
            "--remotes",
        ],
        &[],
    )
    .await
    .ok()
    .and_then(|count| count.trim().parse::<u32>().ok())
    .is_some_and(|count| count > 0)
}
