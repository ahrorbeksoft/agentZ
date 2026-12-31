//! Every picture and video of a thread, in the order they came: those in its messages, and the
//! files its tools read, wrote or gave back. The file viewer has them in a strip under the one
//! it shows (`design/small-and-wide`, topic 17 B). A thread's older part, not loaded yet, has
//! none.

use std::path::{Path, PathBuf};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::thread::{Entry, ToolCall};
use gpui::App;
use ui::prelude::*;

use super::AgentView;
use crate::attachment_image::{MarkdownImageSource, classify_markdown_image};
use crate::file_viewer::{is_picture, is_video};
use crate::open_in_editor::FileLink;
use crate::tool_calls;

/// A picture or video of a thread.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ThreadMedia {
    pub(crate) place: MediaPlace,
    /// The file it is, or was as a tool read it.
    pub(crate) path: Option<PathBuf>,
    pub(crate) name: SharedString,
    /// The last entry of the conversation that has it.
    pub(crate) entry: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MediaPlace {
    /// Kept for the thread.
    Attachment(AttachmentId),
    /// The file at its path.
    File,
    Web(String),
}

impl AgentView {
    pub(crate) fn thread_media(&self, cx: &App) -> Vec<ThreadMedia> {
        let folder = self.store.read(cx).thread_folder(self.thread_id);
        media_in(self.thread.read(cx).entries(), folder.as_deref())
    }

    #[cfg(test)]
    pub(crate) fn set_entries_for_test(&mut self, entries: Vec<Entry>, cx: &mut App) {
        self.thread
            .update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
    }
}

fn media_in(entries: &[Entry], folder: Option<&Path>) -> Vec<ThreadMedia> {
    let mut media: Vec<ThreadMedia> = Vec::new();
    let mut add = |entry: usize, found: ThreadMedia| {
        let known = media.iter_mut().find(|known| match &found.path {
            Some(path) => known.path.as_ref() == Some(path),
            None => known.place == found.place,
        });
        match known {
            // As it was shown last: a file read again may have changed.
            Some(known) => *known = ThreadMedia { entry, ..found },
            None => media.push(ThreadMedia { entry, ..found }),
        }
    };
    for (index, entry) in entries.iter().enumerate() {
        match entry {
            Entry::UserMessage(text) | Entry::AgentMessage(text) => {
                for (is_image, url) in links(text) {
                    if let Some(found) = linked_media(is_image, url, folder) {
                        add(index, found);
                    }
                }
            }
            Entry::ToolCall(tool_call) => {
                for found in tool_media(tool_call, folder) {
                    add(index, found);
                }
            }
            _ => {}
        }
    }
    media
}

/// Each `[…](url)` in a message, and whether it's an image's, with a `!` before it.
pub(super) fn links(text: &str) -> impl Iterator<Item = (bool, &str)> {
    text.match_indices("](").filter_map(move |(at, opening)| {
        let rest = &text[at + opening.len()..];
        let url = match rest.strip_prefix('<') {
            Some(rest) => &rest[..rest.find('>')?],
            None => &rest[..rest.find([')', ' ', '\n'])?],
        };
        let start = text[..at].rfind('[')?;
        Some((text[..start].ends_with('!'), url))
    })
}

fn linked_media(is_image: bool, url: &str, folder: Option<&Path>) -> Option<ThreadMedia> {
    match classify_markdown_image(url)? {
        MarkdownImageSource::Attachment(id) => Some(ThreadMedia {
            place: MediaPlace::Attachment(id),
            path: None,
            name: "Image".into(),
            entry: 0,
        }),
        MarkdownImageSource::Web(url) => is_image.then(|| {
            let path = url.split(['?', '#']).next().unwrap_or_default();
            let name = path.rsplit('/').next().unwrap_or_default().to_string();
            ThreadMedia {
                place: MediaPlace::Web(url),
                path: None,
                name: name.into(),
                entry: 0,
            }
        }),
        MarkdownImageSource::File(_) => file_media(FileLink::parse(url, folder)?.path),
    }
}

