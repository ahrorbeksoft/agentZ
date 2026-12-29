//! A machine's files for the web app (`BrowserFilesRequest::{ReadFile, OpenWithSystem,
//! Reveal}`): read to show in the browser, or, for a browser on this machine, opened by the
//! system as the desktop app opens them, as t3code's server does (`externalLauncher.ts`:
//! `open` and `open -R` on macOS, `xdg-open` on Linux, Explorer on Windows).

use std::ffi::{OsStr, OsString};
use std::path::Path;

use agentz_protocol::browser_files::MAX_READ_FILE_SIZE;
use anyhow::{Context as _, Result, bail, ensure};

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
    let opener = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    crate::detached::start(OsStr::new(opener), vec![path.into()])
}

/// Shows the file or folder in the file manager: selected in its folder where the system can
/// (Finder, Explorer), else its folder opened.
pub fn reveal(path: &Path) -> Result<()> {
    ensure_exists(path)?;
    let (program, arguments) = if cfg!(target_os = "macos") {
        ("/usr/bin/open", vec!["-R".into(), path.into()])
    } else if cfg!(windows) {
        let mut select = OsString::from("/select,");
        select.push(path);
        ("explorer", vec![select])
    } else {
        let folder = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        ("xdg-open", vec![folder.into()])
    };
    crate::detached::start(OsStr::new(program), arguments)
}

fn ensure_exists(path: &Path) -> Result<()> {
    if !path.exists() {
        bail!("{} doesn't exist", path.display());
    }
    Ok(())
}
