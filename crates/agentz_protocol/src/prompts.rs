//! What a message to an agent is made of, and the folder listings that @ mentions and adding a
//! project pick from.

use std::path::{Path, PathBuf};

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
    /// A secret the user added to the message (`design/upstream-features`, topic 5 A): its
    /// name and the owner-only file its value went to ([`Request::SaveMessageSecret`]). The
    /// agent is told only these ([`secret_reference`]), never the value.
    Secret {
        name: String,
        path: PathBuf,
    },
}

impl PromptPart {
    /// A message of only text.
    pub fn text(text: impl Into<String>) -> Vec<PromptPart> {
        vec![PromptPart::Text(text.into())]
    }
}

/// A message as the user's entry shows it: what's mentioned in it as links, `[@name](uri)`, as
/// Zed writes them. Shown until the entry is there, in its place, so it's written as the
/// server's agent thread writes that one (`agent_thread`'s `message_markdown`).
pub fn prompt_markdown(
    prompt: &[PromptPart],
    thread_title: impl Fn(ThreadId) -> String,
    is_folder: impl Fn(&Path) -> bool,
) -> String {
    let text: String = prompt
        .iter()
        .map(|part| match part {
            PromptPart::Text(text) => text.clone(),
            PromptPart::Path(path) => {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                // A folder's link ends so, and doesn't open as a file.
                let end = if is_folder(path) { "/" } else { "" };
                format!("[@{name}]({}{end})", file_uri(path))
            }
            PromptPart::Thread(thread_id) => {
                let title = thread_title(*thread_id);
                format!("[@{title}](agentz://thread/{})", thread_id.0)
            }
            PromptPart::Image(id) => id.markdown_link(),
            PromptPart::Conversation { uri, title, .. } => format!("[@{title}]({uri})"),
            PromptPart::Secret { name, path } => format!("[@{name}]({})", secret_uri(name, path)),
        })
        .collect();
    crate::thread::trim_message_text(&text).to_string()
}

/// Percent-encoded, so a path with spaces stays one link in markdown.
#[cfg(not(target_family = "wasm"))]
fn file_uri(path: &Path) -> String {
    url::Url::from_file_path(path)
        .map_or_else(|()| format!("file://{}", path.display()), String::from)
}

/// A browser has no file paths of its own; the machine's path is parsed as a URL, which
/// percent-encodes it the same way but for a `#` or `?` in it.
#[cfg(target_family = "wasm")]
fn file_uri(path: &Path) -> String {
    let uri = format!("file://{}", path.display());
    url::Url::parse(&uri).map_or(uri, String::from)
}

/// Whether `name` can name a secret added to a message: letters, digits and underscores,
/// starting with a letter or underscore, as an environment variable's name (t3code's
/// `pastedSecretNameProblem`), so it reads plainly in the message and its link.
pub fn is_secret_name(name: &str) -> bool {
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
        && name.len() <= 64
}

/// What the agent is told of a secret added to a message, in t3code's words
/// (`pastedSecretReference`): its name and file, never the value.
pub fn secret_reference(name: &str, path: &Path) -> String {
    format!(
        "{name} (saved in `{}`; read it inside commands and never print it)",
        path.display()
    )
}

const SECRET_URI_PREFIX: &str = "agentz://secret/";

/// A secret's link in the user's message, `agentz://secret/<name>?file=<path>`, which draws as
/// its chip and brings the secret back when the message is edited. Every character of the
/// path but letters, digits and `*-._` is percent-encoded, so the link stays one in markdown.
pub fn secret_uri(name: &str, path: &Path) -> String {
    let file: String =
        url::form_urlencoded::byte_serialize(path.to_string_lossy().as_bytes()).collect();
    format!("{SECRET_URI_PREFIX}{name}?file={file}")
}

/// The name and file of a secret's link ([`secret_uri`]).
pub fn parse_secret_uri(uri: &str) -> Option<(String, PathBuf)> {
    let (name, query) = uri.strip_prefix(SECRET_URI_PREFIX)?.split_once('?')?;
    if !is_secret_name(name) {
        return None;
    }
    let (_, file) = url::form_urlencoded::parse(query.as_bytes()).find(|(key, _)| key == "file")?;
    Some((name.to_string(), PathBuf::from(file.into_owned())))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_link_keeps_its_name_and_file() {
        let path = Path::new("/Users/me/Library/Application Support/agentZ/secrets/files/0f(1)");
        let uri = secret_uri("OPENAI_API_KEY", path);
        assert!(!uri.contains([' ', '(', ')']));
        assert_eq!(
            parse_secret_uri(&uri),
            Some(("OPENAI_API_KEY".to_string(), path.to_path_buf()))
        );
        assert_eq!(parse_secret_uri("agentz://secret/not-a-name?file=x"), None);
        assert!(is_secret_name("_TOKEN2"));
        assert!(!is_secret_name("2TOKEN"));
        assert!(!is_secret_name(""));
    }
}
