//! A thread that comes back goes on in the worktree or pasture it left, when that is exactly
//! as it left it: with the `.env` and the installed dependencies it has there.
//!
//! What the folder was is kept under the move's refs until the thread is on disk, so an import
//! that fails, a crash included, puts it back ([`put_back`]).

use std::path::{Path, PathBuf};

use agentz_protocol::thread_move::{LeftFolder, MoveNote, MovedFrom};
use anyhow::{Context as _, Result};
use projects::Workspace;
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use super::apply::take_in;
use super::check::overlooked_edits;
use super::{
    AUTHOR, Applied, ApplyWork, NO_HOOKS, SentWork, WorkUndo, checkout_of, delete_refs, git,
    git_with_input, move_ref, names, snapshot, with_private,
};

/// The folder a thread may go back into.
#[derive(Clone, Debug)]
pub(crate) struct Back {
    pub left: LeftFolder,
    /// What the branch it left on is called on the machine it comes from.
    pub branch_there: String,
    pub workspace: Workspace,
}

/// A folder a thread went back into, to have it as it was again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct WentBack {
    top: PathBuf,
    left: LeftFolder,
    sent_tree: String,
}

/// What the branch a thread left on is called now, by the names the moves since gave it:
/// `moves` starts with the one that took it away.
pub(crate) fn branch_since(left: Option<&str>, moves: &[MovedFrom]) -> Option<String> {
    let mut branch = left?.to_string();
    for note in moves.iter().flat_map(|moved| &moved.notes) {
        if let MoveNote::OwnBranch {
            branch: own, had, ..
        } = note
        {
            if had.as_deref() != Some(&branch) {
                return None;
            }
            branch = own.clone();
        }
    }
    Some(branch)
}

/// Puts the thread's work in the folder it left, or says `None` and changes nothing: when the
/// folder isn't as it was, or an ignored file there is in the way of one that comes.
pub(super) async fn go_back(work: &ApplyWork<'_>, undo: &mut WorkUndo) -> Result<Option<Applied>> {
    let Some(back) = work.back else {
        return Ok(None);
    };
    let Some(top) = is_as_left(back, work.sent).await.log_err().flatten() else {
        return Ok(None);
    };
    let left = &back.left;
    let branch = left.branch.clone().context("it left on no branch")?;
    work.step("back: fetch")?;
    undo.repo = top.clone();
    (work.note_undo)(undo)?;
    if !fits(&top, work, left).await {
        delete_refs(&top, &move_ref(work.id, "")).await?;
        undo.repo = work.repo.to_path_buf();
        return Ok(None);
    }
    // Named, so git keeps what isn't in any commit of the user's.
    for (name, tree) in [("before", &left.tree), ("before-index", &left.index_tree)] {
        let commit = git(
            &top,
            &["commit-tree", tree, "-p", &left.head, "-m", "Before a move"],
            &AUTHOR,
        )
        .await?;
        git(
            &top,
            &["update-ref", &move_ref(work.id, name), commit.trim()],
            &[],
        )
        .await?;
    }
    let checkpoints = (work.checkpoints)(top.clone());
    undo.keep_refs(&top, &checkpoints.ref_prefixes()).await?;
    undo.went_back = Some(WentBack {
        top: top.clone(),
        left: left.clone(),
        sent_tree: work.sent.tree.clone(),
    });
    (work.note_undo)(undo)?;
    work.step("back: folder")?;
    // git takes away the files that went only if its index has them.
    git(
        &top,
        &with_private(&["read-tree", "--reset", &left.tree]),
        &[],
    )
    .await?;
    let reference = format!("refs/heads/{branch}");
    git(
        &top,
        &[
            NO_HOOKS[0],
            NO_HOOKS[1],
            "update-ref",
            "-m",
            "moved back",
            &reference,
            &work.sent.head,
        ],
        &[],
    )
    .await?;
    work.fill(&top, false).await?;
    undo.forget_kept_refs(&top).await?;
    work.name_refs(&top, &branch).await?;
    work.step("back: done")?;
    Ok(Some(Applied {
        workspace: Workspace {
            branch: Some(branch),
            removed: false,
            ..back.workspace.clone()
        },
        note: None,
        went_back: true,
    }))
}

/// Whether the folder can take what was sent. A pasture is a repository of its own, which may
/// lack commits the project got since.
async fn fits(top: &Path, work: &ApplyWork<'_>, left: &LeftFolder) -> bool {
    let added = async {
        take_in(top, work).await?;
        let added = added(top, &left.tree, &work.sent.tree).await?;
        is_free(top, left, &added).await
    };
    match added.await {
        Ok(is_free) => is_free,
        Err(error) => {
            log::info!("a thread doesn't go back to {}: {error:#}", top.display());
            false
        }
    }
}

