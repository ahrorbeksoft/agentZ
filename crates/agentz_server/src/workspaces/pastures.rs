//! Making a pasture, as cow's `create` does: a copy-on-write clone of the project (APFS's
//! `clonefile`, a reflink on Linux, a block clone on Windows' ReFS: `windows_copy`), put on
//! its branch, its git fixed up and its runtime files removed, and whether this machine can
//! make one; and deleting its build output, as cow's `clean` does.

use std::collections::HashSet;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

use agentz_protocol::workspace::PastureSupport;
#[cfg(target_os = "macos")]
use anyhow::anyhow;
use anyhow::{Context as _, Result};
use serde::Deserialize;
use util::ResultExt as _;

use super::losses::forget_paused_operations;
use super::remove_folder;
#[cfg(target_os = "linux")]
use super::short_id;
use crate::git::git;

/// Never cloned into pastures (cow): build output the pasture rebuilds itself, whose clone would
/// go stale as soon as the project rebuilt. Clean Build Output deletes them (cow's `clean`).
const BUILD_ARTIFACT_DIRS: &[&str] = &["target", ".build", "DerivedData", ".turbo"];
/// Runtime files a cloned project would otherwise appear to have open (cow).
const RUNTIME_FILE_EXTENSIONS: &[&str] = &["pid", "sock", "socket"];
/// Paths given to one git command at a time, well within the system's argument limit.
const PATHS_PER_COMMAND: usize = 200;

pub(super) async fn create_pasture(
    repo: &Path,
    path: &Path,
    branch: &str,
    base: &str,
    report: ReportCommands<'_>,
) -> Result<()> {
    let post_clone = PostClone::read(repo, report).await?;
    copy_project(repo, path).await?;
    switch_copy(path, branch, base, false).await?;
    finish_pasture(path, post_clone, report).await
}

/// A pasture's copy of the project, before it's put on its branch.
pub(super) async fn copy_project(repo: &Path, path: &Path) -> Result<()> {
    // A linked worktree's `.git` is a file pointing into its main repository, which a clone
    // would share (cow refuses them too).
    anyhow::ensure!(
        repo.join(".git").is_dir(),
        "{} is a git worktree or not a repository's top folder; pastures are made from a \
         repository's own checkout",
        repo.display()
    );
    let (source, destination) = (repo.to_path_buf(), path.to_path_buf());
    tokio::task::spawn_blocking(move || clone_folder(&source, &destination))
        .await
        .context("cloning the project")??;

    // The source's linked worktrees would be listed as this clone's own, with paths into the
    // source (cow).
    let inherited_worktrees = path.join(".git").join("worktrees");
    if inherited_worktrees.exists() {
        remove_folder(&inherited_worktrees).await?;
    }
    // The clone has the source's remote-tracking refs, so `git checkout origin/main` could
    // otherwise create a local branch shadowing them (cow).
    git(path, &["config", "--local", "checkout.guess", "false"], &[]).await?;
    // Its `info/exclude` still names the source's project-skills block: re-key it to the
    // clone before that reconciles its own links.
    let (source, destination) = (repo.to_path_buf(), path.to_path_buf());
    tokio::task::spawn_blocking(move || super::project_skills::retag(&destination, &source))
        .await
        .context("re-keying the clone's exclude")??;
    Ok(())
}

pub(super) async fn finish_pasture(
    path: &Path,
    post_clone: PostClone,
    report: ReportCommands<'_>,
) -> Result<()> {
    forget_paused_operations(path).await?;
    remove_runtime_files(path).await?;
    post_clone.apply(path, report).await
}

