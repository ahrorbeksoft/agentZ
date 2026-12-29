//! cow's `sync` and `extract --branch`: moving work between a pasture and its project.

use std::path::Path;

use anyhow::{Context as _, Result, anyhow};

use super::losses::paused_operation_in;
use super::qualify_branch;
use crate::git::git;

/// cow's `sync`: rebases (or merges) the pasture onto a branch fetched from the project. A
/// failed rebase is undone, and the conflicting files named.
pub(crate) async fn sync(repo: &Path, pasture: &Path, branch: &str, merge: bool) -> Result<String> {
    // Its status can be clean, and aborting the sync's own rebase would end this one too.
    if let Some(operation) = paused_operation_in(pasture).await? {
        anyhow::bail!("the pasture has a {operation} paused; finish or abort it before syncing");
    }
    // Untracked files, like the `.env` every pasture has, don't get in a rebase's way.
    let status = git(
        pasture,
        &["status", "--porcelain", "--untracked-files=no"],
        &[],
    )
    .await?;
    anyhow::ensure!(
        status.trim().is_empty(),
        "the pasture has uncommitted changes; commit or stash them before syncing"
    );
    let repo_arg = repo.to_string_lossy();
    // `--`, as the name can be an agent's and git reads options anywhere.
    let reference = qualify_branch(repo, branch).await;
    let fetch = ["fetch", "--no-tags", "--", &repo_arg, &reference];
    git(pasture, &fetch, &[])
        .await
        .with_context(|| format!("fetching `{branch}` from the project"))?;
    if merge {
        if let Err(error) = git(pasture, &["merge", "--no-edit", "FETCH_HEAD"], &[]).await {
            let conflicts = conflicted_files(pasture).await;
            git(pasture, &["merge", "--abort"], &[]).await.ok();
            return Err(conflict_error(error, "merge", &conflicts));
        }
        return Ok(format!("Merged the project's `{branch}` into the pasture."));
    }
    if let Err(error) = git(pasture, &["rebase", "FETCH_HEAD"], &[]).await {
        let conflicts = conflicted_files(pasture).await;
        git(pasture, &["rebase", "--abort"], &[]).await.ok();
        return Err(conflict_error(error, "rebase", &conflicts));
    }
    Ok(format!(
        "Rebased the pasture onto the project's `{branch}`."
    ))
}

/// cow's `extract --branch`: creates (or fast-forwards) a branch in the project at the
/// pasture's `HEAD`, ready to review and push from there.
pub(crate) async fn bring_back(repo: &Path, pasture: &Path, branch: &str) -> Result<String> {
    git(repo, &["check-ref-format", "--branch", branch], &[])
        .await
        .with_context(|| format!("`{branch}` isn't a valid branch name"))?;
    let pasture_arg = pasture.to_string_lossy();
    git(
        repo,
        &[
            "fetch",
            "--no-tags",
            &pasture_arg,
            &format!("HEAD:refs/heads/{branch}"),
        ],
        &[],
    )
    .await
    .with_context(|| format!("bringing the pasture's work to the project's `{branch}`"))?;
    Ok(format!(
        "The project's branch `{branch}` now has the pasture's commits."
    ))
}

async fn conflicted_files(folder: &Path) -> Vec<String> {
    git(folder, &["diff", "--name-only", "--diff-filter=U"], &[])
        .await
        .map(|output| output.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

fn conflict_error(error: anyhow::Error, action: &str, conflicts: &[String]) -> anyhow::Error {
    if conflicts.is_empty() {
        return error.context(format!("the {action} failed and was undone"));
    }
    anyhow!(
        "the {action} had conflicts in {} and was undone",
        conflicts.join(", ")
    )
}
