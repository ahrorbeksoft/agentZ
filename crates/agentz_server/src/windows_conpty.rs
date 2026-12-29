//! Microsoft's ConPTY, embedded so every `agentz-server.exe` carries the terminal runtime
//! decision 11 B picked. alacritty looks for `conpty.dll` and `OpenConsole.exe` beside the
//! executable before falling back to Windows' own pseudoconsole API.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

const SYSTEM_CONPTY: &str = "system";
pub(crate) const CONPTY_ENV_VAR: &str = "AGENTZ_WINDOWS_CONPTY";

const CONPTY_DLL: &[u8] = include_bytes!("../resources/windows/conpty.dll");
const OPEN_CONSOLE: &[u8] = include_bytes!("../resources/windows/OpenConsole.exe");
const LICENSE: &[u8] =
    include_bytes!("../resources/windows/Microsoft.Windows.Console.ConPTY-LICENSE.txt");
const LICENSE_FILE: &str = "Microsoft.Windows.Console.ConPTY-LICENSE.txt";
const RUNTIME_FILES: &[(&str, &[u8])] = &[
    ("conpty.dll", CONPTY_DLL),
    ("OpenConsole.exe", OPEN_CONSOLE),
];

/// What [`install`] leaves beside this executable, for uninstalling the server.
pub(crate) fn runtime_file_names() -> impl Iterator<Item = &'static str> {
    RUNTIME_FILES
        .iter()
        .map(|(name, _)| *name)
        .chain([LICENSE_FILE])
}

/// Writes the bundled runtime beside this executable when it is missing or different. Failure
/// only means alacritty uses Windows' own pseudoconsole API, so it is logged rather than fatal.
pub(crate) fn install() {
    let directory = match std::env::current_exe()
        .context("finding this executable")
        .and_then(|executable| {
            executable
                .parent()
                .map(Path::to_path_buf)
                .context("this executable has no directory")
        }) {
        Ok(directory) => directory,
        Err(error) => {
            log::error!("installing the bundled ConPTY runtime: {error:#}");
            return;
        }
    };
    let system = std::env::var(CONPTY_ENV_VAR)
        .is_ok_and(|choice| choice.eq_ignore_ascii_case(SYSTEM_CONPTY));
    let result = if system {
        disable_files(&directory)
    } else {
        write_files(&directory)
    };
    if let Err(error) = result {
        log::error!("installing the bundled ConPTY runtime: {error:#}");
    } else if system {
        log::info!("using Windows' pseudoconsole API because {CONPTY_ENV_VAR}=system");
    }
}

fn write_files(directory: &Path) -> Result<()> {
    for (name, bytes) in RUNTIME_FILES {
        let path = directory.join(name);
        if !path.exists() {
            let disabled = disabled_path(&path);
            if disabled.exists() && std::fs::read(&disabled).ok().as_deref() == Some(*bytes) {
                std::fs::rename(&disabled, &path).with_context(|| {
                    format!("restoring {} to {}", disabled.display(), path.display())
                })?;
                continue;
            }
        }
        write_unless_current(&path, bytes)?;
    }
    write_unless_current(&directory.join(LICENSE_FILE), LICENSE)
}

fn disable_files(directory: &Path) -> Result<()> {
    for (name, bytes) in RUNTIME_FILES {
        let path = directory.join(name);
        if std::fs::read(&path).ok().as_deref() != Some(*bytes) {
            continue;
        }
        let disabled = disabled_path(&path);
        if disabled.exists() && std::fs::read(&disabled).ok().as_deref() == Some(*bytes) {
            std::fs::remove_file(&path)
                .with_context(|| format!("removing the duplicate {}", path.display()))?;
            log::info!("removed the duplicate bundled {}", path.display());
        } else {
            std::fs::rename(&path, &disabled).with_context(|| {
                format!("moving {} aside as {}", path.display(), disabled.display())
            })?;
            log::info!("moved the bundled {} aside", path.display());
        }
    }
    Ok(())
}

fn write_unless_current(path: &Path, bytes: &[u8]) -> Result<()> {
    if std::fs::read(path).ok().as_deref() == Some(bytes) {
        return Ok(());
    }
    std::fs::write(path, bytes).with_context(|| format!("writing {}", path.display()))
}

fn disabled_path(path: &Path) -> PathBuf {
    let Some(file_name) = path.file_name() else {
        return path.to_path_buf();
    };
    let mut name = file_name.to_os_string();
    name.push(".agentz-disabled");
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_disables_the_runtime_and_a_normal_start_restores_it() {
        let directory = tempfile::tempdir().expect("a folder");
        write_files(directory.path()).expect("writes");
        assert!(directory.path().join("conpty.dll").is_file());
        disable_files(directory.path()).expect("disables");
        assert!(!directory.path().join("conpty.dll").exists());
        assert!(
            directory
                .path()
                .join("conpty.dll.agentz-disabled")
                .is_file()
        );
        write_files(directory.path()).expect("restores");
        assert_eq!(
            std::fs::read(directory.path().join("conpty.dll")).expect("conpty"),
            CONPTY_DLL
        );
        assert!(!directory.path().join("conpty.dll.agentz-disabled").exists());
    }
}
