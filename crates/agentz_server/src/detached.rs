//! Starting a program the user asked to open (an editor, the file manager), which then has
//! nothing to do with the server: it outlives it, and its output goes nowhere.
//!
//! With Keep running on Linux the server is in a systemd unit, which systemd empties as the
//! server stops, whatever a program's process group: an editor in it would go with its unsaved
//! work. There it's started in a scope of its own, by `systemd-run`.

use std::ffi::{OsStr, OsString};
use std::process::{Command, Stdio};

use anyhow::{Context as _, Result};
use util::ResultExt as _;

/// Starts `program`, and reaps it once it ends, so it doesn't stay a zombie.
pub(crate) fn start(program: &OsStr, arguments: Vec<OsString>) -> Result<()> {
    #[cfg(target_os = "linux")]
    if is_in_service() && is_installed(program) && start_in_scope(program, &arguments) {
        return Ok(());
    }
    spawn(program, &arguments, |_| {})
}

/// Starts the program and waits for it on a thread, which tells `ended` how it did.
#[allow(
    clippy::disallowed_methods,
    reason = "only forks the program, which a thread then waits for"
)]
fn spawn(
    program: &OsStr,
    arguments: &[OsString],
    ended: impl FnOnce(std::process::ExitStatus) + Send + 'static,
) -> Result<()> {
    let mut command = Command::new(program);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command
        .spawn()
        .with_context(|| format!("couldn't start {}", program.to_string_lossy()))?;
    std::thread::spawn(move || {
        if let Some(status) = child.wait().log_err() {
            ended(status);
        }
    });
    Ok(())
}

/// Whether there's a file to run, so that a program that isn't there is told as such.
#[cfg(target_os = "linux")]
fn is_installed(program: &OsStr) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        // An absolute path stays itself, whatever it's joined to.
        std::env::split_paths(&path).any(|folder| folder.join(program).is_file())
    })
}

/// Starts it outside the server's unit; false when there's no `systemd-run` to.
#[cfg(target_os = "linux")]
fn start_in_scope(program: &OsStr, arguments: &[OsString]) -> bool {
    /// `systemd-run` becomes the program once the scope is made. One that fails this soon is
    /// taken for one with no user manager to make it.
    const FAILED_TO_START: std::time::Duration = std::time::Duration::from_secs(2);

    let mut scoped: Vec<OsString> = ["--user", "--scope", "--quiet", "--collect", "--"]
        .map(OsString::from)
        .into();
    scoped.push(program.to_os_string());
    scoped.extend_from_slice(arguments);
    let (program, arguments) = (program.to_os_string(), arguments.to_vec());
    let asked = std::time::Instant::now();
    spawn(OsStr::new("systemd-run"), &scoped, move |status| {
        if !status.success() && asked.elapsed() < FAILED_TO_START {
            log::warn!(
                "{} ended at once in a scope of its own ({status}); starting it without one",
                program.to_string_lossy()
            );
            spawn(&program, &arguments, |_| {}).log_err();
        }
    })
    .log_err()
    .is_some()
}

/// Whether this process runs in the boot service's unit, by its control group. The variables
/// systemd sets for a unit wouldn't say: whatever it starts inherits them.
#[cfg(target_os = "linux")]
fn is_in_service() -> bool {
    std::fs::read_to_string("/proc/self/cgroup").is_ok_and(|groups| names_the_service(&groups))
}

#[cfg(target_os = "linux")]
fn names_the_service(groups: &str) -> bool {
    groups
        .split(['/', '\n'])
        .any(|group| group.starts_with(crate::service::UNIT) && group.ends_with(".service"))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn the_service_is_known_by_its_control_group() {
        let user = "0::/user.slice/user-1000.slice/user@1000.service/app.slice";
        assert!(names_the_service(&format!(
            "{user}/agentz-server.service\n"
        )));
        assert!(names_the_service(&format!(
            "{user}/agentz-server-tmp-az-1.service\n"
        )));
        assert!(!names_the_service(&format!("{user}/dev.zed.Zed.scope\n")));
        assert!(!names_the_service("0::/system.slice/ssh.service\n"));
    }

    #[test]
    fn a_program_is_started_and_one_that_isnt_there_is_said_so() {
        let folder = tempfile::tempdir().expect("a folder");
        let made = folder.path().join("made");
        start(OsStr::new("touch"), vec![made.clone().into()]).expect("started");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !made.exists() {
            assert!(std::time::Instant::now() < deadline, "it never ran");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(start(OsStr::new("no-such-program-here"), Vec::new()).is_err());
    }
}
