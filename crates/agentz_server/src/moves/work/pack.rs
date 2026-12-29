//! Writing a folder's work into a bundle.

use std::path::{Path, PathBuf};

use agentz_protocol::thread_move::MoveId;
use anyhow::{Context as _, Result, bail};
use projects::WorkspaceKind;

use super::check::{ignored_among, over_limit, refusal};
use super::{
    AUTHOR, MAX_MOVE_BYTES, PrivateIndexes, SentRef, SentWork, Snapshot, checkout_of, differing,
    forget_move_refs, git_with_input, is_env_file, joined, move_ref, names, remove_from_index,
    shown, snapshot, update_refs, write_tree,
};
use crate::checkpoints::Checkpoints;
use crate::git::{git, upstream};

pub(crate) struct PackWork<'a> {
    pub id: &'a MoveId,
    /// The folder the thread works in.
    pub folder: &'a Path,
    pub kind: WorkspaceKind,
    pub checkpoints: &'a Checkpoints,
    /// Commits the other machine has.
    pub have: &'a [String],
    /// How much the bundle may be: what the rest of the move leaves.
    pub limit: u64,
    pub bundle: PathBuf,
}

/// Writes the bundle. The folder and its branches stay as they are.
pub(crate) async fn pack(work: PackWork<'_>) -> Result<SentWork> {
    if let Some(reason) = refusal(work.folder).await? {
        bail!(reason);
    }
    let (top, subfolder) = checkout_of(work.folder).await?;
    let is_shallow = git(&top, &["rev-parse", "--is-shallow-repository"], &[]).await?;
    if work.have.is_empty() && is_shallow.trim() == "true" {
        bail!("Only part of the history is here. Run git fetch --unshallow first.");
    }
    let packed = write_bundle(&work, &top, subfolder).await;
    // They only named what goes into the bundle.
    forget_move_refs(&top, work.id).await?;
    packed
}

async fn write_bundle(work: &PackWork<'_>, top: &Path, subfolder: String) -> Result<SentWork> {
    let Snapshot {
        branch,
        head,
        index_tree,
        tree,
        inner_repositories,
    } = snapshot(top).await?;
    let index_commit = commit_tree(top, &index_tree, Some(&head), None).await?;
    let tree_commit = commit_tree(top, &tree, Some(&head), None).await?;
    let mut refs = thread_refs(work.checkpoints, top).await?;
    without_what_stays(top, &mut refs).await?;

    let named = |refs: &[SentRef]| -> Vec<(String, String)> {
        let mut commits: Vec<&str> = refs.iter().map(|sent| sent.commit.as_str()).collect();
        commits.sort();
        commits.dedup();
        [
            (move_ref(work.id, "head"), head.clone()),
            (move_ref(work.id, "index"), index_commit.clone()),
            (move_ref(work.id, "tree"), tree_commit.clone()),
        ]
        .into_iter()
        .chain(commits.into_iter().map(|commit| {
            (
                move_ref(work.id, &format!("checkpoints/{commit}")),
                commit.to_string(),
            )
        }))
        .collect()
    };
    let mut checkpoints_left = false;
    let mut size = bundle(work, top, &named(&refs)).await?;
    if size > work.limit && !refs.is_empty() {
        refs.clear();
        checkpoints_left = true;
        size = bundle(work, top, &named(&refs)).await?;
    }
    if size > work.limit {
        let largest = largest_files(top, work.have, &tree_commit).await?;
        bail!(over_limit(
            size + (MAX_MOVE_BYTES - work.limit.min(MAX_MOVE_BYTES)),
            &largest
        ));
    }
    Ok(SentWork {
        kind: work.kind,
        upstream: upstream(top).await,
        branch,
        head,
        index_tree,
        tree,
        index_commit,
        tree_commit,
        subfolder,
        refs,
        checkpoints_left,
        inner_repositories,
    })
}

/// Names the commits and bundles them, less what the other machine has. Returns the size.
async fn bundle(work: &PackWork<'_>, top: &Path, named: &[(String, String)]) -> Result<u64> {
    let create: String = named
        .iter()
        .map(|(name, commit)| format!("update {name} {commit}\n"))
        .collect();
    forget_move_refs(top, work.id).await?;
    update_refs(top, &create).await?;
    let mut revisions: String = named.iter().map(|(name, _)| format!("{name}\n")).collect();
    for commit in work.have {
        revisions.push_str(&format!("^{commit}\n"));
    }
    let bundle = work.bundle.to_string_lossy();
    git_with_input(
        top,
        &["bundle", "create", &bundle, "--stdin"],
        &[],
        revisions.as_bytes(),
    )
    .await
    .context("packing its commits and changes")?;
    let metadata = tokio::fs::metadata(&work.bundle)
        .await
        .context("reading the bundle")?;
    Ok(metadata.len())
}

async fn commit_tree(
    top: &Path,
    tree: &str,
    parent: Option<&str>,
    date: Option<&str>,
) -> Result<String> {
    let mut args = vec!["commit-tree", tree, "-m", "agentZ move"];
    if let Some(parent) = parent {
        args.extend(["-p", parent]);
    }
    let mut env = Vec::from(AUTHOR);
    if let Some(date) = date {
        env.extend([("GIT_AUTHOR_DATE", date), ("GIT_COMMITTER_DATE", date)]);
    }
    let commit = git(top, &args, &env).await?;
    Ok(commit.trim().to_string())
}

