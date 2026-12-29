//! Whether a folder can go to another machine, and what of it stays.

use std::path::Path;

use anyhow::Result;

use super::{
    MAX_MOVE_BYTES, checkout_of, git_answering, git_with_input, joined, names, new_files, shown,
    with_private,
};
use crate::git::{git, is_repository};
use crate::workspaces;

/// The newest commits offered one by one; older ones ever further apart.
const NEWEST_OFFERED: usize = 64;
const MAX_OFFERED: usize = 256;
/// How far back commits are offered.
const HISTORY_OFFERED: &str = "--max-count=20000";

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct WorkCheck {
    pub refusal: Option<String>,
    /// What stays, besides the files git ignores.
    pub stays: Vec<String>,
}

/// Looks at the thread's folder. Changes nothing.
pub(crate) async fn check(folder: &Path) -> Result<WorkCheck> {
    let mut check = WorkCheck::default();
    check.refusal = refusal(folder).await?;
    if check.refusal.is_some() {
        return Ok(check);
    }
    let (top, _) = checkout_of(folder).await?;
    let stashes = git(&top, &["stash", "list", "--format=%H"], &[])
        .await?
        .lines()
        .count();
    match stashes {
        0 => {}
        1 => check.stays.push("1 stash".into()),
        count => check.stays.push(format!("{count} stashes")),
    }
    for repository in new_files(&top, &[]).await?.repositories {
        check
            .stays
            .push(format!("{}, a repository of its own", shown(&repository)));
    }
    let overlooked = overlooked_edits(&top).await?;
    if !overlooked.is_empty() {
        check.stays.push(format!(
            "your edits to {}, which git was told to overlook",
            super::listed(&overlooked)
        ));
    }
    Ok(check)
}

/// Why the folder's work can't go.
pub(super) async fn refusal(folder: &Path) -> Result<Option<String>> {
    let has_commit = git(
        folder,
        &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
        &[],
    )
    .await
    .is_ok();
    if !is_repository(folder).await || !has_commit {
        return Ok(Some(
            "The folder isn't in a git repository with a commit.".into(),
        ));
    }
    let (top, _) = checkout_of(folder).await?;
    if let Some(operation) = workspaces::paused_operation_in(&top).await? {
        return Ok(Some(format!(
            "A {operation} is paused, so finish or stop it first."
        )));
    }
    let conflicts = git(&top, &["ls-files", "--unmerged"], &[]).await?;
    if !conflicts.is_empty() {
        return Ok(Some(
            "Some files have conflicts, so resolve them first.".into(),
        ));
    }
    let sparse = git(&top, &["config", "--bool", "core.sparseCheckout"], &[])
        .await
        .unwrap_or_default();
    if sparse.trim() == "true" {
        return Ok(Some(
            "It's a sparse checkout, with only some of the files, which can't move.".into(),
        ));
    }
    if let Some(reason) = workspaces::unsent_in_submodules(&top).await? {
        return Ok(Some(reason));
    }
    let changed = changed_files(&top).await?;
    if touches_lfs(&top, &changed).await? {
        return Ok(Some(
            "Some files in Git LFS are changed or not pushed. Push them first: git doesn't have \
             their contents."
                .into(),
        ));
    }
    Ok(too_big(&top, &changed))
}

/// The files with changes and the new ones.
async fn changed_files(top: &Path) -> Result<Vec<Vec<u8>>> {
    let changed = git_with_input(
        top,
        &with_private(&[
            "diff",
            "--name-only",
            "--no-renames",
            "--ignore-submodules",
            "-z",
            "HEAD",
        ]),
        &[("GIT_OPTIONAL_LOCKS", "0")],
        &[],
    )
    .await?;
    let mut files: Vec<Vec<u8>> = names(&changed).map(<[u8]>::to_vec).collect();
    files.extend(new_files(top, &[]).await?.files);
    Ok(files)
}

/// Whether the changes, or commits no remote has, are of files kept in Git LFS.
async fn touches_lfs(top: &Path, changed: &[Vec<u8>]) -> Result<bool> {
    let unpushed = git_with_input(
        top,
        &[
            "log",
            "--name-only",
            "--no-renames",
            "--diff-filter=AM",
            "--format=",
            "-z",
            "HEAD",
            "--not",
            "--remotes",
        ],
        &[],
        &[],
    )
    .await?;
    let files = joined(
        changed
            .iter()
            .map(Vec::as_slice)
            // git ends each commit's list with a newline before the next.
            .chain(names(&unpushed).map(|name| name.strip_prefix(b"\n").unwrap_or(name))),
    );
    if files.is_empty() {
        return Ok(false);
    }
    let attributes =
        git_with_input(top, &["check-attr", "--stdin", "-z", "filter"], &[], &files).await?;
    // Each file's name, attribute and value.
    let fields: Vec<&[u8]> = attributes.split(|byte| *byte == 0).collect();
    Ok(fields
        .chunks(3)
        .any(|entry| entry.get(2) == Some(&&b"lfs"[..])))
}

