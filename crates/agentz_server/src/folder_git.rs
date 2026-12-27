//! The few git reads a folder shown in a terminal thread's header needs, in as few git
//! commands as they take: they're read again every few seconds.

use std::path::Path;

/// Reads every few seconds mustn't take git's index lock from under the user's own commands
/// (`git status` refreshes the index and writes it back when it can).
pub(crate) const NO_LOCKS: [(&str, &str); 1] = [("GIT_OPTIONAL_LOCKS", "0")];

/// What a terminal thread shows of the folder it's in ([`projects::TerminalFolder`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct FolderGit {
    pub repository: Option<String>,
    /// `None` when detached.
    pub branch: Option<String>,
}

/// The folder's repository and branch, or `None` outside git, in two git commands: as
/// [`crate::git::is_repository`], `--show-toplevel` and [`crate::workspaces::main_checkout`]
/// find them, and [`crate::git::checked_out_branch`].
pub(crate) async fn folder_git(folder: &Path) -> Option<FolderGit> {
    let output = crate::git::git(
        folder,
        &[
            "rev-parse",
            "--is-inside-work-tree",
            "--path-format=absolute",
            "--git-common-dir",
            "--show-toplevel",
        ],
        &[],
    )
    .await
    .ok()?;
    let mut lines = output.lines().map(str::trim);
    if lines.next()? != "true" {
        return None;
    }
    let common_dir = Path::new(lines.next()?);
    let checkout = Path::new(lines.next().filter(|top| !top.is_empty())?);
    // Found through the shared `.git`, so a linked worktree is named after the repository
    // rather than itself.
    let main_checkout = match common_dir.parent() {
        Some(root) if common_dir.file_name().is_some_and(|name| name == ".git") => root,
        // A bare repository's or a separate git dir's checkout: the folder's own top.
        _ => checkout,
    };
    let repository = main_checkout
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    Some(FolderGit {
        repository,
        branch: crate::git::checked_out_branch(folder).await,
    })
}

/// Lines added and removed in `git diff --numstat`; binary files count none.
pub(crate) fn sum_numstat(numstat: &str) -> (u32, u32) {
    numstat.lines().fold((0, 0), |(added, removed), line| {
        let mut columns = line.split('\t');
        let count = |column: Option<&str>| column.and_then(|count| count.parse::<u32>().ok());
        (
            added + count(columns.next()).unwrap_or_default(),
            removed + count(columns.next()).unwrap_or_default(),
        )
    })
}

/// `git rev-list --left-right --count`'s two counts.
pub(crate) fn parse_ahead_behind(output: &str) -> Option<(u32, u32)> {
    let mut counts = output.split_whitespace();
    let ahead = counts.next()?.parse().ok()?;
    let behind = counts.next()?.parse().ok()?;
    Some((ahead, behind))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numstat_sums_lines_and_skips_binary_files() {
        assert_eq!(
            sum_numstat("3\t1\ta.rs\n-\t-\tlogo.png\n10\t0\tb.rs\n"),
            (13, 1)
        );
    }

    /// Inside a repository, and in a worktree of it, the repository keeps its name.
    #[tokio::test]
    async fn a_worktrees_folder_names_its_repository() {
        let directory = tempfile::tempdir().expect("tempdir");
        assert_eq!(folder_git(directory.path()).await, None);
        let git = async |arguments: &[&str]| {
            crate::git::git(directory.path(), arguments, &[])
                .await
                .expect("git")
        };
        git(&["init", "-q", "-b", "trunk"]).await;
        let name = dunce::canonicalize(directory.path())
            .expect("canonical path")
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        let inner = directory.path().join("inner");
        std::fs::create_dir(&inner).expect("inner folder");
        assert_eq!(
            folder_git(&inner).await,
            Some(FolderGit {
                repository: name.clone(),
                branch: Some("trunk".into()),
            })
        );
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "first",
        ])
        .await;
        let worktrees = tempfile::tempdir().expect("tempdir");
        let worktree = worktrees.path().join("feature");
        let path = worktree.to_string_lossy();
        git(&["worktree", "add", "-q", "-b", "feature", &path]).await;
        assert_eq!(
            folder_git(&worktree).await,
            Some(FolderGit {
                repository: name,
                branch: Some("feature".into()),
            })
        );
    }
}
