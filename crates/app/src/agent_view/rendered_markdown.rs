//! The entries' markdown: parsing it once per part, its styles, images in it and code
//! blocks.

use std::borrow::Cow;
use std::path::Path;
use std::rc::Rc;

use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::thread::Entry;
use gpui::{AnyElement, App, Context, ImageSource, ObjectFit, Pixels, Point, WeakEntity, Window};
use markdown::{MarkdownElement, MarkdownFont, MarkdownImage, MarkdownStyle};
use text_input::FittedImage;
use ui::prelude::*;

use crate::attachment_image::{
    AttachmentImage, FileImage, MarkdownImageSource, ViewedImage, classify_markdown_image,
    image_chip, message_images, web_image,
};

use super::images::HoveredImage;
use super::{AgentView, ImagePlace, MarkdownKey};

/// The most an image in a message's markdown takes, t3code's 30rem.
const MARKDOWN_IMAGE_SIZE: gpui::Size<Pixels> = gpui::Size {
    width: px(480.),
    height: px(480.),
};

impl AgentView {
    /// A message's markdown: its image links show their thumbnail on hover and open the
    /// viewer on click, and its file links open in the editor.
    pub(super) fn markdown(
        &self,
        key: MarkdownKey,
        style: MarkdownStyle,
        cx: &Context<Self>,
    ) -> Option<MarkdownElement> {
        let markdown = self.markdowns.get(&key)?;
        // An image's link draws as the chip the composer draws for it.
        let mut style = style;
        style.link_chip = Some(Rc::new(|url, _| image_chip(url)));
        let hovered = cx.weak_entity();
        let clicked = cx.weak_entity();
        let viewer = cx.weak_entity();
        let list_state = self.list_state.clone();
        let loading_images = self.loading_images.clone();
        let machine = self.client.read(cx).machine();
        let thread_id = self.thread_id;
        Some(
            MarkdownElement::new(markdown.clone(), style)
                .image_resolver(move |dest_url, _| {
                    Some(match classify_markdown_image(dest_url)? {
                        MarkdownImageSource::Web(uri) => web_image(uri),
                        MarkdownImageSource::Attachment(id) => AttachmentImage {
                            machine,
                            thread_id,
                            id,
                        }
                        .original(),
                        MarkdownImageSource::File(path) => FileImage {
                            machine,
                            thread_id,
                            path,
                        }
                        .original(),
                    })
                })
                .image_renderer(move |image, window, cx| {
                    let (entry_index, part) = key;
                    let place = ImagePlace::Markdown {
                        part,
                        offset: image.source_offset,
                    };
                    let loaded = match &image.source {
                        ImageSource::Custom(load) => load(window, cx).map(|result| result.is_ok()),
                        _ => Some(true),
                    };
                    if loaded.is_none() {
                        loading_images
                            .borrow_mut()
                            .insert((entry_index, place), image.source.clone());
                    }
                    render_markdown_image(key, image, loaded, viewer.clone(), cx)
                })
                // A zoomed diagram grows or shrinks its message, which would otherwise pull
                // the conversation back to its bottom.
                .on_mermaid_zoom(move |_, _| list_state.pause_following_tail())
                .on_url_hover(move |url, window, cx| {
                    let id = url.as_deref().and_then(AttachmentId::from_uri);
                    let position = window.mouse_position();
                    hovered
                        .update(cx, |this, cx| this.hover_image_link(key, id, position, cx))
                        .ok();
                })
                .on_url_click(move |url, _, cx| match AttachmentId::from_uri(&url) {
                    Some(id) => {
                        clicked
                            .update(cx, |this, cx| {
                                // The viewer goes through all of a user's message's images.
                                let mut ids = match this.thread.read(cx).entries().get(key.0) {
                                    Some(Entry::UserMessage(text)) => message_images(text),
                                    _ => Vec::new(),
                                };
                                let index = match ids.iter().position(|other| *other == id) {
                                    Some(index) => index,
                                    None => {
                                        ids = vec![id];
                                        0
                                    }
                                };
                                let images = this.viewed_images(&ids, None, cx);
                                this.view_images(images, index, cx);
                            })
                            .ok();
                    }
                    None => {
                        clicked.update(cx, |this, cx| this.open_link(&url, cx)).ok();
                    }
                }),
        )
    }

    /// Follows the image link the mouse is on in one of the messages. Every message hears
    /// every move, so only the one the mouse is in, or was last in, changes it.
    fn hover_image_link(
        &mut self,
        key: MarkdownKey,
        id: Option<AttachmentId>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        match id {
            Some(id) => {
                let is_same = self
                    .hovered_image
                    .as_ref()
                    .is_some_and(|hovered| hovered.key == key && hovered.id == id);
                if !is_same {
                    self.hovered_image = Some(HoveredImage { key, id, position });
                    cx.notify();
                }
            }
            None => {
                if self
                    .hovered_image
                    .as_ref()
                    .is_some_and(|hovered| hovered.key == key)
                {
                    self.hovered_image = None;
                    cx.notify();
                }
            }
        }
    }
}

