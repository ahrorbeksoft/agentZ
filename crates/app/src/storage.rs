//! What the app keeps for itself (its settings, which threads were seen): files in the data
//! directory, or in a browser, the page's `localStorage`, by the same paths.

#[cfg(not(target_family = "wasm"))]
use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
#[cfg(target_family = "wasm")]
use util::ResultExt as _;

/// Whether others write these files too: a browser's tabs share one `localStorage`, while the
/// desktop app is one process. What's kept here is then read again before it's changed, or a
/// tab would write back the copy it started with over what another saved since.
pub const IS_SHARED: bool = cfg!(target_family = "wasm");

/// The file's bytes, `None` when there's none yet.
pub fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    #[cfg(not(target_family = "wasm"))]
    return match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    };
    #[cfg(target_family = "wasm")]
    crate::web_storage::get(&key(path))
        .map(|text| text.map(String::into_bytes))
        .with_context(|| format!("reading {}", path.display()))
}

/// Replaces the file, whole or not at all.
pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    #[cfg(not(target_family = "wasm"))]
    {
        let temporary = prepare_to_replace(path)?;
        projects::write_durably(path, &temporary, |file| file.write_all(bytes))
    }
    #[cfg(target_family = "wasm")]
    {
        let text = std::str::from_utf8(bytes).context("storing text")?;
        crate::web_storage::set(&key(path), text)
            .with_context(|| format!("writing {}", path.display()))
    }
}

/// Replaces the file as [`write`] does, without waiting for the disk: quick enough for the UI
/// thread, and safe from anything but a power loss, for what's small or can be fetched again.
pub fn write_quickly(path: &Path, bytes: &[u8]) -> Result<()> {
    #[cfg(not(target_family = "wasm"))]
    {
        let temporary = prepare_to_replace(path)?;
        projects::replace_file(path, &temporary, |file| file.write_all(bytes))
    }
    #[cfg(target_family = "wasm")]
    write(path, bytes)
}

/// Makes the file's folder, and names the file it's written to first.
#[cfg(not(target_family = "wasm"))]
fn prepare_to_replace(path: &Path) -> Result<PathBuf> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    Ok(path.with_extension(match path.extension() {
        Some(extension) => format!("{}.tmp", extension.to_string_lossy()),
        None => "tmp".to_string(),
    }))
}

/// Reads what [`write`] wrote, or what of it can be read ([`projects::load_state`]).
pub fn load_state<T: serde::de::DeserializeOwned + Default>(
    path: &Path,
) -> projects::LoadedState<T> {
    #[cfg(not(target_family = "wasm"))]
    return projects::load_state(path);
    #[cfg(target_family = "wasm")]
    {
        let Some(bytes) = read(path).log_err().flatten() else {
            return projects::LoadedState {
                state: T::default(),
                is_whole: true,
            };
        };
        let projects::ParsedState { state, unreadable } = projects::parse_state(&bytes);
        let is_whole = unreadable.is_none();
        if let Some(what) = unreadable {
            let kept_as = projects::unreadable_path(path);
            // Kept, and told of, before: nothing has been written over it since.
            if read(&kept_as).log_err().flatten().as_ref() != Some(&bytes) {
                projects::tell_unreadable(projects::UnreadableFile {
                    file: path.to_path_buf(),
                    kept_as: write(&kept_as, &bytes).log_err().map(|()| kept_as),
                    what,
                });
            }
        }
        projects::LoadedState { state, is_whole }
    }
}

/// The files in the folder, none when it isn't there.
pub fn files_in(folder: &Path) -> Result<Vec<PathBuf>> {
    #[cfg(not(target_family = "wasm"))]
    return match std::fs::read_dir(folder) {
        Ok(entries) => entries.map(|entry| Ok(entry?.path())).collect(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
    .with_context(|| format!("reading {}", folder.display()));
    #[cfg(target_family = "wasm")]
    {
        let prefix = key(&folder.join(""));
        let keys = crate::web_storage::keys()?;
        Ok(keys
            .iter()
            .filter_map(|key| Some(folder.join(key.strip_prefix(&prefix)?)))
            .collect())
    }
}

/// Removes the file (or browser storage key), succeeding if it's already absent.
pub fn remove(path: &Path) -> Result<()> {
    #[cfg(not(target_family = "wasm"))]
    return match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("removing {}", path.display())),
    };
    #[cfg(target_family = "wasm")]
    crate::web_storage::remove(&key(path)).with_context(|| format!("removing {}", path.display()))
}

#[cfg(target_family = "wasm")]
pub(crate) fn key(path: &Path) -> String {
    format!("agentZ:{}", path.display())
}
