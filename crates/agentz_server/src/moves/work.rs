//! A thread's work as git carries it to another machine: its commits, the index, the working
//! tree with new files, and its turns' checkpoints, in one bundle.
//!
//! [`check`] says whether the folder can go and what stays, [`pack`] writes the bundle and
//! [`apply`] makes the thread a folder from it, or undoes whatever it made. The folder it
//! comes from is only read: trees are written with private indexes, and the refs that name
//! them for the bundle go right after.
//!
//! A chat's folder goes as its files, or as a repository when it is one ([`chat`]).
//!
//! What stays: files git ignores, a new `.env` it doesn't, repositories inside the folder that
//! aren't submodules, stashes, and edits git was told to overlook.

mod apply;
mod back;
mod chat;
mod check;
mod pack;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use agentz_protocol::thread_move::MoveId;
use anyhow::{Context as _, Result, anyhow};
use projects::WorkspaceKind;
use serde::{Deserialize, Serialize};

pub(crate) use apply::{Applied, ApplyWork, WorkUndo, apply, has_commits, undo};
pub(crate) use back::{Back, branch_since, settle};
pub(crate) use chat::{
    SentChat, apply_chat, chat_changed_since, chat_refusal, chat_stays, pack_chat,
    repository_of_chat, write_chat,
};
pub(crate) use check::{check, offered_commits};
pub(crate) use pack::{PackWork, changed_since, pack};

use crate::git::{NO_HOOKS, command, git};

/// The most a move sends, everything together.
pub(crate) const MAX_MOVE_BYTES: u64 = 500 * 1024 * 1024;
/// Where a move's commits are named while they're packed, and after they arrive until the
/// thread's own refs name them.
const MOVE_REF_ROOT: &str = "refs/agentz/moves";
/// Neither the user's hooks nor their file system monitor hear of a private index.
const PRIVATE: [&str; 6] = [
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.safecrlf=false",
    NO_HOOKS[0],
    NO_HOOKS[1],
];
const AUTHOR: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "agentZ"),
    ("GIT_AUTHOR_EMAIL", "agentz@users.noreply.github.com"),
    ("GIT_COMMITTER_NAME", "agentZ"),
    ("GIT_COMMITTER_EMAIL", "agentz@users.noreply.github.com"),
];

/// The work in a bundle, for the machine it goes to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct SentWork {
    /// What the thread worked in; a project's own checkout counts as a worktree.
    pub kind: WorkspaceKind,
    /// `None` with `HEAD` detached.
    pub branch: Option<String>,
    /// The remote branch it tracks, such as `origin/feature`.
    pub upstream: Option<String>,
    pub head: String,
    pub index_tree: String,
    pub tree: String,
    /// Commits of the two trees, by which the bundle brings them.
    index_commit: String,
    tree_commit: String,
    /// The folder the thread worked in inside its repository, with `/`, empty for its top.
    pub subfolder: String,
    refs: Vec<SentRef>,
    /// The checkpoints were too big to go.
    pub checkpoints_left: bool,
    /// The repositories inside the folder that stayed.
    pub inner_repositories: Vec<String>,
}

impl SentWork {
    /// The names another machine sent become git's arguments and commands here, so each is what
    /// it's taken for.
    async fn check(&self, folder: &Path) -> Result<()> {
        let hashes = [
            &self.head,
            &self.index_tree,
            &self.tree,
            &self.index_commit,
            &self.tree_commit,
        ];
        let is_known = hashes
            .into_iter()
            .chain(self.refs.iter().map(|sent| &sent.commit))
            .all(|hash| {
                matches!(hash.len(), 40 | 64) && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
            && self.refs.iter().all(|sent| {
                let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-/".contains(&byte);
                sent.name.bytes().all(is_plain) && sent.name.split('/').all(|part| !part.is_empty())
            })
            && Path::new(&self.subfolder)
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_)));
        anyhow::ensure!(is_known, "what was sent isn't a thread's work");
        let branch = self.branch.iter().map(|name| format!("refs/heads/{name}"));
        let upstream = self.upstream.iter();
        for name in branch.chain(upstream.map(|name| format!("refs/remotes/{name}"))) {
            let is_starting_with_dash = name.splitn(3, '/').nth(2).unwrap_or("-").starts_with('-');
            let checked = git(folder, &["check-ref-format", &name], &[]).await;
            anyhow::ensure!(
                checked.is_ok() && !is_starting_with_dash,
                "{name:?} isn't a branch's name"
            );
        }
        Ok(())
    }
}

