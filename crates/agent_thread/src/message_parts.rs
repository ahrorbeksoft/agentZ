//! The parts of a message the user sends ([`MessagePart`]): its text and the files, folders,
//! threads, images and secrets it mentions, as markdown for the conversation and as content
//! for the agent.

use std::path::{Path, PathBuf};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::thread::trim_message_start;
use serde::{Deserialize, Serialize};

/// A part of a message to the agent: its text, or what the server made of something the user
/// mentioned in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MessagePart {
    Text(String),
    /// A file, with its contents when they're text.
    File {
        path: PathBuf,
        contents: Option<String>,
    },
    Folder(PathBuf),
    /// Another thread's conversation.
    Thread {
        uri: String,
        title: String,
        text: String,
    },
    /// An image kept for the thread, with its bytes in base64.
    Image {
        id: AttachmentId,
        data: String,
    },
    /// A secret the user added: its name and the file its value went to. Neither the agent
    /// nor the conversation ever gets the value, only these.
    Secret {
        name: String,
        path: PathBuf,
    },
}

impl MessagePart {
    /// As Zed sends mentions: a file's contents embedded when the agent takes them, else a link
    /// to it; an image only to an agent that takes images.
    pub(crate) fn into_content_block(
        self,
        embedded_context: bool,
        images: bool,
    ) -> Option<acp::ContentBlock> {
        Some(match self {
            MessagePart::Text(text) => acp::ContentBlock::Text(acp::TextContent::new(text)),
            MessagePart::File {
                path,
                contents: Some(contents),
            } if embedded_context => acp::ContentBlock::Resource(acp::EmbeddedResource::new(
                acp::EmbeddedResourceResource::TextResourceContents(
                    acp::TextResourceContents::new(contents, file_uri(&path)),
                ),
            )),
            MessagePart::File { path, .. } | MessagePart::Folder(path) => {
                acp::ContentBlock::ResourceLink(acp::ResourceLink::new(
                    path_name(&path),
                    file_uri(&path),
                ))
            }
            MessagePart::Thread { uri, text, .. } if embedded_context => {
                acp::ContentBlock::Resource(acp::EmbeddedResource::new(
                    acp::EmbeddedResourceResource::TextResourceContents(
                        acp::TextResourceContents::new(text, uri)
                            .mime_type("text/markdown".to_string()),
                    ),
                ))
            }
            MessagePart::Thread { text, .. } => {
                acp::ContentBlock::Text(acp::TextContent::new(text))
            }
            MessagePart::Image { id, data } if images => {
                acp::ContentBlock::Image(acp::ImageContent::new(data, id.mime_type()))
            }
            MessagePart::Image { .. } => return None,
            MessagePart::Secret { name, path } => acp::ContentBlock::Text(acp::TextContent::new(
                agentz_protocol::secret_reference(&name, &path),
            )),
        })
    }
}

/// A message without whitespace around it, and without empty text.
pub(crate) fn trim_message(parts: Vec<MessagePart>) -> Vec<MessagePart> {
    let mut parts: Vec<MessagePart> = parts
        .into_iter()
        .filter(|part| !matches!(part, MessagePart::Text(text) if text.is_empty()))
        .collect();
    if let Some(MessagePart::Text(text)) = parts.last_mut() {
        *text = text.trim_end().to_string();
    }
    // A message of more than one line keeps its first line's indentation (t3code's
    // `trimMessageText`), so pasted code keeps its shape.
    // The blank lines it starts with don't count.
    let is_multi_line = parts.iter().enumerate().any(|(position, part)| match part {
        MessagePart::Text(text) if position == 0 => trim_message_start(text, true).contains('\n'),
        MessagePart::Text(text) => text.contains('\n'),
        _ => false,
    });
    if let Some(MessagePart::Text(text)) = parts.first_mut() {
        *text = trim_message_start(text, is_multi_line).to_string();
    }
    parts.retain(|part| !matches!(part, MessagePart::Text(text) if text.is_empty()));
    parts
}

/// A message as the user's entry shows it: each mention as Zed writes one, `[@name](uri)`.
pub(crate) fn message_markdown(parts: &[MessagePart]) -> String {
    parts
        .iter()
        .map(|part| match part {
            MessagePart::Text(text) => text.clone(),
            MessagePart::File { path, .. } => {
                format!("[@{}]({})", path_name(path), file_uri(path))
            }
            // Ends as a folder's link does, which doesn't open as a file.
            MessagePart::Folder(path) => {
                format!("[@{}]({}/)", path_name(path), file_uri(path))
            }
            MessagePart::Thread { uri, title, .. } => format!("[@{title}]({uri})"),
            MessagePart::Image { id, .. } => id.markdown_link(),
            MessagePart::Secret { name, path } => {
                format!("[@{name}]({})", agentz_protocol::secret_uri(name, path))
            }
        })
        .collect()
}

/// A message as plain text, each mention as `@name`, for naming the thread.
pub(crate) fn message_title(parts: &[MessagePart]) -> String {
    parts
        .iter()
        .map(|part| match part {
            MessagePart::Text(text) => text.clone(),
            MessagePart::File { path, .. } | MessagePart::Folder(path) => {
                format!("@{}", path_name(path))
            }
            MessagePart::Thread { title, .. } => format!("@{title}"),
            MessagePart::Image { .. } => "@Image".to_string(),
            MessagePart::Secret { name, .. } => name.clone(),
        })
        .collect()
}

/// As Zed writes one (`MentionUri::to_uri`): percent-encoded, so a path with spaces stays one
/// link in markdown.
fn file_uri(path: &Path) -> String {
    url::Url::from_file_path(path)
        .map_or_else(|()| format!("file://{}", path.display()), String::from)
}

/// A mention from an agent's history as a link. Its URI is parsed again, which percent-encodes
/// one sent with spaces in it (as before `file_uri` encoded them): markdown ends a link at the
/// first space.
pub(crate) fn mention_link(name: &str, uri: &str) -> String {
    let uri = url::Url::parse(uri).map_or_else(|_| uri.to_string(), String::from);
    format!("[@{name}]({uri})")
}

pub(crate) fn path_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}
