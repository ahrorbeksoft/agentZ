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
use crate::git::{NO_HOOKS, git};

/// Never cloned into pastures (cow): build output the pasture rebuilds itself, whose clone would
/// go stale as soon as the project rebuilt. Clean Build Output deletes them (cow's `clean`).
const BUILD_ARTIFACT_DIRS: &[&str] = &["target", ".build", "DerivedData", ".turbo"];
/// Runtime files a cloned project would otherwise appear to have open (cow).
const RUNTIME_FILE_EXTENSIONS: &[&str] = &["pid", "sock", "socket"];
/// Paths given to one command at a time, well within the system's argument limit.
const PATHS_PER_COMMAND: usize = 200;
/// How much of what a failed command printed is shown.
const ERROR_LINES: usize = 10;

pub(super) async fn create_pasture(
    repo: &Path,
    path: &Path,
    branch: &str,
    base: &str,
    report: ReportCommands<'_>,
) -> Result<()> {
    let post_clone = PostClone::read(repo, report).await?;
    copy_project(repo, path).await?;
    switch_copy(path, Switch::New(branch), base).await?;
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

/// How a pasture's copy goes to its base.
#[derive(Clone, Copy)]
pub(super) enum Switch<'a> {
    /// On a new branch.
    New(&'a str),
    /// On the branch, whether the copy has it or not.
    Reset(&'a str),
    /// On no branch.
    Detach,
}

/// Puts a pasture's copy at `base`. git carries the copy's uncommitted changes over when they
/// fit the base; the ones to files the base changes are left out, as are untracked files where
/// the base has files, so the switch goes through.
pub(super) async fn switch_copy(path: &Path, to: Switch<'_>, base: &str) -> Result<()> {
    let base = &super::qualify_branch(path, base).await;
    let Err(error) = try_switch(path, to, base).await else {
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
        // The user's `post-checkout` hook runs with the switch, not for this step to it.
        let mut args = Vec::from(NO_HOOKS);
        args.extend(["checkout", "-q", "HEAD", "--"]);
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
    try_switch(path, to, base).await
}

/// git runs the user's `post-checkout` hook once it has switched, and fails if that does.
async fn try_switch(path: &Path, to: Switch<'_>, base: &str) -> Result<()> {
    let mut args = vec!["checkout", "-q"];
    match to {
        Switch::New(branch) => args.extend(["--no-track", "-b", branch]),
        Switch::Reset(branch) => args.extend(["--no-track", "-B", branch]),
        Switch::Detach => args.push("--detach"),
    }
    args.push(base);
    let Err(error) = git(path, &args, &[]).await else {
        return Ok(());
    };
    if !has_switched(path, to, base).await {
        return Err(error);
    }
    log::warn!(
        "{} was switched, but not all went well: {error:#}",
        path.display()
    );
    Ok(())
}

async fn has_switched(path: &Path, to: Switch<'_>, base: &str) -> bool {
    let is_on_it = match to {
        Switch::New(branch) | Switch::Reset(branch) => super::current_branch(path)
            .await
            .is_ok_and(|current| current.as_deref() == Some(branch)),
        Switch::Detach => super::current_branch(path)
            .await
            .is_ok_and(|current| current.is_none()),
    };
    if !is_on_it {
        return false;
    }
    let commits = git(
        path,
        &["rev-parse", "HEAD", &format!("{base}^{{commit}}")],
        &[],
    )
    .await;
    commits.is_ok_and(|commits| {
        let mut commits = commits.lines();
        commits.next() == commits.next()
    })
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

/// A copy of everything at the top but the build output, its blocks shared where the file
/// system can (btrfs, xfs) and copied where it can't (cow on Linux).
#[cfg(target_os = "linux")]
fn clone_folder(source: &Path, destination: &Path) -> Result<()> {
    std::fs::create_dir(destination)
        .with_context(|| format!("creating {}", destination.display()))?;
    let mut entries = Vec::new();
    for entry in
        std::fs::read_dir(source).with_context(|| format!("reading {}", source.display()))?
    {
        let entry = entry?;
        if !is_build_output(&entry.file_name(), entry.file_type()?) {
            entries.push(entry.path());
        }
    }
    let mut options: &[&str] = &["--reflink=auto", "-RP"];
    for entries in entries.chunks(PATHS_PER_COMMAND) {
        let copied = copy_into(destination, options, entries);
        // A `cp` that doesn't know the option, as a minimal system's, copies nothing.
        if copied.is_err() && std::fs::read_dir(destination)?.next().is_none() {
            options = &["-RP"];
            copy_into(destination, options, entries)?;
        } else {
            copied?;
        }
    }
    let permissions = std::fs::metadata(source)?.permissions();
    std::fs::set_permissions(destination, permissions)?;
    Ok(())
}

#[cfg(target_os = "linux")]
#[allow(clippy::disallowed_methods, reason = "runs on a blocking thread")]
fn copy_into(destination: &Path, options: &[&str], entries: &[PathBuf]) -> Result<()> {
    let output = std::process::Command::new("cp")
        .args(options)
        .arg("--")
        .args(entries)
        .arg(destination)
        .stdin(std::process::Stdio::null())
        .output()
        .context("running cp")?;
    anyhow::ensure!(
        output.status.success(),
        "copying the project failed: {}",
        last_lines(&String::from_utf8_lossy(&output.stderr))
    );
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

/// At most how many bytes of a failed setup command's last lines its error says.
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
    // Files rather than pipes: what the command leaves running can go on writing there.
    let files = || {
        let file = tempfile::NamedTempFile::new()?;
        let writer = file.reopen()?;
        std::io::Result::Ok((file, writer))
    };
    let (output, output_writer) = files().context("making a file for a command's output")?;
    let (errors, errors_writer) = files().context("making a file for a command's errors")?;
    let status = shell(command)
        .current_dir(path)
        .stdin(std::process::Stdio::null())
        .stdout(output_writer)
        .stderr(errors_writer)
        .status()
        .await
        .with_context(|| format!("running `{command}`"))?;
    let (printed, errors) = tokio::task::spawn_blocking(move || {
        [output, errors].map(|file| log_output(file.as_file()).log_err().unwrap_or_default())
    })
    .await
    .context("reading a command's output")?
    .into();
    // The folder goes with the failure, so this is all there'll be to go by.
    let said = last_lines(if errors.trim().is_empty() {
        &printed
    } else {
        &errors
    });
    anyhow::ensure!(status.success(), "`{command}` failed after cloning: {said}");
    Ok(())
}

/// What runs a `.cow.json` command, which is written for `sh`.
#[cfg(not(windows))]
fn shell(command: &str) -> tokio::process::Command {
    let mut shell = tokio::process::Command::new("sh");
    shell.arg("-c").arg(command);
    shell
}

/// What runs a `.cow.json` command, which is written for `sh`: Git Bash, or the command prompt
/// without it.
#[cfg(windows)]
fn shell(command: &str) -> tokio::process::Command {
    let mut shell = match crate::server::terminal_shells::git_bash() {
        Some(bash) => {
            let mut shell = tokio::process::Command::new(bash);
            shell.arg("-c").arg(command);
            shell
        }
        None => {
            let mut shell = tokio::process::Command::new("cmd.exe");
            // `cmd` reads the rest of its line as it's written.
            shell.arg("/C").raw_arg(command);
            shell
        }
    };
    child_process::without_window(&mut shell);
    shell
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
    lines[lines.len().saturating_sub(ERROR_LINES)..].join("\n")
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
