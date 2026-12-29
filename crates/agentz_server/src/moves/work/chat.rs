//! A chat's folder, which belongs to no project: its files as they are, or when the folder is a
//! git repository, that repository's work, in one of its own there with no remote.

use std::io::{Read as _, Write as _};
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context as _, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use super::check::over_limit;
use super::{ApplyWork, MOVE_REF_ROOT, checkout_of, delete_refs, is_env_file, update_refs};
use crate::git::git;

/// The most files a chat's folder may have.
const MAX_FILES: usize = 20_000;

/// A chat's files, whose contents follow each other in one file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct SentChat {
    files: Vec<SentFile>,
    /// The repositories inside the folder that stayed.
    pub inner_repositories: Vec<String>,
    /// The folder is a repository without a commit yet.
    is_new_repository: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SentFile {
    /// Inside the folder, with `/`.
    path: String,
    bytes: u64,
    executable: bool,
}

/// Whether the chat's folder is a git repository of its own with a commit, which goes as one.
/// One the folder is only inside of (a home folder kept in git) isn't the chat's.
pub(crate) async fn repository_of_chat(folder: &Path) -> bool {
    let has_commit = git(
        folder,
        &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"],
        &[],
    )
    .await
    .is_ok();
    if !has_commit {
        return false;
    }
    let folder = dunce::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    checkout_of(&folder)
        .await
        .is_ok_and(|(top, _)| top == folder)
}

struct ChatFolder {
    files: Vec<(PathBuf, SentFile)>,
    inner_repositories: Vec<String>,
    /// A link, or something that isn't a file at all.
    unsendable: Option<String>,
}

/// The folder's files, less what a `.gitignore` in it names, `node_modules`, `.env`s and
/// repositories inside it.
fn read_folder(folder: &Path) -> Result<ChatFolder> {
    let mut found = ChatFolder {
        files: Vec::new(),
        inner_repositories: Vec::new(),
        unsendable: None,
    };
    let top = folder.to_path_buf();
    let inner = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let walker = {
        let inner = inner.clone();
        ignore::WalkBuilder::new(folder)
            .hidden(false)
            .parents(false)
            .ignore(false)
            .git_global(false)
            .git_exclude(false)
            .require_git(false)
            .sort_by_file_name(std::ffi::OsStr::cmp)
            .filter_entry(move |entry| {
                let name = entry.file_name();
                if name == ".git" || name == "node_modules" {
                    return false;
                }
                let is_inner = entry.depth() > 0 && entry.path().join(".git").exists();
                if is_inner && let Ok(mut inner) = inner.lock() {
                    inner.push(entry.path().to_path_buf());
                }
                !is_inner
            })
            .build()
    };
    for entry in walker {
        let entry = entry.context("reading the chat's folder")?;
        let kind = entry.file_type();
        if kind.is_some_and(|kind| kind.is_dir()) {
            continue;
        }
        let path = slashed(&top, entry.path())?;
        if is_env_file(path.as_bytes()) {
            continue;
        }
        if !kind.is_some_and(|kind| kind.is_file()) {
            found.unsendable.get_or_insert(path);
            continue;
        }
        let metadata = entry.metadata().context("reading the chat's folder")?;
        found.files.push((
            entry.path().to_path_buf(),
            SentFile {
                path,
                bytes: metadata.len(),
                executable: is_executable(&metadata),
            },
        ));
        ensure!(
            found.files.len() <= MAX_FILES,
            "The chat's folder has over {MAX_FILES} files."
        );
    }
    if let Ok(inner) = inner.lock() {
        for repository in inner.iter() {
            found.inner_repositories.push(slashed(&top, repository)?);
        }
    }
    Ok(found)
}

fn slashed(top: &Path, path: &Path) -> Result<String> {
    let inside = path
        .strip_prefix(top)
        .context("a file outside the folder")?;
    let names: Option<Vec<&str>> = inside
        .components()
        .map(|component| component.as_os_str().to_str())
        .collect();
    let names =
        names.with_context(|| format!("The name of {} can't be read.", inside.display()))?;
    Ok(names.join("/"))
}

#[cfg(unix)]
fn is_executable(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;

    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_: &std::fs::Metadata) -> bool {
    false
}

impl ChatFolder {
    fn refusal(&self, limit: u64) -> Option<String> {
        if let Some(path) = &self.unsendable {
            return Some(format!(
                "{path} in the chat's folder is a link or a special file, which can't move."
            ));
        }
        let total: u64 = self.files.iter().map(|(_, file)| file.bytes).sum();
        if total <= limit {
            return None;
        }
        let mut largest: Vec<(u64, String)> = self
            .files
            .iter()
            .map(|(_, file)| (file.bytes, file.path.clone()))
            .collect();
        largest.sort_by(|a, b| b.cmp(a));
        Some(over_limit(total, &largest))
    }
}

