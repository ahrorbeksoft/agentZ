//! What the web app asks of a machine in place of its own files and system (design/network-access,
//! decision 7 A): a browser has no folders, and its storage holds a few megabytes, so Shared's
//! skills are kept by the server of its first machine, as the desktop app's are beside This
//! Mac's server; a project's icon picked from the
//! browser's files is kept by the project's machine; and a machine's files are read through
//! its server to show in the browser, or opened there by its system when the browser runs on
//! that machine, as t3code's `shell.openInEditor` and `projects.readFile` do.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::skills::SkillFile;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BrowserFilesRequest {
    /// Keeps a skill's files as one of Shared's, named as their `SKILL.md` says:
    /// [`BrowserFilesResponse::SkillAdded`] with its name.
    AddSharedSkill(Vec<SkillFile>),
    /// One of Shared's skills' files: [`BrowserFilesResponse::SkillFiles`].
    SharedSkill(String),
    DeleteSharedSkill(String),
    /// Keeps a picture for a project's icon, as the desktop app's Choose… names a file of its
    /// own: [`BrowserFilesResponse::Saved`], where it's kept, for `ProjectIcon::Image`.
    /// `name` is the picked file's, for its extension; `data` its bytes in base64.
    ImportProjectIcon {
        name: String,
        data: String,
    },
    /// A file on the machine, to show or download in the browser: [`BrowserFilesResponse::File`].
    /// Refused past [`MAX_READ_FILE_SIZE`]. With `known`, the [`content_hash`] of it as read
    /// before, answered [`BrowserFilesResponse::Unchanged`] when it still has it: a file's tab
    /// reads it each time it comes to the front, and a picture or a log is megabytes.
    ReadFile {
        path: PathBuf,
        known: Option<String>,
    },
    /// Opens a file or folder with the machine's own default app, as `open` does on a Mac, for a
    /// browser on that machine.
    OpenWithSystem(PathBuf),
    /// Shows a file or folder in the machine's file manager (Finder), for a browser on that
    /// machine.
    Reveal(PathBuf),
}

/// The largest file [`BrowserFilesRequest::ReadFile`] sends: a multiple of a megabyte whose
/// base64, a third larger, still fits in the one frame that answers.
pub const MAX_READ_FILE_SIZE: u64 = 47 << 20;
const _: () = assert!(
    MAX_READ_FILE_SIZE.div_ceil(3) * 4 + (64 << 10) <= crate::framing::MAX_FRAME_SIZE as u64
);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BrowserFilesResponse {
    SkillAdded(String),
    SkillFiles(Vec<SkillFile>),
    Saved(PathBuf),
    /// A file's name and its bytes in base64.
    File {
        name: String,
        data: String,
    },
    /// The file is as the client knows it.
    Unchanged,
}

/// A file's contents by their SHA-256, in hex, as an app and a server both name them.
pub fn content_hash(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
