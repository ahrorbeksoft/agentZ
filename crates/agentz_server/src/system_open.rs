//! A machine's files for the web app (`BrowserFilesRequest::{ReadFile, OpenWithSystem,
//! Reveal}`): read to show in the browser, or, for a browser on this machine, opened by the
//! system as the desktop app opens them, as t3code's server does (`externalLauncher.ts`:
//! `open` and `open -R` on macOS, `xdg-open` on Linux, Explorer on Windows).

use std::path::Path;
use std::process::{Command, Stdio};

use agentz_protocol::browser_files::MAX_READ_FILE_SIZE;
use anyhow::{Context as _, Result, bail, ensure};
use util::ResultExt as _;

/// The file's name and bytes.
pub fn read(path: &Path) -> Result<(String, Vec<u8>)> {
    let metadata =
        std::fs::metadata(path).with_context(|| format!("reading {}", path.display()))?;
    ensure!(metadata.is_file(), "{} isn't a file", path.display());
    ensure!(
        metadata.len() <= MAX_READ_FILE_SIZE,
        "{} is larger than {} MB",
        path.display(),
        MAX_READ_FILE_SIZE >> 20
    );
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    Ok((name, bytes))
}

/// Opens the file or folder with its default app.
pub fn open(path: &Path) -> Result<()> {
    ensure_exists(path)?;
    let mut command = if cfg!(target_os = "macos") {
        Command::new("/usr/bin/open")
    } else if cfg!(windows) {
        let mut command = Command::new("explorer");
        command.arg(path);
        return spawn(command);
    } else {
        Command::new("xdg-open")
    };
    command.arg(path);
    spawn(command)
}

/// Shows the file or folder in the file manager: selected in its folder where the system can
/// (Finder, Explorer), else its folder opened.
pub fn reveal(path: &Path) -> Result<()> {
    ensure_exists(path)?;
    let command = if cfg!(target_os = "macos") {
        let mut command = Command::new("/usr/bin/open");
        command.arg("-R").arg(path);
        command
    } else if cfg!(windows) {
        let mut command = Command::new("explorer");
        command.arg(format!("/select,{}", path.display()));
        command
    } else {
        let folder = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        let mut command = Command::new("xdg-open");
        command.arg(folder);
        command
    };
    spawn(command)
}

fn ensure_exists(path: &Path) -> Result<()> {
    if !path.exists() {
        bail!("{} doesn't exist", path.display());
    }
    Ok(())
}

/// Starts it detached, as an editor is started, and reaps it once it ends.
#[allow(
    clippy::disallowed_methods,
    reason = "only forks the opener, which a thread then waits for"
)]
fn spawn(mut command: Command) -> Result<()> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let program = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .spawn()
        .with_context(|| format!("couldn't start {program}"))?;
    std::thread::spawn(move || {
        child.wait().log_err();
    });
    Ok(())
}