/// The thread's checkpoints, by where they are under its prefixes.
async fn thread_refs(checkpoints: &Checkpoints, top: &Path) -> Result<Vec<SentRef>> {
    let mut refs = Vec::new();
    for (root, prefix) in checkpoints.ref_prefixes().into_iter().enumerate() {
        let listed = git(
            top,
            &[
                "for-each-ref",
                "--format=%(objectname) %(refname)",
                &format!("{prefix}/"),
            ],
            &[],
        )
        .await?;
        for line in listed.lines() {
            let Some((commit, name)) = line.split_once(' ') else {
                continue;
            };
            let Some(name) = name
                .strip_prefix(prefix)
                .and_then(|name| name.strip_prefix('/'))
            else {
                continue;
            };
            refs.push(SentRef {
                root,
                name: name.to_string(),
                commit: commit.to_string(),
            });
        }
    }
    Ok(refs)
}

/// Checkpoints taken before a file was ignored, or of a new `.env` that isn't, hold what is
/// said to stay: each such one is written again without those files, as old as it was.
async fn without_what_stays(top: &Path, refs: &mut [SentRef]) -> Result<()> {
    let mut commits: Vec<String> = refs.iter().map(|sent| sent.commit.clone()).collect();
    commits.sort();
    commits.dedup();
    let mut beyond_head: Vec<(String, Vec<Vec<u8>>)> = Vec::new();
    for commit in commits {
        let added = git_with_input(
            top,
            &[
                "diff",
                "--name-only",
                "--no-renames",
                "--diff-filter=A",
                "-z",
                "HEAD",
                &commit,
            ],
            &[],
            &[],
        )
        .await?;
        let files: Vec<Vec<u8>> = names(&added).map(<[u8]>::to_vec).collect();
        if !files.is_empty() {
            beyond_head.push((commit, files));
        }
    }
    let mut candidates: Vec<&[u8]> = beyond_head
        .iter()
        .flat_map(|(_, files)| files.iter().map(Vec::as_slice))
        .collect();
    candidates.sort();
    candidates.dedup();
    let ignored = ignored_among(top, &joined(candidates.iter().copied())).await?;
    let ignored: std::collections::HashSet<Vec<u8>> = ignored.into_iter().collect();
    for (commit, files) in beyond_head {
        let stay = joined(
            files
                .iter()
                .map(Vec::as_slice)
                .filter(|file| is_env_file(file) || ignored.contains(*file)),
        );
        if stay.is_empty() {
            continue;
        }
        let mut indexes = PrivateIndexes::new(top).await?;
        let index = indexes.name().to_string_lossy().into_owned();
        let env = [("GIT_INDEX_FILE", index.as_str())];
        git(top, &super::with_private(&["read-tree", &commit]), &env).await?;
        remove_from_index(top, &env, &stay).await?;
        let tree = write_tree(top, &env).await?;
        let date = git(top, &["show", "-s", "--format=%ct", &commit], &[]).await?;
        let date = format!("{} +0000", date.trim());
        let kept = commit_tree(top, &tree, None, Some(&date)).await?;
        for sent in refs.iter_mut().filter(|sent| sent.commit == commit) {
            sent.commit = kept.clone();
        }
    }
    Ok(())
}

/// The largest files the bundle would bring.
async fn largest_files(
    top: &Path,
    have: &[String],
    tree_commit: &str,
) -> Result<Vec<(u64, String)>> {
    let mut revisions = format!("{tree_commit}\n");
    for commit in have {
        revisions.push_str(&format!("^{commit}\n"));
    }
    let objects = git_with_input(
        top,
        &["rev-list", "--objects", "--stdin"],
        &[],
        revisions.as_bytes(),
    )
    .await?;
    let sizes = git_with_input(
        top,
        &[
            "cat-file",
            "--batch-check=%(objecttype) %(objectsize) %(rest)",
        ],
        &[],
        &objects,
    )
    .await?;
    let sizes = String::from_utf8_lossy(&sizes);
    let mut files: Vec<(u64, String)> = sizes
        .lines()
        .filter_map(|line| {
            let mut fields = line.splitn(3, ' ');
            let kind = fields.next()?;
            let size = fields.next()?.parse().ok()?;
            let name = shown(fields.next()?.as_bytes());
            (kind == "blob" && !name.is_empty()).then_some((size, name))
        })
        .collect();
    files.sort_by(|a, b| b.cmp(a));
    files.truncate(3);
    Ok(files)
}

/// The files in the folder that changed since it was packed, and the commit it's at if that did.
pub(crate) async fn changed_since(folder: &Path, sent: &SentWork) -> Result<Vec<String>> {
    let (top, _) = checkout_of(folder).await?;
    let now = snapshot(&top).await?;
    let mut changed = differing(&top, &sent.tree, &now.tree).await?;
    if now.head != sent.head {
        let commit = git(&top, &["log", "-1", "--format=%h %s", &now.head], &[]).await?;
        changed.push(format!("commit {}", commit.trim()));
    }
    Ok(changed)
}