/// Why a chat's folder that isn't a repository can't go.
pub(crate) async fn chat_refusal(folder: PathBuf, limit: u64) -> Result<Option<String>> {
    tokio::task::spawn_blocking(move || Ok(read_folder(&folder)?.refusal(limit)))
        .await
        .context("reading the chat's folder")?
}

/// What of it stays, besides what a `.gitignore` in it names.
pub(crate) async fn chat_stays(folder: PathBuf) -> Result<Vec<String>> {
    tokio::task::spawn_blocking(move || {
        Ok(read_folder(&folder)?
            .inner_repositories
            .into_iter()
            .map(|repository| format!("{repository}, a repository of its own"))
            .collect())
    })
    .await
    .context("reading the chat's folder")?
}

/// Writes the chat's files into `contents`.
pub(crate) async fn pack_chat(folder: PathBuf, contents: PathBuf, limit: u64) -> Result<SentChat> {
    tokio::task::spawn_blocking(move || {
        let found = read_folder(&folder)?;
        if let Some(reason) = found.refusal(limit) {
            bail!(reason);
        }
        let mut writer = std::io::BufWriter::new(
            std::fs::File::create(&contents).context("packing the chat's files")?,
        );
        let mut files = Vec::with_capacity(found.files.len());
        for (path, mut file) in found.files {
            let mut source = match std::fs::File::open(&path) {
                Ok(source) => source,
                // Deleted since the folder was read.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(error).with_context(|| format!("reading {}", file.path));
                }
            };
            // As long as it is now, which it may have grown to.
            file.bytes = std::io::copy(&mut source, &mut writer)
                .with_context(|| format!("reading {}", file.path))?;
            files.push(file);
        }
        writer
            .into_inner()
            .map_err(std::io::IntoInnerError::into_error)
            .and_then(|file| file.sync_all())
            .context("packing the chat's files")?;
        Ok(SentChat {
            files,
            inner_repositories: found.inner_repositories,
            is_new_repository: folder.join(".git").exists(),
        })
    })
    .await
    .context("packing the chat's files")?
}

/// The files that were written after `at`, when the chat was packed.
pub(crate) async fn chat_changed_since(folder: PathBuf, at: SystemTime) -> Result<Vec<String>> {
    tokio::task::spawn_blocking(move || {
        Ok(read_folder(&folder)?
            .files
            .into_iter()
            .filter(|(path, _)| {
                std::fs::metadata(path)
                    .and_then(|metadata| metadata.modified())
                    .is_ok_and(|modified| modified > at)
            })
            .map(|(_, file)| file.path)
            .collect())
    })
    .await
    .context("reading the chat's folder")?
}

/// Writes a chat's files into `folder`, made for it and empty.
pub(crate) async fn write_chat(sent: &SentChat, contents: PathBuf, folder: &Path) -> Result<()> {
    let files = sent.files.clone();
    let to = folder.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let mut contents = std::io::BufReader::new(
            std::fs::File::open(contents).context("reading the chat's files")?,
        );
        for file in files {
            let inside = Path::new(&file.path);
            ensure!(
                inside
                    .components()
                    .all(|component| matches!(component, Component::Normal(_))),
                "{} is outside the chat's folder",
                file.path
            );
            write_file(&mut contents, &to.join(inside), &file)
                .with_context(|| format!("{} can't be kept there", file.path))?;
        }
        Ok(())
    })
    .await
    .context("writing the chat's files")??;
    if sent.is_new_repository {
        git(folder, &["init", "-q"], &[]).await?;
    }
    Ok(())
}

fn write_file(contents: &mut impl std::io::Read, path: &Path, file: &SentFile) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Two names this file system takes for one would leave one file of them.
    let mut target = std::fs::File::create_new(path)?;
    let written = std::io::copy(&mut contents.take(file.bytes), &mut target)?;
    ensure!(written == file.bytes, "it came cut short");
    target.flush()?;
    #[cfg(unix)]
    if file.executable {
        use std::os::unix::fs::PermissionsExt as _;

        let mode = target.metadata()?.permissions().mode();
        target.set_permissions(std::fs::Permissions::from_mode(mode | 0o111))?;
    }
    Ok(())
}

/// Makes the repository a chat's folder was, in `work.repo`, the folder made for it.
pub(crate) async fn apply_chat(work: &ApplyWork<'_>) -> Result<()> {
    let (folder, sent) = (work.repo, work.sent);
    sent.check(folder).await?;
    git(folder, &["init", "-q"], &[]).await?;
    work.step("fetch")?;
    super::apply::take_in(folder, work).await?;
    work.step("branch")?;
    let branch = sent.branch.as_deref().unwrap_or(work.title_branch);
    update_refs(
        folder,
        &format!("create refs/heads/{branch} {}\n", sent.head),
    )
    .await?;
    let head = format!("refs/heads/{branch}");
    git(folder, &["symbolic-ref", "HEAD", &head], &[]).await?;
    work.fill(folder, false).await?;
    work.name_refs(folder, branch).await?;
    delete_refs(folder, &format!("{MOVE_REF_ROOT}/{}/", work.id.0)).await
}
