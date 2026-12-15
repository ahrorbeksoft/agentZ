//! What a message to an agent is made of, and the folder listings that @ mentions and adding a
//! project pick from.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::ThreadId;
use crate::attachments::AttachmentId;
// Only the docs link to it.
#[cfg(doc)]
use crate::Request;

/// A part of a message to an agent, in the order typed: its text, and what the user mentioned
/// in it (Zed's mentions).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptPart {
    Text(String),
    /// A file or folder on the thread's machine.
    Path(PathBuf),
    /// Another thread on the thread's machine, which goes along as its conversation.
    Thread(ThreadId),
    /// A pasted image, kept for the thread ([`Request::AddAttachment`]).
    Image(AttachmentId),
    /// A thread on another machine, which goes along as its conversation, read there by the
    /// client ([`Request::MentionedThread`]).
    Conversation {
        uri: String,
        title: String,
        text: String,
    },
}

impl PromptPart {
    /// A message of only text.
    pub fn text(text: impl Into<String>) -> Vec<PromptPart> {
        vec![PromptPart::Text(text.into())]
    }
}

/// What @ can mention in a thread's folder.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileListing {
    pub root: PathBuf,
    /// Relative to `root`, with `/` between names, as git lists them. Gitignored files are
    /// left out, and the list stops at [`FileListing::LIMIT`].
    pub entries: Vec<FileEntry>,
}

impl FileListing {
    pub const LIMIT: usize = 50_000;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub is_dir: bool,
}

/// How git sees a changed file in a thread's folder, for the file explorer's colors
/// (`design/panels`, topic 13 A).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitFileStatus {
    Modified,
    Added,
    Deleted,
    Untracked,
    Conflicted,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileStatus {
    /// Relative to the thread's folder, with `/` between names.
    pub path: String,
    pub status: GitFileStatus,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DirectoryListing {
    /// The folder listed, with `~` expanded.
    pub parent: PathBuf,
    /// Sorted by name.
    pub entries: Vec<DirectoryEntry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DirectoryEntry {
    pub name: String,
    pub path: PathBuf,
}
