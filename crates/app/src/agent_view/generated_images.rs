//! Pictures an agent made, as t3code shows Codex's: at full size as soon as each is there, and
//! once the turn ends under its reply, where they stay as the turn's work folds away, unless
//! the reply shows them itself. A turn that ends without a reply keeps them under its work.

use std::path::{Path, PathBuf};

use agentz_protocol::thread::{Entry, ToolCall};
use gpui::{AnyElement, App, Context, Pixels, Window};
use ui::prelude::*;

use super::AgentView;
use super::images::{WorkImage, WorkImageSource, is_image_file, viewed_work_images};
use super::thread_media::links;
use crate::attachment_image::{MarkdownImageSource, classify_markdown_image};

/// The most a picture takes, as an image in a reply's markdown (t3code's 30rem).
pub(super) const GENERATED_IMAGE_SIZE: gpui::Size<Pixels> = gpui::Size {
    width: px(480.),
    height: px(480.),
};

/// Whether the call made a picture: Codex's "Image generation", or a tool named for it
/// (`image_gen`, `generate_image`).
pub(super) fn generates_image(tool_call: &ToolCall) -> bool {
    let names_it = |name: &str| {
        let words: String = name
            .chars()
            .map(|character| match character {
                '_' | '-' => ' ',
                _ => character.to_ascii_lowercase(),
            })
            .collect();
        [
            "image generation",
            "image gen",
            "imagegen",
            "generate image",
        ]
        .iter()
        .any(|known| words.contains(known))
    };
    names_it(&tool_call.title) || tool_call.tool_name.as_deref().is_some_and(names_it)
}

/// The picture files the call says it saved.
pub(super) fn saved_pictures(tool_call: &ToolCall) -> impl Iterator<Item = PathBuf> + '_ {
    tool_call
        .links
        .iter()
        .filter_map(|link| match classify_markdown_image(&link.uri)? {
            MarkdownImageSource::File(path) => Some(PathBuf::from(path)),
            _ => None,
        })
        .filter(|path| is_image_file(path))
}

/// The pictures made in a turn's `entries` that its reply doesn't show.
fn missing_from_reply(entries: &[Entry], reply: &str, folder: Option<&Path>) -> Vec<WorkImage> {
    let in_folder = |path: &Path| match folder {
        Some(folder) => folder.join(path),
        None => path.to_path_buf(),
    };
    let shown: Vec<WorkImageSource> = links(reply)
        .filter(|(is_image, _)| *is_image)
        .filter_map(|(_, url)| match classify_markdown_image(url)? {
            MarkdownImageSource::Attachment(id) => Some(WorkImageSource::Attachment(id)),
            MarkdownImageSource::File(path) => Some(WorkImageSource::File(
                in_folder(Path::new(&path)).to_string_lossy().into_owned(),
            )),
            MarkdownImageSource::Web(_) => None,
        })
        .collect();
    let mut images = viewed_work_images(entries);
    images.retain(|image| {
        let Some(Entry::ToolCall(tool_call)) = entries.get(image.step) else {
            return false;
        };
        image.is_generated
            && !shown.contains(&image.source)
            && !saved_pictures(tool_call).any(|path| {
                shown.contains(&WorkImageSource::File(
                    in_folder(&path).to_string_lossy().into_owned(),
                ))
            })
    });
    images
}

impl AgentView {
    /// The pictures of the turn that the reply at `index` ended, under the reply.
    pub(super) fn render_generated_images(
        &self,
        index: usize,
        reply: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.ends_finished_turn(index, cx) {
            return None;
        }
        let folder = self.store.read(cx).thread_folder(self.thread_id);
        let thread = self.thread.read(cx);
        let turn = thread.turn_record(index)?;
        let start = turn.entries_start;
        let end = turn.entries_end.min(thread.entries().len());
        let images =
            missing_from_reply(thread.entries().get(start..end)?, reply, folder.as_deref());
        self.render_work_images(index, start, images, true, window, cx)
    }

    /// Whether the turn of the entry at `index` ended with a reply, which has its pictures.
    pub(super) fn reply_has_pictures(&self, index: usize, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        thread.turn_record(index).is_some_and(|turn| {
            let end = turn.entries_end.min(thread.entries().len());
            thread
                .entries()
                .get(turn.entries_start..end)
                .is_some_and(|entries| {
                    entries
                        .iter()
                        .any(|entry| matches!(entry, Entry::AgentMessage(_)))
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use agent_client_protocol::v1::schema as acp;
    use agentz_protocol::attachments::AttachmentId;
    use agentz_protocol::thread::ToolLink;

    use super::*;

    fn call(title: &str, images: Vec<AttachmentId>, saved: Option<&str>) -> Entry {
        Entry::ToolCall(ToolCall {
            images,
            links: saved
                .map(|path| ToolLink {
                    name: "saved".into(),
                    uri: path.into(),
                })
                .into_iter()
                .collect(),
            ..ToolCall::new(
                acp::ToolCallId::new(title),
                title.into(),
                acp::ToolKind::Other,
                acp::ToolCallStatus::Completed,
            )
        })
    }

    #[test]
    fn a_reply_gets_the_pictures_it_doesnt_show() {
        let id = || AttachmentId::parse(&format!("{}.png", "ab".repeat(32))).expect("an id");
        let folder = Some(Path::new("/work"));
        let sources = |entries: &[Entry], reply: &str| -> Vec<WorkImageSource> {
            missing_from_reply(entries, reply, folder)
                .into_iter()
                .map(|image| image.source)
                .collect()
        };
        let kept = [call(
            "Image generation",
            vec![id()],
            Some("/work/out/cat.png"),
        )];
        let made = vec![WorkImageSource::Attachment(id())];
        assert_eq!(sources(&kept, "Here's your cat."), made);
        // A link to the file isn't the picture.
        assert_eq!(sources(&kept, "Saved [cat.png](out/cat.png)"), made);
        assert_eq!(sources(&kept, "![cat](/work/out/cat.png)"), Vec::new());
        assert_eq!(sources(&kept, "![cat](<out/cat.png>)"), Vec::new());

        // Codex sends only the file's path when it leaves the bytes out.
        let saved = [call("image_gen", Vec::new(), Some("/work/out/dog.png"))];
        assert_eq!(
            sources(&saved, "Done."),
            [WorkImageSource::File("/work/out/dog.png".into())]
        );
        // One it only looked at stays with the work.
        assert_eq!(
            sources(&[call("screenshot", vec![id()], None)], ""),
            Vec::new()
        );
    }
}
