//! What the app keeps for itself (its settings, which threads were seen): files in the data
//! directory, or in a browser, the page's `localStorage`, by the same paths.

#[cfg(not(target_family = "wasm"))]
use std::io::Write as _;
use std::path::Path;

use anyhow::{Context as _, Result};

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
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        let temporary = path.with_extension(match path.extension() {
            Some(extension) => format!("{}.tmp", extension.to_string_lossy()),
            None => "tmp".to_string(),
        });
        projects::write_durably(path, &temporary, |file| file.write_all(bytes))
    }
    #[cfg(target_family = "wasm")]
    {
        let text = std::str::from_utf8(bytes).context("storing text")?;
        crate::web_storage::set(&key(path), text)
            .with_context(|| format!("writing {}", path.display()))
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
pub(crate) fn storage_key(path: &Path) -> String {
    key(path)
}

#[cfg(target_family = "wasm")]
fn key(path: &Path) -> String {
    format!("agentZ:{}", path.display())
}
