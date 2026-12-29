//! Artifacts that go along with their thread to another machine: they keep their id there, with
//! every version, file and pick. Here they stay with the copy of the thread that stayed
//! ([`projects::Thread::has_moved`]), out of the lists.

use std::path::{Path, PathBuf};

use agentz_protocol::artifacts::{Artifact, ArtifactId};
use anyhow::{Context as _, Result, ensure};
use projects::ThreadId;

use super::{ArtifactStore, key, read_all, write};

/// The folder of every artifact, in the data folder.
pub(crate) fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join("artifacts")
}

/// What's said of the artifact with this id, if there's one.
pub(crate) fn read_meta(folder: &Path, id: &ArtifactId) -> Result<Option<Artifact>> {
    match std::fs::read(folder.join(&id.0).join("meta.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .context("reading an artifact")
            .map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).context("reading an artifact"),
    }
}

pub(crate) fn write_meta(folder: &Path, artifact: &Artifact) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(artifact).context("encoding an artifact")?;
    write(&folder.join(&artifact.id.0), "meta.json", &bytes)
}

/// An id nothing here has.
pub(crate) fn free_id(folder: &Path) -> ArtifactId {
    loop {
        let id: String = key().chars().take(8).collect();
        if !folder.join(&id).exists() {
            return ArtifactId(id);
        }
    }
}

/// Refuses an id from another machine that isn't one, which would name a folder elsewhere.
pub(crate) fn ensure_id(id: &ArtifactId) -> Result<()> {
    ensure!(
        !id.0.is_empty() && id.0.len() <= 64 && id.0.chars().all(|c| c.is_ascii_alphanumeric()),
        "{} isn't an artifact's id",
        id.0
    );
    Ok(())
}

impl ArtifactStore {
    /// The artifacts whose latest version the thread published, all of them on disk.
    pub fn of_thread(&self, thread_id: ThreadId) -> Vec<Artifact> {
        self.writes.flush();
        self.artifacts
            .iter()
            .filter(|artifact| artifact.thread_id == Some(thread_id))
            .cloned()
            .collect()
    }

    /// Lists artifacts that came with a thread, whose files are in the folder already.
    pub fn adopt(&mut self, artifacts: Vec<Artifact>) {
        if artifacts.is_empty() {
            return;
        }
        self.artifacts
            .retain(|artifact| artifacts.iter().all(|adopted| adopted.id != artifact.id));
        self.artifacts.extend(artifacts);
        self.sort();
        self.revision += 1;
    }

    /// Reads the folder again, after an import into it was undone.
    pub fn reload(&mut self) {
        self.writes.flush();
        self.artifacts = read_all(&self.folder);
        self.sort();
        self.revision += 1;
    }

    /// The lists go out again: which artifacts are in them hangs on their threads too.
    pub fn lists_changed(&mut self) {
        self.revision += 1;
    }
}
