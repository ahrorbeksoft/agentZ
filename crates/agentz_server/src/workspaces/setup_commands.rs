//! A project's own setup commands: its `.cow.json`'s `post_clone` (cow), run in each new pasture
//! once it's copied, told of as they go and ended by the user's Stop.

use std::future;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::Deserialize;
use tokio::sync::watch;
use util::ResultExt as _;

use super::remove_folder;
use crate::command_tree;

/// How much of what a failed command printed is shown.
const ERROR_LINES: usize = 10;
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

/// The project's setup commands as they run: each is told of, and Stop ends them.
pub(crate) struct SetupCommands {
    report: Box<dyn Fn(CommandProgress) + Send + Sync>,
    stop: watch::Receiver<bool>,
}

impl SetupCommands {
    /// They're ended while `stop` holds true.
    pub(crate) fn new(
        report: impl Fn(CommandProgress) + Send + Sync + 'static,
        stop: watch::Receiver<bool>,
    ) -> Self {
        Self {
            report: Box::new(report),
            stop,
        }
    }

    /// Commands nobody watches or stops.
    pub(crate) fn unwatched() -> Self {
        Self::new(|_| (), watch::channel(false).1)
    }

    fn is_stopped(&self) -> bool {
        *self.stop.borrow()
    }

    async fn stopped(&self) {
        if self.stop.clone().wait_for(|stop| *stop).await.is_err() {
            // Nobody is left to stop them.
            future::pending().await
        }
    }
}

/// The user stopped the setup, so its command was ended, or the next one not started.
#[derive(Debug)]
pub(crate) struct CommandsStopped;

impl std::fmt::Display for CommandsStopped {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("the setup commands were stopped")
    }
}

impl std::error::Error for CommandsStopped {}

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
    pub(super) async fn read(repo: &Path, commands: &SetupCommands) -> Result<Self> {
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
        (commands.report)(CommandProgress::Listed(post_clone.run.clone()));
        Ok(post_clone)
    }

    pub(super) async fn apply(&self, path: &Path, commands: &SetupCommands) -> Result<()> {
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
            if commands.is_stopped() {
                return Err(CommandsStopped.into());
            }
            (commands.report)(CommandProgress::Started(index));
            run_setup_command(path, command, commands).await?;
        }
        Ok(())
    }
}

/// Runs one of the project's setup commands in its pasture. What it prints goes to the server's
/// log, and its last lines to its error.
async fn run_setup_command(path: &Path, command: &str, commands: &SetupCommands) -> Result<()> {
    // Files rather than pipes: what the command leaves running can go on writing there.
    let files = || {
        let file = tempfile::NamedTempFile::new()?;
        let writer = file.reopen()?;
        std::io::Result::Ok((file, writer))
    };
    let (output, output_writer) = files().context("making a file for a command's output")?;
    let (errors, errors_writer) = files().context("making a file for a command's errors")?;
    let mut process = shell(command);
    // Its own group, so stopping it stops what it started.
    #[cfg(unix)]
    process.process_group(0);
    let mut child = process
        .current_dir(path)
        .stdin(std::process::Stdio::null())
        .stdout(output_writer)
        .stderr(errors_writer)
        .spawn()
        .with_context(|| format!("running `{command}`"))?;
    #[cfg(unix)]
    let guard = command_tree::KillOnDrop::new(&child);
    let exited = tokio::select! {
        biased;
        status = child.wait() => Some(status.with_context(|| format!("running `{command}`"))?),
        () = commands.stopped() => None,
    };
    if exited.is_none() {
        command_tree::end(&mut child).await;
    }
    #[cfg(unix)]
    guard.ended();
    let Some(status) = exited else {
        return Err(CommandsStopped.into());
    };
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

pub(super) fn last_lines(printed: &str) -> String {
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

#[cfg(all(test, unix))]
mod tests {
    use std::time::Duration;

    use super::*;

    /// The server ends without waiting for a setup, whose command would go on in a copy nothing
    /// uses any more.
    #[tokio::test]
    async fn a_command_goes_with_what_waits_for_it() {
        let folder = tempfile::tempdir().expect("temp dir");
        let noted = folder.path().join("child");
        let command =
            "trap '' TERM; (while :; do sleep 0.05; done) & echo $! > new; mv new child; wait";
        let commands = SetupCommands::unwatched();
        let mut running = Box::pin(run_setup_command(folder.path(), command, &commands));
        let started = async {
            while !noted.exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::select! {
            _ = &mut running => panic!("the command ended"),
            () = started => {}
        }
        let child = std::fs::read_to_string(&noted).expect("the child");
        let child: libc::pid_t = child.trim().parse().expect("a process id");
        // SAFETY: signal 0 only asks whether the process is there.
        let is_running = || unsafe { libc::kill(child, 0) } == 0;
        assert!(is_running());
        drop(running);
        tokio::time::timeout(Duration::from_secs(10), async {
            while is_running() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("it's killed");
    }
}