/// One of the thread's checkpoint refs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SentRef {
    /// Which of [`crate::checkpoints::Checkpoints::ref_prefixes`] it's under.
    root: usize,
    /// The rest of its name: `3`, `4-start`, `turns/2`.
    name: String,
    commit: String,
}

/// A folder's state in git, whole.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Snapshot {
    pub branch: Option<String>,
    pub head: String,
    pub index_tree: String,
    pub tree: String,
    pub inner_repositories: Vec<String>,
}

fn move_ref(id: &MoveId, name: &str) -> String {
    format!("{MOVE_REF_ROOT}/{}/{name}", id.0)
}

/// Removes the refs that name the move's commits.
async fn forget_move_refs(folder: &Path, id: &MoveId) -> Result<()> {
    delete_refs(folder, &format!("{MOVE_REF_ROOT}/{}/", id.0)).await
}

async fn delete_refs(folder: &Path, prefix: &str) -> Result<()> {
    let refs = git(
        folder,
        &["for-each-ref", "--format=%(refname)", prefix],
        &[],
    )
    .await?;
    let delete: String = refs
        .lines()
        .map(|name| format!("delete {name}\n"))
        .collect();
    update_refs(folder, &delete).await
}

/// `git update-ref --stdin`: all of them, or none.
async fn update_refs(folder: &Path, commands: &str) -> Result<()> {
    if commands.is_empty() {
        return Ok(());
    }
    let args = [NO_HOOKS[0], NO_HOOKS[1], "update-ref", "--stdin"];
    git_with_input(folder, &args, &[], commands.as_bytes()).await?;
    Ok(())
}

/// Runs git with `input` and returns the bytes it printed, which may name files that aren't
/// UTF-8.
async fn git_with_input(
    folder: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    input: &[u8],
) -> Result<Vec<u8>> {
    git_answering(folder, args, env, input, &[0]).await
}

