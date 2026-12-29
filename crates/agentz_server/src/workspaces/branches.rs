//! Branches: fetching origin's, naming a workspace's after its thread, and reading which
//! the project has and which it's on.

use std::path::Path;
use std::time::Duration;

use agentz_protocol::workspace::remote_branch;
use anyhow::{Result, anyhow};

use super::short_id;
use crate::git::{NO_HOOKS, git};

const BRANCH_PREFIX: &str = "agentz/";
/// A fetch that hangs (a remote that's down, a login it waits for) gives up after this.
const FETCH_TIMEOUT: Duration = Duration::from_secs(120);
/// t3code's limit for a branch name made from a title.
const MAX_TITLE_BRANCH_CHARS: usize = 64;

/// `git fetch origin`, for the branch list's Fetch. The branches origin deleted go too.
pub(crate) async fn fetch_origin(folder: &Path) -> Result<()> {
    fetch(folder, &["fetch", "--prune", "--no-tags", "origin"]).await
}

/// Brings `origin/<branch>` up to date before a workspace starts from it or a cleanup looks at
/// it.
pub(crate) async fn fetch_base(folder: &Path, branch: &str) -> Result<()> {
    let refspec = format!("+refs/heads/{branch}:refs/remotes/origin/{branch}");
    fetch_for_itself(folder, &["origin", &refspec]).await
}

/// Fetches a remote's branches without the user having asked.
pub(super) async fn fetch_quietly(folder: &Path, remote: &str) -> Result<()> {
    fetch_for_itself(folder, &[remote]).await
}

/// A fetch of agentZ's own, which runs none of the user's hooks. Without them it leaves git's
/// housekeeping to the user's commands, since `pre-auto-gc` may be there to hold that off.
async fn fetch_for_itself(folder: &Path, what: &[&str]) -> Result<()> {
    let mut args = Vec::from(NO_HOOKS);
    args.extend(["fetch", "--no-auto-gc", "--no-tags"]);
    args.extend(what);
    fetch(folder, &args).await
}

async fn fetch(folder: &Path, args: &[&str]) -> Result<()> {
    // Nobody can answer a login prompt for the server.
    let fetching = git(folder, args, &[("GIT_TERMINAL_PROMPT", "0")]);
    tokio::time::timeout(FETCH_TIMEOUT, fetching)
        .await
        .map_err(|_| anyhow!("the fetch took too long"))??;
    Ok(())
}

/// Renames a workspace's branch `from` to `to`, unless `to` is taken in it or (for a pasture's
/// own repository) in the project: then it keeps `from`. Returns whether it was renamed.
pub(crate) async fn rename_branch(
    repo: &Path,
    workspace: &Path,
    from: &str,
    to: &str,
) -> Result<bool> {
    if from == to
        || git(workspace, &["check-ref-format", "--branch", to], &[])
            .await
            .is_err()
    {
        return Ok(false);
    }
    let reference = format!("refs/heads/{to}");
    for folder in [workspace, repo] {
        let taken = git(
            folder,
            &["rev-parse", "--verify", "--quiet", &reference],
            &[],
        )
        .await
        .is_ok();
        if taken {
            return Ok(false);
        }
    }
    git(workspace, &["branch", "-m", from, to], &[]).await?;
    Ok(true)
}

/// A branch named after a thread's title (t3code's `sanitizeBranchFragment`), under the
/// server's prefix: `agentz/fix-checkout-rounding`.
pub(crate) fn branch_for_title(title: &str) -> String {
    let is_edge = |character: char| "./_-".contains(character);
    let unquoted: String = title
        .trim()
        .to_lowercase()
        .chars()
        .filter(|character| !"'\"`‘’“”".contains(*character))
        .collect();
    let unquoted =
        unquoted.trim_matches(|character: char| is_edge(character) || character.is_whitespace());
    let mut fragment = String::new();
    for character in unquoted.chars() {
        let character = if character.is_ascii_lowercase()
            || character.is_ascii_digit()
            || "/_-".contains(character)
        {
            character
        } else {
            '-'
        };
        // Runs of dashes or slashes become one.
        if "-/".contains(character) && fragment.ends_with(character) {
            continue;
        }
        fragment.push(character);
    }
    let fragment: String = fragment
        .trim_matches(is_edge)
        .chars()
        .take(MAX_TITLE_BRANCH_CHARS)
        .collect();
    let fragment = fragment.trim_end_matches(is_edge);
    let fragment = if fragment.is_empty() {
        "update"
    } else {
        fragment
    };
    format!("{BRANCH_PREFIX}{fragment}")
}

/// The name the server gives a new workspace's branch until it can name it after its thread.
pub(crate) fn temporary_branch() -> String {
    format!("{BRANCH_PREFIX}{}", short_id())
}

pub(crate) async fn local_branches(repo: &Path) -> Result<Vec<String>> {
    branches_under(repo, "refs/heads").await
}

/// origin's branches (`origin/main`), most recently committed first, without `origin/HEAD`.
pub(super) async fn origin_branches(repo: &Path) -> Result<Vec<String>> {
    Ok(branches_under(repo, "refs/remotes/origin")
        .await?
        .into_iter()
        .filter(|name| name != "origin/HEAD" && name != "origin")
        .collect())
}

async fn branches_under(repo: &Path, prefix: &str) -> Result<Vec<String>> {
    let output = git(
        repo,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:short)",
            prefix,
        ],
        &[],
    )
    .await?;
    Ok(output.lines().map(str::to_string).collect())
}

pub(super) async fn has_branch(repo: &Path, branch: &str) -> bool {
    git(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
        &[],
    )
    .await
    .is_ok()
}

/// origin's default branch, for cleanup's merged and unchanged rules (t3code's): the one
/// `origin/HEAD` names, or else origin's `main` or `master`. `None` without origin.
pub(crate) async fn origin_default(repo: &Path) -> Option<String> {
    if let Some(branch) = origin_default_branch(repo).await {
        return Some(branch);
    }
    for name in ["main", "master"] {
        let reference = format!("refs/remotes/origin/{name}");
        if git(repo, &["rev-parse", "--verify", "--quiet", &reference], &[])
            .await
            .is_ok()
        {
            return Some(name.to_string());
        }
    }
    None
}

/// Whether origin's `branch`, as last fetched, has `commit`.
pub(crate) async fn origin_branch_has(repo: &Path, branch: &str, commit: &str) -> bool {
    let reference = format!("refs/remotes/origin/{branch}");
    git(
        repo,
        &["merge-base", "--is-ancestor", commit, &reference],
        &[],
    )
    .await
    .is_ok()
}

/// The branch `origin/HEAD` points at, as a clone sets it: `main`.
pub(super) async fn origin_default_branch(repo: &Path) -> Option<String> {
    let output = git(
        repo,
        &[
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ],
        &[],
    )
    .await
    .ok()?;
    remote_branch(output.trim()).map(str::to_string)
}

pub(crate) async fn current_branch(folder: &Path) -> Result<Option<String>> {
    let output = git(folder, &["branch", "--show-current"], &[]).await?;
    let branch = output.trim();
    Ok((!branch.is_empty()).then(|| branch.to_string()))
}
