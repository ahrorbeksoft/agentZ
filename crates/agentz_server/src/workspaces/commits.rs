//! Which commits a workspace is at, and how many of them aren't pushed. What else removing it
//! would lose is `losses.rs`'s.

use std::path::Path;

use anyhow::Result;

use crate::git::git;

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
