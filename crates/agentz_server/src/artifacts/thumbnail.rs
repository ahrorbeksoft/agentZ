//! Small copies of designs' pictures for the artifacts page's cards, whose tiles are a tenth of
//! a screenshot's size. Each is made as a card first shows it and kept in the artifact's
//! folder, apart from the version's own files, which are what the agent published.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use util::ResultExt as _;

/// Where a picture and its copy are.
pub(crate) struct Thumbnail {
    pub(super) picture: PathBuf,
    pub(super) folder: PathBuf,
    pub(super) version: u32,
}

impl Thumbnail {
    /// The copy, a PNG, or the picture itself when it's as small already or can't be scaled
    /// here (an SVG). Decoding a screenshot takes a while: not for the server's task.
    pub fn read(self) -> Result<Vec<u8>> {
        let name = self.picture.file_name().context("a picture has a name")?;
        let folder = self.folder.join(self.version.to_string());
        let kept = folder.join(format!("{}.png", name.to_string_lossy()));
        if let Ok(png) = std::fs::read(&kept) {
            return Ok(png);
        }
        let picture = std::fs::read(&self.picture)
            .with_context(|| format!("reading {}", self.picture.display()))?;
        match crate::thumbnails::top_of_page(&picture) {
            Ok(Some(png)) => {
                self.keep(&folder, &kept, &png)
                    .context("keeping a picture's small copy")
                    .log_err();
                Ok(png)
            }
            Ok(None) => Ok(picture),
            Err(error) => {
                log::debug!("no small copy of {}: {error:#}", self.picture.display());
                Ok(picture)
            }
        }
    }

    fn keep(&self, folder: &Path, kept: &Path, png: &[u8]) -> Result<()> {
        // One folder at a time, so a deleted artifact's isn't made again.
        for folder in [&self.folder, folder] {
            match std::fs::create_dir(folder) {
                Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => {
                    return Err(error.into());
                }
                _ => {}
            }
        }
        // Two pages may ask for it at once.
        let unfinished = folder.join(format!("{}.unfinished", uuid::Uuid::new_v4()));
        std::fs::write(&unfinished, png)?;
        std::fs::rename(&unfinished, kept)?;
        Ok(())
    }
}