/// An image in a message's markdown as t3code draws one: at its own size up to 30rem, in a
/// thin border, opening whole in the viewer on click. While it loads it holds a 16:9 slot, and
/// one that can't load is a chip saying so.
fn render_markdown_image(
    key: MarkdownKey,
    image: MarkdownImage,
    loaded: Option<bool>,
    view: WeakEntity<AgentView>,
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let name = format!("markdown-image-{}-{}-{}", key.0, key.1, image.source_offset);
    let alt_text = image.alt_text.filter(|alt| !alt.trim().is_empty());
    match loaded {
        Some(false) => {
            let label = match &alt_text {
                Some(alt) => format!("Image unavailable · {alt}"),
                None => "Image unavailable".to_string(),
            };
            h_flex()
                .debug_selector(move || name)
                .mr_1()
                .mb_1()
                .px_2()
                .py_1()
                .gap_1p5()
                .rounded_md()
                .border_1()
                .border_color(colors.border)
                .bg(colors.element_background)
                .child(
                    Icon::new(IconName::Warning)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                )
                .child(Label::new(label).size(LabelSize::Small).color(Color::Muted))
                .into_any_element()
        }
        None => div()
            .debug_selector(move || name)
            .mr_1()
            .mb_1()
            .w(MARKDOWN_IMAGE_SIZE.width)
            .max_w_full()
            .h(MARKDOWN_IMAGE_SIZE.width * (9. / 16.))
            .rounded_lg()
            .border_1()
            .border_color(colors.border)
            .bg(colors.element_background)
            .into_any_element(),
        Some(true) => {
            let file_name = Path::new(image.dest_url.as_ref())
                .file_name()
                .map(|name| SharedString::from(name.to_string_lossy().into_owned()));
            let viewed = ViewedImage {
                source: image.source.clone(),
                name: alt_text.or(file_name).unwrap_or_else(|| "Image".into()),
            };
            div()
                .id(SharedString::from(name.clone()))
                .debug_selector(move || name)
                .mr_1()
                .mb_1()
                .max_w_full()
                .rounded_lg()
                .border_1()
                .border_color(colors.border)
                .overflow_hidden()
                .cursor_zoom_in()
                .child(
                    FittedImage::new(image.source, MARKDOWN_IMAGE_SIZE).map_image(|image| {
                        image
                            .max_w_full()
                            .object_fit(ObjectFit::Contain)
                            .rounded(px(7.))
                    }),
                )
                .on_click(move |_, _, cx| {
                    view.update(cx, |this, cx| this.view_images(vec![viewed.clone()], 0, cx))
                        .ok();
                })
                .into_any_element()
        }
    }
}

/// A tool's output is shown as it was printed. Claude fences some of it as code, but most
/// agents send it bare, and as markdown its lines would join into paragraphs, `#` lines become
/// headings, `- ` lines bullets, `--` a dash and HTML loose text.
pub(super) fn as_code_block(text: &str) -> Cow<'_, str> {
    if text.trim().is_empty() || is_code_block(text) {
        return Cow::Borrowed(text);
    }
    // Longer than any run of backticks in the text, so none of its lines closes the block.
    let longest_run = text
        .split(|character: char| character != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    let fence = "`".repeat(longest_run.max(2) + 1);
    let text = text.strip_suffix('\n').unwrap_or(text);
    Cow::Owned(format!("{fence}\n{text}\n{fence}"))
}

/// Whether the text is a single fenced code block: its first line opens one, and the first line
/// to close it is its last.
fn is_code_block(text: &str) -> bool {
    let lines: Vec<&str> = text.trim().lines().collect();
    let [opening, body @ .., closing] = lines.as_slice() else {
        return false;
    };
    let fence_length = opening.len() - opening.trim_start_matches('`').len();
    let closes = |line: &str| {
        let line = line.trim();
        line.len() >= fence_length && line.bytes().all(|byte| byte == b'`')
    };
    fence_length >= 3 && closes(closing) && !body.iter().any(|line| closes(line))
}

/// Prose a tool gave back (a fetched page's notes, findings, a plan): markdown in the
/// thread's own font, a size down from the agent's messages.
pub(super) fn prose_style(window: &Window, cx: &App) -> MarkdownStyle {
    let mut style = MarkdownStyle::themed(MarkdownFont::Agent, window, cx);
    style.base_text_style.font_size = rems_from_px(13_f32).into();
    style.base_text_style.line_height = rems_from_px(20_f32).into();
    style
}