/// [`git_with_input`], taking `codes` for success: some commands exit with 1 for "none".
async fn git_answering(
    folder: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    input: &[u8],
    codes: &[i32],
) -> Result<Vec<u8>> {
    let child = command(folder, args, env)
        .stdin(child_process::input(input).context("giving git its input")?)
        .spawn()
        .context("running git")?;
    let output = child_process::wait_with_output(child)
        .await
        .context("running git")?;
    if !output
        .status
        .code()
        .is_some_and(|code| codes.contains(&code))
    {
        return Err(anyhow!(
            "git {} failed: {}",
            args.iter()
                .find(|arg| !arg.starts_with('-') && !arg.contains('='))
                .unwrap_or(&""),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output.stdout)
}

/// The names in a `-z` list.
fn names(list: &[u8]) -> impl Iterator<Item = &[u8]> {
    list.split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
}

fn joined<'a>(names: impl IntoIterator<Item = &'a [u8]>) -> Vec<u8> {
    let mut list = Vec::new();
    for name in names {
        list.extend(name);
        list.push(0);
    }
    list
}

fn shown(name: &[u8]) -> String {
    String::from_utf8_lossy(name)
        .trim_end_matches('/')
        .to_string()
}

/// `.env` and `.env.local`, which hold secrets, but not the examples kept for others.
fn is_env_file(path: &[u8]) -> bool {
    let name = path.rsplit(|byte| *byte == b'/').next().unwrap_or(path);
    let name = name.to_ascii_lowercase();
    let Some(rest) = name.strip_prefix(b".env") else {
        return false;
    };
    (rest.is_empty() || rest.starts_with(b"."))
        && ![&b".example"[..], b".sample", b".template"]
            .iter()
            .any(|example| rest.ends_with(example))
}

/// The top folder of the checkout `folder` is in, and `folder` inside it, with `/`.
pub(crate) async fn checkout_of(folder: &Path) -> Result<(PathBuf, String)> {
    let output = git(
        folder,
        &["rev-parse", "--show-toplevel", "--show-prefix"],
        &[],
    )
    .await?;
    let mut lines = output.lines();
    let top = PathBuf::from(lines.next().context("git named no top folder")?);
    let top = dunce::canonicalize(&top).unwrap_or(top);
    let prefix = lines.next().unwrap_or_default();
    Ok((top, prefix.trim_end_matches('/').to_string()))
}

/// Private index files, in the checkout's git folder, removed when done.
struct PrivateIndexes {
    folder: PathBuf,
    made: Vec<PathBuf>,
}

impl PrivateIndexes {
    async fn new(top: &Path) -> Result<Self> {
        let git_dir = git(top, &["rev-parse", "--absolute-git-dir"], &[]).await?;
        Ok(Self {
            folder: PathBuf::from(git_dir.trim_end_matches(['\r', '\n'])),
            made: Vec::new(),
        })
    }

    fn name(&mut self) -> PathBuf {
        let path = self.folder.join(format!(
            "agentz-move-index-{}",
            uuid::Uuid::new_v4().simple()
        ));
        self.made.push(path.clone());
        path
    }

    /// A copy of `source`, as old as it is: git hashes the files changed in the same moment as
    /// the index again, which a newer copy would keep it from.
    async fn copy_of(&mut self, source: &Path) -> Result<PathBuf> {
        let copy = self.name();
        let modified = match tokio::fs::metadata(source).await {
            Ok(metadata) => metadata.modified()?,
            // Nothing was ever added.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(copy),
            Err(error) => return Err(error).context("reading git's index"),
        };
        tokio::fs::copy(source, &copy)
            .await
            .context("copying git's index")?;
        let times = std::fs::FileTimes::new().set_modified(modified);
        std::fs::File::options()
            .write(true)
            .open(&copy)
            .and_then(|file| file.set_times(times))
            .context("copying git's index")?;
        Ok(copy)
    }
}

impl Drop for PrivateIndexes {
    fn drop(&mut self) {
        for path in &self.made {
            // A killed git can leave its lock behind.
            for path in [path.clone(), path.with_extension("lock")] {
                if let Err(error) = std::fs::remove_file(&path)
                    && error.kind() != std::io::ErrorKind::NotFound
                {
                    log::error!("failed to remove {}: {error}", path.display());
                }
            }
        }
    }
}

/// The files in the folder that aren't in git and that it doesn't ignore: the repositories
/// inside it that aren't submodules, new `.env`s, and the rest.
#[derive(Default)]
struct NewFiles {
    repositories: Vec<Vec<u8>>,
    env_files: Vec<Vec<u8>>,
    files: Vec<Vec<u8>>,
}

async fn new_files(top: &Path, env: &[(&str, &str)]) -> Result<NewFiles> {
    let listed = git_with_input(
        top,
        &["ls-files", "--others", "--exclude-standard", "-z"],
        env,
        &[],
    )
    .await?;
    let mut new = NewFiles::default();
    for name in names(&listed) {
        // git doesn't look into a repository of its own.
        if name.ends_with(b"/") {
            new.repositories.push(name.to_vec());
        } else if is_env_file(name) {
            new.env_files.push(name.to_vec());
        } else {
            new.files.push(name.to_vec());
        }
    }
    Ok(new)
}

/// The checkout as it is now, written as trees into its repository. `top` is its top folder,
/// with a commit and no conflicts.
pub(crate) async fn snapshot(top: &Path) -> Result<Snapshot> {
    let head = git(top, &["rev-parse", "--verify", "HEAD^{commit}"], &[])
        .await?
        .trim()
        .to_string();
    let branch = crate::git::checked_out_branch(top).await;
    let users_index = git(
        top,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
        &[],
    )
    .await?;
    let users_index = PathBuf::from(users_index.trim_end_matches(['\r', '\n']));
    let mut indexes = PrivateIndexes::new(top).await?;

    let index = indexes.copy_of(&users_index).await?;
    let index_value = index.to_string_lossy().into_owned();
    let env = [("GIT_INDEX_FILE", index_value.as_str())];
    let added = git_with_input(
        top,
        &with_private(&[
            "diff",
            "--cached",
            // One only named so far (`git add -N`) would be written with the rest below.
            "--ita-visible-in-index",
            "--name-only",
            "--no-renames",
            "--diff-filter=A",
            "-z",
            "HEAD",
        ]),
        &env,
        &[],
    )
    .await?;
    let staged_env = joined(names(&added).filter(|name| is_env_file(name)));
    if !staged_env.is_empty() {
        remove_from_index(top, &env, &staged_env).await?;
    }
    let index_tree = write_tree(top, &env).await?;
    let new = new_files(top, &env).await?;

    let everything = indexes.copy_of(&index).await?;
    let everything_value = everything.to_string_lossy().into_owned();
    let env = [("GIT_INDEX_FILE", everything_value.as_str())];
    let mut pathspecs = b":(top)\0".to_vec();
    for name in new.repositories.iter().chain(&new.env_files) {
        pathspecs.extend(b":(top,exclude,literal)");
        pathspecs.extend(name.strip_suffix(b"/").unwrap_or(name));
        pathspecs.push(0);
    }
    git_with_input(
        top,
        &with_private(&["add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"]),
        &env,
        &pathspecs,
    )
    .await?;
    let tree = write_tree(top, &env).await?;
    Ok(Snapshot {
        branch,
        head,
        index_tree,
        tree,
        inner_repositories: new.repositories.iter().map(|name| shown(name)).collect(),
    })
}

fn with_private<'a>(args: &[&'a str]) -> Vec<&'a str> {
    let mut all = Vec::from(PRIVATE);
    all.extend(args);
    all
}