/// Puts a pasture's copy on a new branch from `base`, or with `reset` on `branch` at `base`
/// whether the copy has the branch or not. git carries the copy's uncommitted changes over
/// when they fit the base; the ones to files the base changes are left out, as are untracked
/// files where the base has files, so the switch goes through.
pub(super) async fn switch_copy(path: &Path, branch: &str, base: &str, reset: bool) -> Result<()> {
    let base = &super::qualify_branch(path, base).await;
    let create = if reset { "-B" } else { "-b" };
    let switch = ["checkout", "-q", "--no-track", create, branch, base];
    let Err(error) = git(path, &switch, &[]).await else {
        return Ok(());
    };
    let differing = git(
        path,
        &["diff", "--name-only", "--no-renames", "-z", "HEAD", base],
        &[],
    )
    .await
    .map_err(|_| error)?;
    let in_head: HashSet<String> = git(path, &["ls-tree", "-r", "-z", "--name-only", "HEAD"], &[])
        .await?
        .split('\0')
        .map(str::to_string)
        .collect();
    let (restored, added): (Vec<&str>, Vec<&str>) = differing
        .split('\0')
        .filter(|file| !file.is_empty())
        .partition(|file| in_head.contains(*file));
    for files in restored.chunks(PATHS_PER_COMMAND) {
        let mut args = vec!["checkout", "-q", "HEAD", "--"];
        args.extend(files);
        git(path, &args, &[]).await?;
    }
    for files in added.chunks(PATHS_PER_COMMAND) {
        let mut args = vec!["rm", "-q", "--cached", "--ignore-unmatch", "--"];
        args.extend(files);
        git(path, &args, &[]).await?;
        for file in files {
            let file = path.join(file);
            if file.is_file() || file.is_symlink() {
                tokio::fs::remove_file(&file)
                    .await
                    .with_context(|| format!("removing {}", file.display()))?;
            }
        }
    }
    git(path, &switch, &[]).await?;
    Ok(())
}

/// Whether a folder at a pasture's top is build output: a real folder, not a link to one.
pub(crate) fn is_build_output(name: &std::ffi::OsStr, file_type: std::fs::FileType) -> bool {
    file_type.is_dir() && BUILD_ARTIFACT_DIRS.iter().any(|build| name == *build)
}

/// Deletes the pasture's build output, as cow's `clean` does, and returns the room it took.
/// Runs on a blocking thread.
pub(crate) fn clean_build_output(pasture: &Path) -> Result<u64> {
    let mut freed = 0;
    for name in BUILD_ARTIFACT_DIRS {
        let folder = pasture.join(name);
        let Ok(metadata) = std::fs::symlink_metadata(&folder) else {
            continue;
        };
        if !is_build_output(std::ffi::OsStr::new(name), metadata.file_type()) {
            continue;
        }
        let bytes = crate::storage::disk_usage(&folder);
        std::fs::remove_dir_all(&folder)
            .with_context(|| format!("deleting {}", folder.display()))?;
        freed += bytes;
    }
    Ok(freed)
}

#[cfg(target_os = "macos")]
fn clone_folder(source: &Path, destination: &Path) -> Result<()> {
    let has_artifacts = BUILD_ARTIFACT_DIRS
        .iter()
        .any(|name| source.join(name).is_dir());
    if !has_artifacts {
        return clonefile(source, destination);
    }
    // cow's selective clone, without its symlinked dependency folders: everything at the top
    // but the build output, each entry in one `clonefile`.
    std::fs::create_dir(destination)
        .with_context(|| format!("creating {}", destination.display()))?;
    for entry in
        std::fs::read_dir(source).with_context(|| format!("reading {}", source.display()))?
    {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let name = entry.file_name();
        if is_build_output(&name, file_type) {
            continue;
        }
        let target = destination.join(&name);
        if file_type.is_symlink() {
            // `clonefile` would follow it.
            std::os::unix::fs::symlink(std::fs::read_link(entry.path())?, &target)?;
        } else {
            clonefile(&entry.path(), &target)?;
        }
    }
    Ok(())
}

#[cfg(windows)]
mod windows_copy;
#[cfg(windows)]
use windows_copy::clone_folder;

