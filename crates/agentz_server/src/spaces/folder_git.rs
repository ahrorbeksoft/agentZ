//! The few git reads a folder shown in the Workspaces view or a terminal thread's header
//! needs, in as few git commands as they take: they're read again every few seconds.

use std::path::{Path, PathBuf};

use agentz_protocol::spaces::SpaceGit;

/// Reads every few seconds mustn't take git's index lock from under the user's own commands
/// (`git status` refreshes the index and writes it back when it can).
pub(crate) const NO_LOCKS: [(&str, &str); 1] = [("GIT_OPTIONAL_LOCKS", "0")];

/// Where a folder's checkout is, and its repository's main checkout.
pub(crate) struct Checkouts {
    /// The top of the checkout the folder is in.
    pub checkout: PathBuf,
    /// Found through the shared `.git`, so a linked worktree is named after the repository
    /// rather than itself, and grouped under it.
    pub main_checkout: PathBuf,
}

impl Checkouts {
    /// The repository's name: its main checkout's folder, also for a worktree of it.
    pub fn repository(&self) -> Option<String> {
        Some(
            self.main_checkout
                .file_name()?
                .to_string_lossy()
                .into_owned(),
        )
    }
}

/// The folder's checkouts in one git command, as [`crate::git::is_repository`],
/// `--show-toplevel` and [`crate::workspaces::main_checkout`] find them; `None` outside a
/// work tree.
pub(crate) async fn checkouts(folder: &Path) -> Option<Checkouts> {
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
    let common_dir = PathBuf::from(lines.next()?);
    let checkout = PathBuf::from(lines.next().filter(|top| !top.is_empty())?);
    let main_checkout = match common_dir.parent() {
        Some(root) if common_dir.file_name().is_some_and(|name| name == ".git") => {
            root.to_path_buf()
        }
        // A bare repository's or a separate git dir's checkout: the folder's own top.
        _ => checkout.clone(),
    };
    Some(Checkouts {
        checkout,
        main_checkout,
    })
}

/// What a terminal thread shows of the folder it's in ([`projects::TerminalFolder`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct FolderGit {
    pub repository: Option<String>,
    /// `None` when detached.
    pub branch: Option<String>,
}

impl From<&SpaceGit> for FolderGit {
    fn from(git: &SpaceGit) -> Self {
        Self {
            repository: git.repository.clone(),
            branch: git.branch.clone(),
        }
    }
}

/// The folder's repository and branch, or `None` outside git: two git commands where
/// [`super::space_git`] takes seven.
pub(crate) async fn folder_git(folder: &Path) -> Option<FolderGit> {
    let checkouts = checkouts(folder).await?;
    Some(FolderGit {
        repository: checkouts.repository(),
        branch: crate::git::checked_out_branch(folder).await,
    })
}
