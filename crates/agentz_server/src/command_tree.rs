//! Ending a command along with what it started: the group it leads on Unix, its process tree on
//! Windows.

use std::time::Duration;

/// How long a command told to end gets before it's killed.
#[cfg(unix)]
const END_WAIT: Duration = Duration::from_secs(3);
/// How long a killed command gets to exit.
const KILL_WAIT: Duration = Duration::from_secs(5);

/// Ends a command started as its group's leader (`process_group(0)` on Unix) and waits for it
/// to exit. On Unix it's asked first, so a package manager can clean up after itself.
pub(crate) async fn end(child: &mut tokio::process::Child) {
    let Some(pid) = child.id() else {
        return;
    };
    #[cfg(unix)]
    {
        signal_group(pid, libc::SIGTERM);
        let ends_at = tokio::time::Instant::now() + END_WAIT;
        tokio::time::timeout_at(ends_at, child.wait()).await.ok();
        // The shell is gone at once, and what it ran may still be ending.
        let mut is_left = signal_group(pid, 0);
        while is_left && tokio::time::Instant::now() < ends_at {
            tokio::time::sleep(Duration::from_millis(20)).await;
            is_left = signal_group(pid, 0);
        }
        // Once it's all gone, its id may be another group's.
        if is_left {
            signal_group(pid, libc::SIGKILL);
        }
    }
    #[cfg(windows)]
    kill(pid, None).await;
    if tokio::time::timeout(KILL_WAIT, child.wait()).await.is_err() {
        log::warn!("a stopped command (pid {pid}) hasn't exited");
    }
}

/// Kills the group a command leads when what waits for the command goes first, as the server
/// ends: nothing would use what it does any more.
#[cfg(unix)]
pub(crate) struct KillOnDrop(Option<u32>);

#[cfg(unix)]
impl KillOnDrop {
    pub(crate) fn new(child: &tokio::process::Child) -> Self {
        Self(child.id())
    }

    /// The command has ended. What it left running goes on.
    pub(crate) fn ended(mut self) {
        self.0 = None;
    }
}

#[cfg(unix)]
impl Drop for KillOnDrop {
    fn drop(&mut self) {
        if let Some(leader) = self.0 {
            signal_group(leader, libc::SIGKILL);
        }
    }
}

/// Signals the group a command leads. Whether there was any of it left.
#[cfg(unix)]
pub(crate) fn signal_group(leader: u32, signal: libc::c_int) -> bool {
    // SAFETY: only sends a signal, to the group the command leads.
    unsafe { libc::kill(-(leader as libc::pid_t), signal) == 0 }
}

/// Stops a command and what it started through its job object; taskkill is only the
/// fallback when the process wasn't assigned to one as it spawned.
#[cfg(windows)]
pub(crate) async fn kill(pid: u32, job: Option<&util::process::JobObject>) {
    if let Some(job) = job {
        match job.terminate() {
            Ok(()) => return,
            Err(error) => {
                log::warn!("failed to stop the command's job (pid {pid}): {error:#}")
            }
        }
    }
    match child_process::output(
        tokio::process::Command::new("taskkill")
            .arg("/PID")
            .arg(pid.to_string())
            .args(["/T", "/F"]),
    )
    .await
    {
        Ok(output) if output.status.success() => {}
        Ok(output) => log::warn!(
            "failed to stop the command (pid {pid}): {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ),
        Err(error) => log::warn!("failed to stop the command (pid {pid}): {error}"),
    }
}
