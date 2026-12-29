//! The agent's process as a thread holds it, and stopping it with all it started: once, and not
//! after it exited or went to another server.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The agent's process id, and whether stopping the thread stops it.
#[derive(Clone)]
pub(crate) struct AgentProcess {
    pub(crate) pid: u32,
    pub(crate) armed: Arc<AtomicBool>,
    /// What it and all it starts carry in their environment ([`crate::left_running`]). None for one
    /// that an older server started.
    #[cfg(unix)]
    pub(crate) mark: Option<String>,
    /// Keeps the job object alive for as long as the process can be stopped through it.
    #[cfg(windows)]
    pub(crate) job: Option<Arc<util::process::JobObject>>,
}

/// Kills the agent when dropped, unless disarmed: once it exited (its id may be reused) or
/// was handed to another server.
pub(crate) struct ProcessGuard(pub(crate) AgentProcess);

impl ProcessGuard {
    /// The agent exited by itself: its id may be reused now, so there's only what it left
    /// running to end.
    pub(crate) fn exited(&self) {
        if self.0.armed.swap(false, Ordering::SeqCst) {
            #[cfg(unix)]
            self.0.end_left_running();
        }
    }
}

impl Drop for ProcessGuard {
    fn drop(&mut self) {
        if self.0.armed.swap(false, Ordering::SeqCst) {
            kill(&self.0);
            #[cfg(unix)]
            self.0.end_left_running();
        }
    }
}

/// Kills the agent with what it started (Zed's `util::process::Child::kill`): agents start
/// tools and MCP servers.
#[cfg(unix)]
fn kill(process: &AgentProcess) {
    let Ok(pid) = libc::pid_t::try_from(process.pid) else {
        return;
    };
    // SAFETY: only sends a signal to the agent's process group, which it leads.
    if unsafe { libc::killpg(pid, libc::SIGKILL) } == 0 {
        return;
    }
    let error = std::io::Error::last_os_error();
    // It's gone already. macOS says EPERM of a group with only an ended process left in it.
    let is_gone = error.raw_os_error() == Some(libc::ESRCH)
        || (cfg!(target_os = "macos") && error.raw_os_error() == Some(libc::EPERM));
    if !is_gone {
        log::warn!("failed to stop the agent (pid {pid}): {error}");
    }
}

/// Stops the agent's process tree through its job object; taskkill is only the fallback
/// when the process couldn't be assigned to one as it spawned.
#[cfg(windows)]
fn kill(process: &AgentProcess) {
    if let Some(job) = &process.job {
        match job.terminate() {
            Ok(()) => return,
            Err(error) => {
                log::warn!(
                    "failed to stop the agent's job (pid {}): {error:#}",
                    process.pid
                )
            }
        }
    }
    let pid = process.pid;
    match run_taskkill(pid) {
        Ok(output) if output.status.success() => {}
        Ok(output) => log::warn!(
            "failed to stop the agent (pid {pid}): {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ),
        Err(error) => log::warn!("failed to stop the agent (pid {pid}): {error}"),
    }
}

/// The fallback runs in a drop, where there is no async runtime to wait on; it is reachable
/// only when job-object assignment already failed.
#[cfg(windows)]
#[allow(
    clippy::disallowed_methods,
    reason = "a drop can't await a child process"
)]
fn run_taskkill(pid: u32) -> std::io::Result<std::process::Output> {
    std::process::Command::new("taskkill")
        .arg("/PID")
        .arg(pid.to_string())
        .args(["/T", "/F"])
        .output()
}