fn file_media(path: PathBuf) -> Option<ThreadMedia> {
    if !is_picture(&path) && !is_video(&path) {
        return None;
    }
    Some(ThreadMedia {
        place: MediaPlace::File,
        name: file_name(&path)?,
        path: Some(path),
        entry: 0,
    })
}

fn file_name(path: &Path) -> Option<SharedString> {
    Some(path.file_name()?.to_string_lossy().into_owned().into())
}

/// What a finished tool read, wrote or gave back.
fn tool_media(tool_call: &ToolCall, folder: Option<&Path>) -> Vec<ThreadMedia> {
    if tool_call.stopped
        || tool_call.is_running()
        || matches!(tool_call.status, acp::ToolCallStatus::Failed)
        || matches!(tool_call.kind, acp::ToolKind::Delete)
    {
        return Vec::new();
    }
    let absolute = |path: &Path| match folder {
        Some(folder) => folder.join(path),
        None => path.to_path_buf(),
    };
    let named = tool_calls::file_path(tool_call).map(|path| absolute(&path));
    // Reading an image gives it back, as it was then.
    if let [image] = tool_call.images.as_slice()
        && let Some(path) = &named
    {
        return vec![ThreadMedia {
            place: MediaPlace::Attachment(image.clone()),
            name: file_name(path).unwrap_or_else(|| "Image".into()),
            path: Some(path.clone()),
            entry: 0,
        }];
    }
    let given = tool_call.images.iter().map(|id| ThreadMedia {
        place: MediaPlace::Attachment(id.clone()),
        path: None,
        name: "Image".into(),
        entry: 0,
    });
    let files = named
        .into_iter()
        .chain(tool_call.locations.iter().map(|path| absolute(path)))
        .chain(tool_call.diffs.iter().map(|diff| absolute(&diff.path)))
        .filter_map(file_media);
    given.chain(files).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool_call() -> ToolCall {
        ToolCall::new(
            acp::ToolCallId::new("read"),
            "Read shot.png".to_string(),
            acp::ToolKind::Read,
            acp::ToolCallStatus::Completed,
        )
    }

    #[test]
    fn messages_and_tools_have_a_threads_pictures() {
        let attached = AttachmentId::for_image(b"pasted", "image/png").expect("an id");
        let read = ToolCall {
            locations: vec!["/demo/out/shot.png".into()],
            ..tool_call()
        };
        let entries = [
            Entry::UserMessage(format!("Like {}", attached.markdown_link())),
            Entry::ToolCall(read),
            Entry::AgentMessage(
                "See ![the page](out/shot.png), [demo.mp4](/demo/demo.mp4), \
                 [pay.ts](src/pay.ts:8) and ![logo](https://example.com/logo.svg?v=2)."
                    .into(),
            ),
        ];
        let media = media_in(&entries, Some(Path::new("/demo")));
        let names: Vec<_> = media.iter().map(|media| media.name.as_ref()).collect();
        assert_eq!(names, ["Image", "shot.png", "demo.mp4", "logo.svg"]);
        assert_eq!(
            media[1].path.as_deref(),
            Some(Path::new("/demo/out/shot.png"))
        );
        assert_eq!(media[0].place, MediaPlace::Attachment(attached));
        // The file as the message shows it, not as it was when a tool first read it.
        assert_eq!(media[1].entry, 2);
    }

    /// A picture read again after it changed is the new one.
    #[test]
    fn a_picture_read_again_is_the_new_one() {
        let read = |bytes: &[u8]| {
            Entry::ToolCall(ToolCall {
                locations: vec!["/demo/shot.png".into()],
                images: vec![AttachmentId::for_image(bytes, "image/png").expect("an id")],
                ..tool_call()
            })
        };
        let media = media_in(&[read(b"before"), read(b"after")], Some(Path::new("/demo")));
        let after = AttachmentId::for_image(b"after", "image/png").expect("an id");
        assert_eq!(media.len(), 1);
        assert_eq!(media[0].place, MediaPlace::Attachment(after));
    }
}
