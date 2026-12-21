//! A free name for the branch an agent asks a new worktree or pasture for (t3code's
//! `freeBranchName`, 166f7d6fc; design round `design/upstream-features/`, topic 11 B): a taken
//! name gets the first free `-2`, `-3`, …. Names the user types are refused instead
//! ([`super::create`]), so they choose.

use std::path::Path;

use anyhow::Result;
use projects::WorkspaceKind;

use super::folder_name;
use crate::git::git;

/// `requested`, or the first of `requested-2`, `requested-3`, … that no local branch of `repo`
/// and no workspace folder of `data_dir` has. A name that isn't a valid branch name is kept for
/// [`super::create`] to refuse.
pub(crate) async fn free_branch(
    repo: &Path,
    data_dir: &Path,
    kind: WorkspaceKind,
    requested: &str,
) -> Result<String> {
    let requested = requested.trim();
    if git(repo, &["check-ref-format", "--branch", requested], &[])
        .await
        .is_err()
    {
        return Ok(requested.to_string());
    }
    let output = git(
        repo,
        &["for-each-ref", "--format=%(refname:strip=2)", "refs/heads/"],
        &[],
    )
    .await?;
    let branches: Vec<String> = output
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect();
    let repo_name = repo
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "project".into());
    let folders = data_dir.join(folder_name(kind)).join(repo_name);
    Ok(free_name(requested, &branches, |name| {
        folders.join(name.replace('/', "-")).exists()
    }))
}

/// The free name among `branches`, whose folder isn't `taken_folder` either. git keeps
/// branches as files, so a name also collides with one it nests under or that nests under it
/// (`fix-login/x` beside `fix-login`), and with one differing only in case on a filesystem
/// that ignores it.
fn free_name(requested: &str, branches: &[String], taken_folder: impl Fn(&str) -> bool) -> String {
    let branches: Vec<String> = branches.iter().map(|name| name.to_lowercase()).collect();
    let nests_under_one = |name: &str| {
        let name = name.to_lowercase();
        branches
            .iter()
            .any(|branch| name.starts_with(&format!("{branch}/")))
    };
    // Under a taken branch every suffix collides too, so it becomes a sibling.
    let desired = if nests_under_one(requested) {
        requested.replace('/', "-")
    } else {
        requested.to_string()
    };
    let collides = |name: &str| {
        let lower = name.to_lowercase();
        taken_folder(name)
            || branches.iter().any(|branch| {
                *branch == lower
                    || branch.starts_with(&format!("{lower}/"))
                    || lower.starts_with(&format!("{branch}/"))
            })
    };
    let mut candidate = desired.clone();
    let mut suffix = 2;
    while collides(&candidate) {
        candidate = format!("{desired}-{suffix}");
        suffix += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn taken_names_get_the_first_free_suffix() {
        let none = |_: &str| false;
        assert_eq!(free_name("fix-login", &names(&["main"]), none), "fix-login");
        assert_eq!(
            free_name("fix-login", &names(&["main", "fix-login"]), none),
            "fix-login-2"
        );
        assert_eq!(
            free_name(
                "fix-login",
                &names(&["fix-login", "fix-login-2", "fix-login-3"]),
                none
            ),
            "fix-login-4"
        );
        // Case alone doesn't tell loose refs apart on macOS.
        assert_eq!(
            free_name("Fix-Login", &names(&["fix-login"]), none),
            "Fix-Login-2"
        );
        // A branch nested under the name blocks it, and one under a branch becomes a sibling.
        assert_eq!(free_name("fix", &names(&["fix/login"]), none), "fix-2");
        assert_eq!(
            free_name("fix-login/tests", &names(&["fix-login"]), none),
            "fix-login-tests"
        );
        // A folder left from another workspace counts as taken.
        assert_eq!(
            free_name("feature/a", &names(&[]), |name| name == "feature/a"),
            "feature/a-2"
        );
    }
}
