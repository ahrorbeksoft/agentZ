//! Putting a new server binary where the running one is (round topic 8 A in
//! `design/windows/`): Windows can't overwrite or delete a running `.exe`, only rename it, so
//! the binary there is renamed aside first (`.agentz-server.previous` beside it), then the new
//! one renamed in. The copy aside is what a restart puts back when the new server doesn't
//! start ([`put_back`]), and the next server to start deletes it ([`remove_when_unused`]),
//! retrying while the old server still runs from it. On Unix the renames are harmless: a
//! running binary keeps its file however it's renamed.
//!
//! Windows also keeps a binary that just exited locked for a moment (and an antivirus can,
//! while it scans), so nothing is replaced in place: putting back renames the binary that
//! failed aside too (`.agentz-server.failed`, deleted as the one before is), each rename tried again for a while.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, Result};

/// How long a server that just started keeps trying to delete the binary before it: on
/// Windows the server it replaced runs from it until it exits.
const REMOVE_ATTEMPTS: u32 = 120;
const REMOVE_RETRY: Duration = Duration::from_millis(500);
/// How long putting the binary before back keeps trying, while Windows still holds the one
/// that failed.
const PUT_BACK_ATTEMPTS: u32 = 80;
const PUT_BACK_RETRY: Duration = Duration::from_millis(250);

/// Where the binary at `executable` goes aside: `.agentz-server.previous` (or
/// `.agentz-server.exe.previous`) beside it.
pub fn previous_path(executable: &Path) -> PathBuf {
    aside_path(executable, "previous")
}

fn aside_path(executable: &Path, suffix: &str) -> PathBuf {
    let name = executable
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "agentz-server".to_string());
    executable.with_file_name(format!(".{name}.{suffix}"))
}

/// Where a binary that failed to start goes aside as the one before is put back.
fn failed_path(executable: &Path) -> PathBuf {
    aside_path(executable, "failed")
}

/// Renames `staged` over `executable`, the binary there renamed aside first. When the last
/// rename fails, the binary aside is put back.
pub fn install(staged: &Path, executable: &Path) -> Result<()> {
    let previous = previous_path(executable);
    let set_aside = match std::fs::rename(executable, &previous) {
        Ok(()) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => {
            return Err(error).with_context(|| {
                format!(
                    "moving {} aside to {}",
                    executable.display(),
                    previous.display()
                )
            });
        }
    };
    if let Err(error) = std::fs::rename(staged, executable) {
        if set_aside {
            std::fs::rename(&previous, executable)
                .with_context(|| format!("putting {} back", executable.display()))
                .map_err(|put_back| log::error!("{put_back:#}"))
                .ok();
        }
        return Err(error).with_context(|| format!("installing {}", executable.display()));
    }
    Ok(())
}

/// Puts the binary set aside by [`install`] back at `executable`, over the one there. `false`
/// when there's none to put back.
pub fn put_back(executable: &Path) -> Result<bool> {
    let previous = previous_path(executable);
    if !previous.exists() {
        return Ok(false);
    }
    // Renamed aside rather than replaced: Windows lets a binary that's still mapped be
    // renamed, not overwritten.
    let failed = failed_path(executable);
    retrying(|| match std::fs::remove_file(&failed) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => match std::fs::rename(executable, &failed) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            result => result,
        },
    })
    .with_context(|| {
        format!(
            "moving {} aside to {}",
            executable.display(),
            failed.display()
        )
    })?;
    retrying(|| std::fs::rename(&previous, executable)).with_context(|| {
        format!(
            "putting {} back at {}",
            previous.display(),
            executable.display()
        )
    })?;
    remove_when_unused_at(failed);
    Ok(true)
}

/// Runs `attempt` until it succeeds or [`PUT_BACK_ATTEMPTS`] have failed.
fn retrying(mut attempt: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    let mut tries = 1;
    loop {
        match attempt() {
            Err(error) if tries < PUT_BACK_ATTEMPTS => {
                if tries == 1 {
                    log::info!("trying again while the file is in use: {error}");
                }
                tries += 1;
                std::thread::sleep(PUT_BACK_RETRY);
            }
            result => return result,
        }
    }
}

/// Deletes the binary set aside before `executable` replaced it, once nothing runs from it:
/// on a thread of its own, trying again while the server before still runs from it (Windows).
pub fn remove_when_unused(executable: PathBuf) {
    remove_when_unused_at(failed_path(&executable));
    remove_when_unused_at(previous_path(&executable));
}

/// Deletes `previous` on a thread of its own, trying again while a process runs from it.
fn remove_when_unused_at(previous: PathBuf) {
    if !previous.exists() {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("remove-previous-binary".into())
        .spawn(move || {
            for attempt in 1..=REMOVE_ATTEMPTS {
                match std::fs::remove_file(&previous) {
                    Ok(()) => {
                        log::info!("removed the binary before, {}", previous.display());
                        return;
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
                    Err(error) if attempt == REMOVE_ATTEMPTS => {
                        log::warn!("couldn't remove {}: {error}", previous.display());
                    }
                    Err(_) => std::thread::sleep(REMOVE_RETRY),
                }
            }
        });
    if let Err(error) = spawned {
        log::warn!("couldn't remove the binary before: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_with_the_binary_before_aside_and_puts_it_back() {
        let directory = tempfile::tempdir().expect("temp dir");
        let executable = directory.path().join("agentz-server");
        let staged = directory.path().join(".agentz-server-new");
        std::fs::write(&executable, "old").expect("writes");
        std::fs::write(&staged, "new").expect("writes");

        install(&staged, &executable).expect("installs");
        assert_eq!(std::fs::read_to_string(&executable).expect("reads"), "new");
        let previous = previous_path(&executable);
        assert_eq!(previous, directory.path().join(".agentz-server.previous"));
        assert_eq!(std::fs::read_to_string(&previous).expect("reads"), "old");
        assert!(!staged.exists());

        assert!(put_back(&executable).expect("puts back"));
        assert_eq!(std::fs::read_to_string(&executable).expect("reads"), "old");
        assert!(!previous.exists());
        let failed = failed_path(&executable);
        assert_eq!(failed, directory.path().join(".agentz-server.failed"));
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while failed.exists() {
            assert!(std::time::Instant::now() < deadline, "not removed");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!put_back(&executable).expect("nothing to put back"));
    }

    #[test]
    fn a_failed_install_keeps_the_binary_before() {
        let directory = tempfile::tempdir().expect("temp dir");
        let executable = directory.path().join("agentz-server");
        std::fs::write(&executable, "old").expect("writes");

        let missing = directory.path().join("missing");
        install(&missing, &executable).expect_err("nothing to install");
        assert_eq!(std::fs::read_to_string(&executable).expect("reads"), "old");
        assert!(!previous_path(&executable).exists());
    }

    #[test]
    fn the_next_start_removes_the_binary_before() {
        let directory = tempfile::tempdir().expect("temp dir");
        let executable = directory.path().join("agentz-server.exe");
        let previous = previous_path(&executable);
        assert_eq!(
            previous,
            directory.path().join(".agentz-server.exe.previous")
        );
        std::fs::write(&previous, "old").expect("writes");

        remove_when_unused(executable);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while previous.exists() {
            assert!(std::time::Instant::now() < deadline, "not removed");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