/// A reflink copy on btrfs or xfs, or else a full copy (cow on Linux).
#[cfg(target_os = "linux")]
#[allow(clippy::disallowed_methods, reason = "runs on a blocking thread")]
fn clone_folder(source: &Path, destination: &Path) -> Result<()> {
    use std::process::Command;

    let status = Command::new("cp")
        .arg("--reflink=always")
        .arg("-R")
        .arg(source)
        .arg(destination)
        .stderr(std::process::Stdio::null())
        .status();
    if status.is_ok_and(|status| status.success()) {
        return Ok(());
    }
    log::warn!("{} has no reflinks; copying it in full", source.display());
    if destination.exists() {
        std::fs::remove_dir_all(destination)?;
    }
    let status = Command::new("cp")
        .arg("-R")
        .arg(source)
        .arg(destination)
        .status()
        .context("running cp")?;
    anyhow::ensure!(status.success(), "copying {} failed", source.display());
    Ok(())
}

/// APFS's `clonefile(2)`: the whole tree in one call, sharing every block until it changes.
#[cfg(target_os = "macos")]
fn clonefile(source: &Path, destination: &Path) -> Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt as _;

    let source_c = CString::new(source.as_os_str().as_bytes()).context("source path")?;
    let destination_c =
        CString::new(destination.as_os_str().as_bytes()).context("destination path")?;
    // SAFETY: both are valid NUL-terminated paths that outlive the call.
    let result = unsafe { libc::clonefile(source_c.as_ptr(), destination_c.as_ptr(), 0) };
    if result != 0 {
        return Err(anyhow!(
            "cloning {} to {} failed: {}",
            source.display(),
            destination.display(),
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

async fn remove_runtime_files(path: &Path) -> Result<()> {
    let mut entries = tokio::fs::read_dir(path).await?;
    while let Some(entry) = entries.next_entry().await? {
        let entry_path = entry.path();
        let is_runtime_file = entry_path.extension().is_some_and(|extension| {
            RUNTIME_FILE_EXTENSIONS
                .iter()
                .any(|known| extension == *known)
        });
        if is_runtime_file && !entry.file_type().await?.is_dir() {
            tokio::fs::remove_file(&entry_path)
                .await
                .with_context(|| format!("removing {}", entry_path.display()))?;
        }
    }
    Ok(())
}

/// How many of a failed setup command's last lines, and at most how many bytes, its error says.
const FAILED_COMMAND_LINES: usize = 10;
const FAILED_COMMAND_BYTES: u64 = 2_000;

/// How the project's setup commands go, for the steps a new thread shows.
pub(crate) enum CommandProgress {
    /// The commands that will run once the project is copied, in order; none for a project
    /// without any.
    Listed(Vec<String>),
    /// The command of this index started, so what came before it is done.
    Started(usize),
}

pub(crate) type ReportCommands<'a> = &'a (dyn Fn(CommandProgress) + Send + Sync);

/// A repository's `.cow.json` `post_clone`: `remove` patterns, then `run` commands.
#[derive(Default, Deserialize)]
pub(super) struct PostClone {
    #[serde(default)]
    remove: Vec<String>,
    #[serde(default)]
    run: Vec<String>,
}

impl PostClone {
    /// Reads it from the project before the copy is made, so its commands are known meanwhile.
    pub(super) async fn read(repo: &Path, report: ReportCommands<'_>) -> Result<Self> {
        #[derive(Deserialize)]
        struct CowConfig {
            post_clone: Option<PostClone>,
        }
        let config = repo.join(".cow.json");
        let post_clone = if config.exists() {
            let text = tokio::fs::read_to_string(&config)
                .await
                .with_context(|| format!("reading {}", config.display()))?;
            let config: CowConfig = serde_json::from_str(&text).context("reading .cow.json")?;
            config.post_clone.unwrap_or_default()
        } else {
            PostClone::default()
        };
        report(CommandProgress::Listed(post_clone.run.clone()));
        Ok(post_clone)
    }

    async fn apply(&self, path: &Path, report: ReportCommands<'_>) -> Result<()> {
        for pattern in &self.remove {
            for matched in expand_pattern(path, pattern)? {
                if tokio::fs::symlink_metadata(&matched).await?.is_dir() {
                    remove_folder(&matched).await?;
                } else {
                    tokio::fs::remove_file(&matched)
                        .await
                        .with_context(|| format!("removing {}", matched.display()))?;
                }
            }
        }
        for (index, command) in self.run.iter().enumerate() {
            report(CommandProgress::Started(index));
            run_setup_command(path, command).await?;
        }
        Ok(())
    }
}

/// Runs one of the project's setup commands in its pasture. What it prints goes to the server's
/// log, and its last lines to its error.
async fn run_setup_command(path: &Path, command: &str) -> Result<()> {
    // A file rather than a pipe: what the command leaves running can go on writing there.
    let output = tempfile::NamedTempFile::new().context("making a file for a command's output")?;
    let writer = output
        .reopen()
        .context("opening the file for a command's output")?;
    let status = tokio::process::Command::new("sh")
        .arg("-c")
        .arg(command)
        .current_dir(path)
        .stdin(std::process::Stdio::null())
        .stdout(writer.try_clone().context("sharing a command's output")?)
        .stderr(writer)
        .status()
        .await
        .with_context(|| format!("running `{command}`"))?;
    let printed = tokio::task::spawn_blocking(move || log_output(output.as_file()))
        .await
        .context("reading a command's output")?
        .with_context(|| format!("reading what `{command}` printed"))
        .log_err()
        .unwrap_or_default();
    let printed = last_lines(&printed);
    anyhow::ensure!(
        status.success(),
        "`{command}` failed after cloning{}{printed}",
        if printed.is_empty() { "" } else { ":\n" }
    );
    Ok(())
}

/// Passes a command's output on to the server's log, and returns its end.
fn log_output(mut output: &std::fs::File) -> std::io::Result<String> {
    let length = output.metadata()?.len();
    std::io::copy(&mut output.take(length), &mut std::io::stderr())?;
    output.seek(SeekFrom::Start(length.saturating_sub(FAILED_COMMAND_BYTES)))?;
    let mut end = Vec::new();
    output.take(FAILED_COMMAND_BYTES).read_to_end(&mut end)?;
    Ok(String::from_utf8_lossy(&end).into_owned())
}

fn last_lines(printed: &str) -> String {
    let lines: Vec<&str> = printed.trim().lines().collect();
    lines[lines.len().saturating_sub(FAILED_COMMAND_LINES)..].join("\n")
}

/// The paths under `root` matching a glob such as `apps/*/dist`, one component at a time so
/// only matching folders are read.
pub(super) fn expand_pattern(root: &Path, pattern: &str) -> Result<Vec<PathBuf>> {
    let mut matches = vec![root.to_path_buf()];
    let components: Vec<&str> = pattern
        .split('/')
        .filter(|component| !component.is_empty())
        .collect();
    for (index, &component) in components.iter().enumerate() {
        anyhow::ensure!(
            component != ".." && component != "**",
            "unsupported .cow.json pattern `{pattern}`"
        );
        let has_wildcard = component.contains(['*', '?', '[', '{']);
        let matcher = globset::Glob::new(component)
            .with_context(|| format!("reading the pattern `{pattern}`"))?
            .compile_matcher();
        let mut next = Vec::new();
        for folder in matches {
            if !has_wildcard {
                let candidate = folder.join(component);
                if candidate.symlink_metadata().is_ok() {
                    next.push(candidate);
                }
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries.flatten() {
                if matcher.is_match(entry.file_name()) {
                    next.push(entry.path());
                }
            }
        }
        matches = next;
        // A link to a folder isn't gone through: it can point out of the clone, at the
        // project's own files among others. The last component's links are removed as links.
        if index + 1 < components.len() {
            matches.retain(|path| {
                path.symlink_metadata()
                    .is_ok_and(|metadata| metadata.is_dir())
            });
        }
    }
    matches.retain(|path| path != root);
    Ok(matches)
}

/// A clone is only copy-on-write within one volume, so the data directory must share the
/// project's.
#[cfg(target_os = "macos")]
pub(super) async fn pasture_support(repo: &Path, data_dir: &Path) -> PastureSupport {
    let (repo, data_dir) = (repo.to_path_buf(), data_dir.to_path_buf());
    let check = tokio::task::spawn_blocking(move || -> Result<PastureSupport> {
        std::fs::create_dir_all(&data_dir)?;
        use std::os::unix::fs::MetadataExt as _;

        let file_system = file_system_name(&repo)?;
        if file_system != "apfs" {
            return Ok(PastureSupport::Unsupported(format!(
                "Pastures need APFS; this project is on {file_system}."
            )));
        }
        if std::fs::metadata(&repo)?.dev() != std::fs::metadata(&data_dir)?.dev() {
            return Ok(PastureSupport::Unsupported(
                "Pastures need the project on the same volume as agentZ's data.".into(),
            ));
        }
        Ok(PastureSupport::CopyOnWrite)
    })
    .await;
    match check {
        Ok(Ok(support)) => support,
        Ok(Err(error)) => PastureSupport::Unsupported(format!("{error:#}")),
        Err(error) => PastureSupport::Unsupported(error.to_string()),
    }
}

/// Block clones within one ReFS volume (a Dev Drive), else a full copy ([`windows_copy`]).
#[cfg(windows)]
pub(super) async fn pasture_support(repo: &Path, data_dir: &Path) -> PastureSupport {
    let (repo, data_dir) = (repo.to_path_buf(), data_dir.to_path_buf());
    let check = tokio::task::spawn_blocking(move || -> Result<PastureSupport> {
        std::fs::create_dir_all(&data_dir)?;
        Ok(if windows_copy::can_block_clone(&repo, &data_dir)? {
            PastureSupport::CopyOnWrite
        } else {
            PastureSupport::FullCopy
        })
    })
    .await;
    match check {
        Ok(Ok(support)) => support,
        Ok(Err(error)) => PastureSupport::Unsupported(format!("{error:#}")),
        Err(error) => PastureSupport::Unsupported(error.to_string()),
    }
}

/// Reflinks only work within one file system; elsewhere cow copies in full.
#[cfg(target_os = "linux")]
#[allow(
    clippy::disallowed_methods,
    reason = "the probe's copy runs on a blocking thread"
)]
pub(super) async fn pasture_support(repo: &Path, data_dir: &Path) -> PastureSupport {
    use std::os::unix::fs::MetadataExt as _;

    let (repo, data_dir) = (repo.to_path_buf(), data_dir.to_path_buf());
    let check = tokio::task::spawn_blocking(move || -> Result<PastureSupport> {
        std::fs::create_dir_all(&data_dir)?;
        if std::fs::metadata(&repo)?.dev() != std::fs::metadata(&data_dir)?.dev() {
            return Ok(PastureSupport::FullCopy);
        }
        let probe = data_dir.join(format!(".reflink-probe-{}", short_id()));
        std::fs::write(&probe, b"agentZ")?;
        let copy = probe.with_extension("copy");
        let reflinked = std::process::Command::new("cp")
            .arg("--reflink=always")
            .arg(&probe)
            .arg(&copy)
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        std::fs::remove_file(&probe).ok();
        std::fs::remove_file(&copy).ok();
        Ok(if reflinked {
            PastureSupport::CopyOnWrite
        } else {
            PastureSupport::FullCopy
        })
    })
    .await;
    match check {
        Ok(Ok(support)) => support,
        Ok(Err(error)) => PastureSupport::Unsupported(format!("{error:#}")),
        Err(error) => PastureSupport::Unsupported(error.to_string()),
    }
}

/// The file system's type, from `statfs(2)`.
#[cfg(target_os = "macos")]
fn file_system_name(path: &Path) -> Result<String> {
    use std::ffi::{CStr, CString};
    use std::os::unix::ffi::OsStrExt as _;

    let path_c = CString::new(path.as_os_str().as_bytes()).context("path")?;
    // SAFETY: `statfs` fills the zeroed struct, which is plain data, for a valid path.
    let mut stats: libc::statfs = unsafe { std::mem::zeroed() };
    let result = unsafe { libc::statfs(path_c.as_ptr(), &mut stats) };
    if result != 0 {
        return Err(anyhow!(
            "reading {}'s file system: {}",
            path.display(),
            std::io::Error::last_os_error()
        ));
    }
    // SAFETY: `f_fstypename` is NUL-terminated by `statfs`.
    let name = unsafe { CStr::from_ptr(stats.f_fstypename.as_ptr()) };
    Ok(name.to_string_lossy().into_owned())
}