async fn remove_from_index(top: &Path, env: &[(&str, &str)], files: &[u8]) -> Result<()> {
    git_with_input(
        top,
        &with_private(&["update-index", "--force-remove", "-z", "--stdin"]),
        env,
        files,
    )
    .await?;
    Ok(())
}

async fn write_tree(top: &Path, env: &[(&str, &str)]) -> Result<String> {
    let tree = git(top, &with_private(&["write-tree"]), env).await?;
    let tree = tree.trim().to_string();
    anyhow::ensure!(!tree.is_empty(), "git write-tree printed no tree");
    Ok(tree)
}

/// The files that differ between two trees.
async fn differing(top: &Path, from: &str, to: &str) -> Result<Vec<String>> {
    if from == to {
        return Ok(Vec::new());
    }
    let listed = git_with_input(
        top,
        &[
            "diff-tree",
            "-r",
            "--name-only",
            "--no-renames",
            "-z",
            from,
            to,
        ],
        &[],
        &[],
    )
    .await?;
    Ok(names(&listed).map(shown).collect())
}

/// `3 files` with what they are, at most three of them: `a.txt, b.txt, …`.
fn listed(files: &[String]) -> String {
    const NAMED: usize = 3;
    let mut text = files
        .iter()
        .take(NAMED)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if files.len() > NAMED {
        text.push_str(", …");
    }
    text
}

fn files_count(count: usize) -> String {
    match count {
        1 => "1 file".into(),
        count => format!("{count} files"),
    }
}