/// Before git copies them all into its repository: whether the changed files alone are more
/// than a move sends.
fn too_big(top: &Path, changed: &[Vec<u8>]) -> Option<String> {
    let mut sizes: Vec<(u64, String)> = changed
        .iter()
        .filter_map(|name| {
            let name = shown(name);
            let metadata = std::fs::symlink_metadata(top.join(&name)).ok()?;
            metadata.is_file().then_some((metadata.len(), name))
        })
        .collect();
    let total: u64 = sizes.iter().map(|(size, _)| size).sum();
    if total <= MAX_MOVE_BYTES {
        return None;
    }
    sizes.sort_by(|a, b| b.cmp(a));
    Some(over_limit(total, &sizes))
}

/// The refusal for `total` bytes, naming the largest files.
pub(super) fn over_limit(total: u64, largest: &[(u64, String)]) -> String {
    let named: Vec<String> = largest
        .iter()
        .take(3)
        .map(|(size, name)| format!("{name} ({})", megabytes(*size)))
        .collect();
    let mut reason = format!(
        "It's {}, and a move takes {} at most.",
        megabytes(total),
        megabytes(MAX_MOVE_BYTES)
    );
    if !named.is_empty() {
        reason.push_str(&format!(" The largest: {}.", named.join(", ")));
    }
    reason
}

fn megabytes(bytes: u64) -> String {
    format!("{} MB", bytes.div_ceil(1024 * 1024))
}

/// Files marked `assume-unchanged` or `skip-worktree` that differ from the index: git shows no
/// change in them, and neither does anything that goes by it.
pub(super) async fn overlooked_edits(top: &Path) -> Result<Vec<String>> {
    let tags = git_with_input(top, &["ls-files", "-v", "-z"], &[], &[]).await?;
    let marked: Vec<&[u8]> = names(&tags)
        .filter(|entry| {
            entry
                .first()
                .is_some_and(|tag| tag.is_ascii_lowercase() || *tag == b'S')
        })
        .filter_map(|entry| entry.get(2..))
        .filter(|name| top.join(shown(name)).symlink_metadata().is_ok())
        .collect();
    let mut edited = Vec::new();
    for name in marked {
        let name = shown(name);
        let Ok(now) = git(top, &["hash-object", "--", &name], &[]).await else {
            continue;
        };
        let kept = git(top, &["rev-parse", &format!(":{name}")], &[])
            .await
            .unwrap_or_default();
        if now.trim() != kept.trim() {
            edited.push(name);
        }
    }
    Ok(edited)
}

/// The files git ignores here among `files`, as a `-z` list.
pub(super) async fn ignored_among(top: &Path, files: &[u8]) -> Result<Vec<Vec<u8>>> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    // 1 is none.
    let ignored = git_answering(
        top,
        &["check-ignore", "--no-index", "--stdin", "-z"],
        &[],
        files,
        &[0, 1],
    )
    .await?;
    Ok(names(&ignored).map(<[u8]>::to_vec).collect())
}

/// Commits the other machine may have, the newest first: the bundle starts from those it does.
/// The newest ancestors, then ever fewer, and where the remotes' branches are.
pub(crate) async fn offered_commits(folder: &Path) -> Result<Vec<String>> {
    let history = git(folder, &["rev-list", HISTORY_OFFERED, "HEAD"], &[]).await?;
    let mut offered: Vec<String> = Vec::new();
    let (mut next, mut step) = (NEWEST_OFFERED, 1);
    for (index, commit) in history.lines().enumerate() {
        if index < NEWEST_OFFERED || index == next {
            offered.push(commit.to_string());
        }
        if index == next {
            step *= 2;
            next += step;
        }
    }
    let remotes = git(
        folder,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(objectname)",
            "refs/remotes",
        ],
        &[],
    )
    .await?;
    for commit in remotes.lines() {
        if offered.len() >= MAX_OFFERED {
            break;
        }
        if !offered.iter().any(|known| known == commit) {
            offered.push(commit.to_string());
        }
    }
    Ok(offered)
}