/// Whether nothing git doesn't know of stands where the files go, nor where a folder of theirs
/// does: git would take it away.
async fn is_free(top: &Path, left: &LeftFolder, added: &[PathBuf]) -> Result<bool> {
    let mut looked_at = std::collections::HashSet::new();
    for name in added {
        if top.join(name).symlink_metadata().is_ok() {
            return Ok(false);
        }
        for folder in name.ancestors().skip(1) {
            if folder.as_os_str().is_empty() || !looked_at.insert(folder) {
                break;
            }
            let is_file = top
                .join(folder)
                .symlink_metadata()
                .is_ok_and(|metadata| !metadata.is_dir());
            if !is_file {
                continue;
            }
            // One of the thread's own that became a folder goes with it.
            let folder = folder.to_string_lossy().replace('\\', "/");
            let entry = format!("{}:{folder}", left.tree);
            if git(top, &["cat-file", "-e", &entry], &[]).await.is_err() {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// The folder's top, when it's exactly as it was left and the thread is on the same branch.
async fn is_as_left(back: &Back, sent: &SentWork) -> Result<Option<PathBuf>> {
    let left = &back.left;
    if left.branch.is_none()
        || sent.branch.as_ref() != Some(&back.branch_there)
        || !left.path.is_dir()
    {
        return Ok(None);
    }
    let (top, _) = checkout_of(&left.path).await?;
    let workspace = dunce::canonicalize(&back.workspace.path)?;
    if top != workspace {
        return Ok(None);
    }
    let now = snapshot(&top).await?;
    let is_same = now.branch == left.branch
        && now.head == left.head
        && now.index_tree == left.index_tree
        && now.tree == left.tree
        // The snapshot doesn't see these, and git would write over them.
        && overlooked_edits(&top).await?.is_empty();
    Ok(is_same.then_some(top))
}

/// The files `to` has and `from` doesn't.
async fn added(top: &Path, from: &str, to: &str) -> Result<Vec<PathBuf>> {
    let listed = git_with_input(
        top,
        &[
            "diff-tree",
            "-r",
            "--name-only",
            "--no-renames",
            "--diff-filter=A",
            "-z",
            from,
            to,
        ],
        &[],
        &[],
    )
    .await?;
    Ok(names(&listed).map(path_of).collect())
}

fn path_of(name: &[u8]) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;

        PathBuf::from(std::ffi::OsStr::from_bytes(name))
    }
    #[cfg(not(unix))]
    PathBuf::from(String::from_utf8_lossy(name).into_owned())
}

/// The folder as the thread left it, wherever going back into it stopped.
pub(super) async fn put_back(back: &WentBack) -> Result<()> {
    let WentBack {
        top,
        left,
        sent_tree,
    } = back;
    // A git that was killed left its lock, and only one of ours can have been at work here.
    let lock = git(
        top,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "index.lock",
        ],
        &[],
    )
    .await?;
    std::fs::remove_file(lock.trim_end_matches(['\r', '\n'])).ok();
    if let Some(branch) = &left.branch {
        let reference = format!("refs/heads/{branch}");
        let args = [
            NO_HOOKS[0],
            NO_HOOKS[1],
            "update-ref",
            &reference,
            &left.head,
        ];
        git(top, &args, &[]).await?;
    }
    // None of these was there, or the thread wouldn't have gone back.
    for name in added(top, &left.tree, sent_tree).await? {
        let path = top.join(&name);
        if std::fs::remove_file(&path).is_ok() {
            let mut folder = name.parent();
            while let Some(inside) = folder.filter(|inside| !inside.as_os_str().is_empty()) {
                if std::fs::remove_dir(top.join(inside)).is_err() {
                    break;
                }
                folder = inside.parent();
            }
        }
    }
    git(
        top,
        &with_private(&["read-tree", "--reset", &left.tree]),
        &[],
    )
    .await?;
    git(
        top,
        &with_private(&["read-tree", "--reset", "-u", &left.tree]),
        &[],
    )
    .await?;
    git(
        top,
        &with_private(&["read-tree", "--reset", &left.index_tree]),
        &[],
    )
    .await?;
    git(
        top,
        &with_private(&["update-index", "-q", "--refresh"]),
        &[],
    )
    .await
    .ok();
    Ok(())
}

/// The thread is here for good: what the folder was needn't be kept.
pub(crate) async fn settle(undo: &WorkUndo) -> Result<()> {
    match &undo.went_back {
        Some(back) => delete_refs(&back.top, &move_ref(&undo.id, "")).await,
        None => Ok(()),
    }
}
