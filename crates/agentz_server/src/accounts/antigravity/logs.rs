//! Prunes the logs the Antigravity CLI leaves: `agy` writes a new one for every run in
//! `.gemini/antigravity-cli/log` and never deletes any, so an account's folders gathered
//! hundreds. Only logs go, never the login or anything else in the profile.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use anyhow::Context as _;
use regex::Regex;
use util::ResultExt as _;

use super::{CLI_PROFILE, GEMINI_FOLDER};

/// `agy usage`'s log, which `cli.log` beside the folder links to while it's the newest.
static CLI_LOG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^cli-[0-9]{8}_[0-9]{6}\.log$").expect("valid log pattern"));
/// `agy acp`'s (`acp-server-…`, `acp-login-…`), named for the process that writes it.
#[cfg(unix)]
static PROCESS_LOG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[a-z]+(?:-[a-z]+)*-[0-9]{8}_[0-9]{6}-([0-9]+)\.log$").expect("valid log pattern")
});

/// The usage homes an `agy usage` runs in, with how many run there.
static USAGE_RUNS: LazyLock<Mutex<HashMap<PathBuf, usize>>> = LazyLock::new(Mutex::default);

fn log_folder(home: &Path) -> PathBuf {
    home.join(GEMINI_FOLDER).join(CLI_PROFILE)
}

/// An `agy usage` run in a usage home, from just before it starts until it's dropped.
pub(super) struct UsageRun {
    home: PathBuf,
}

impl UsageRun {
    /// Notes a run in `home`, first deleting every `cli-*.log` there but the one `cli.log`
    /// links to (OpenUsage's `pruneLogs`) unless another run is there: that one may be about
    /// to link `cli.log` to a log this would delete.
    pub(super) fn start(home: &Path) -> Self {
        let mut runs = USAGE_RUNS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let count = runs.entry(home.to_path_buf()).or_default();
        if *count == 0 {
            prune_cli_logs(&log_folder(home));
        }
        *count += 1;
        UsageRun {
            home: home.to_path_buf(),
        }
    }
}

impl Drop for UsageRun {
    fn drop(&mut self) {
        let mut runs = USAGE_RUNS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(count) = runs.get_mut(&self.home) {
            *count -= 1;
            if *count == 0 {
                runs.remove(&self.home);
            }
        }
    }
}

fn prune_cli_logs(folder: &Path) {
    let current = std::fs::read_link(folder.join("cli.log")).ok();
    remove_logs(&folder.join("log"), |name| {
        CLI_LOG.is_match(name) && current.as_deref() != Some(Path::new("log").join(name).as_path())
    });
}

/// Deletes the logs of the `agy acp` runs that have ended in the account's `home`, as the
/// server is about to start another there. A run's log is named for its process, so one still
/// running keeps its log (a process that reused an ended one's number keeps it too).
#[cfg(unix)]
pub fn prune_agent_logs(home: &Path) {
    remove_logs(&log_folder(home).join("log"), |name| {
        PROCESS_LOG
            .captures(name)
            .and_then(|captures| captures[1].parse::<i32>().ok())
            .is_some_and(|pid| !running(pid))
    });
}

/// Windows names no process to tell whether it runs, so nothing there is deleted.
#[cfg(not(unix))]
pub fn prune_agent_logs(_home: &Path) {}

#[cfg(unix)]
fn running(pid: i32) -> bool {
    // Any answer but "no such process" (one of another user's, say) keeps its log.
    pid > 0
        && nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None)
            != Err(nix::errno::Errno::ESRCH)
}

fn remove_logs(folder: &Path, remove: impl Fn(&str) -> bool) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        // A link or folder by a log's name isn't the CLI's.
        if remove(name) && entry.file_type().is_ok_and(|kind| kind.is_file()) {
            let path = entry.path();
            std::fs::remove_file(&path)
                .with_context(|| format!("removing {}", path.display()))
                .log_err();
        }
    }
}
