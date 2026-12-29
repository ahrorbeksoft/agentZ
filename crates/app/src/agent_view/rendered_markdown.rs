//! The entries' markdown: parsing it once per part, its styles, images in it and code
//! blocks.

use std::borrow::Cow;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::thread::Entry;
use gpui::{
    AbsoluteLength, AnyElement, App, Context, FontWeight, ImageCacheError, ImageSource, ObjectFit,
    Pixels, Point, RenderImage, WeakEntity, Window, point,
};
use markdown::{
    CodeBlockRenderer, CopyButtonVisibility, MarkdownElement, MarkdownFont, MarkdownImage,
    MarkdownStyle, WrapButtonVisibility,
};
use text_input::FittedImage;
use ui::prelude::*;

use crate::attachment_image::{
    AttachmentImage, FileImage, MarkdownImageSource, ViewedImage, classify_markdown_image,
    image_chip, load_image, message_images, web_image,
};

use super::file_chips::file_chip;
use super::images::{HoveredImage, render_unavailable_image};
use super::{AgentView, ImagePlace, MarkdownKey};

/// The most an image in a message's markdown takes, t3code's 30rem.
const MARKDOWN_IMAGE_SIZE: gpui::Size<Pixels> = gpui::Size {
    width: px(480.),
    height: px(480.),
};

impl AgentView {
    /// A message's markdown: its image links show their thumbnail on hover and open the
    /// viewer on click, and its file links are chips that open in the file viewer.
    pub(super) fn markdown(
        &self,
        key: MarkdownKey,
        style: MarkdownStyle,
        cx: &Context<Self>,
    ) -> Option<MarkdownElement> {
        let markdown = self.markdowns.get(&key)?;
        // A file named in what a tool gave back never opens (the user's word of December 22,
        // 2026: only one mentioned in a message does), so it's neither a link nor a chip there.
        // A plan and a subagent's report are written to the user, as messages are.
        let is_tool_answer = matches!(
            self.thread.read(cx).entries().get(key.0),
            Some(Entry::ToolCall(tool_call))
                if !super::tool_call::is_plan(tool_call) && tool_call.subthread.is_none()
        );
        // An image's or a secret's link draws as the chip the composer draws for it, and a
        // file's as its own.
        let mut style = style;
        let folder = self.store.read(cx).thread_folder(self.thread_id);
        let folder_of_files = folder.clone();
        style.link_chip = Some(Rc::new(move |url, text, cx| {
            image_chip(url)
                .or_else(|| crate::message_secret::secret_chip(url))
                .or_else(|| {
                    (!is_tool_answer)
                        .then(|| file_chip(url, text, folder.as_deref(), cx))
                        .flatten()
                })
        }));
        if is_tool_answer {
            style.link_callback = Some(Rc::new(|url, cx| {
                (!opens_in_browser(url)).then(|| gpui::TextStyleRefinement {
                    color: Some(cx.theme().colors().text_muted),
                    underline: None,
                    ..Default::default()
                })
            }));
        }
        let hovered = cx.weak_entity();
        let clicked = cx.weak_entity();
        let viewer = cx.weak_entity();
        let list_state = self.list_state.clone();
        let loading_images = self.loading_images.clone();
        let machine = self.client.read(cx).machine();
        let thread_id = self.thread_id;
        let markdown = markdown.clone();
        let is_file = self.named_files.link(folder_of_files);
        Some(
            MarkdownElement::new(markdown.clone(), style)
                // A finger can't hover for a code block's Copy, and a long press copies the
                // whole message.
                .when(self.is_touch(), |element| {
                    element.code_block_renderer(CodeBlockRenderer::Default {
                        copy_button_visibility: CopyButtonVisibility::AlwaysVisible,
                        wrap_button_visibility: WrapButtonVisibility::Hidden,
                        border: false,
                    })
                })
                .on_code_span_link(move |span, _| {
                    (!is_tool_answer && is_file(span)).then(|| span.to_string().into())
                })
                .image_resolver(move |dest_url, _| {
                    Some(match classify_markdown_image(dest_url)? {
                        // A page a tool read is its text: its pictures would each be a request
                        // to its site.
                        MarkdownImageSource::Web(_) if is_tool_answer => return None,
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
                            entry: key.0,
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
                    let loaded = load_image(&image.source, window, cx);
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
                        .update(cx, |this, cx| {
                            let file = url.filter(|_| id.is_none() && !is_tool_answer);
                            this.hover_file_link(key, file, position, cx);
                            this.hover_image_link(key, id, position, cx)
                        })
                        .ok();
                })
                .on_context_menu({
                    let view = cx.weak_entity();
                    move |request, window, cx| {
                        view.update(cx, |this, cx| {
                            this.deploy_message_menu(markdown.clone(), request, window, cx);
                        })
                        .ok();
                    }
                })
                .on_url_click(move |url, _, cx| match AttachmentId::from_uri(&url) {
                    Some(id) => {
                        clicked
                            .update(cx, |this, cx| {
                                // The viewer goes through all of a user's message's images.
                                let thread = this.thread.read(cx);
                                let mut ids = match thread.entries().get(key.0) {
                                    Some(Entry::UserMessage(text)) => message_images(text),
                                    Some(_) => Vec::new(),
                                    // One waiting for its workspace.
                                    None => thread
                                        .workspace_setup()
                                        .map(|setup| message_images(&setup.message))
                                        .unwrap_or_default(),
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
                    None if is_tool_answer => {
                        if opens_in_browser(&url) {
                            cx.open_url(&url);
                        }
                    }
                    None => {
                        clicked
                            .update(cx, |this, cx| {
                                // What opens beside the thread moves the link from under it.
                                this.hovered_file = None;
                                cx.notify();
                                this.open_link(&url, cx)
                            })
                            .ok();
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

/// Whether a link goes to a page or a mail, rather than to a file.
pub(super) fn opens_in_browser(url: &str) -> bool {
    ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| url.starts_with(scheme))
}

/// An image in a message's markdown as t3code draws one: at its own size up to 30rem, in a
/// thin border, opening whole in the viewer on click. While it loads it holds a 16:9 slot, and
/// one that can't load is a chip saying so.
fn render_markdown_image(
    key: MarkdownKey,
    image: MarkdownImage,
    loaded: Option<Result<Arc<RenderImage>, ImageCacheError>>,
    view: WeakEntity<AgentView>,
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let name = format!("markdown-image-{}-{}-{}", key.0, key.1, image.source_offset);
    let alt_text = image.alt_text.filter(|alt| !alt.trim().is_empty());
    match loaded {
        Some(Err(_)) => {
            let label = match &alt_text {
                Some(alt) => format!("Image unavailable · {alt}"),
                None => "Image unavailable".to_string(),
            };
            render_unavailable_image(label, cx)
                .debug_selector(move || name)
                .mr_1()
                .mb_1()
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
        Some(Ok(render_image)) => {
            let file_name = Path::new(image.dest_url.as_ref())
                .file_name()
                .map(|name| SharedString::from(name.to_string_lossy().into_owned()));
            let viewed = ViewedImage {
                source: image.source,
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
                    FittedImage::new(ImageSource::Render(render_image), MARKDOWN_IMAGE_SIZE)
                        .map_image(|image| {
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
    let fence = "`".repeat(longest_backtick_run(text).max(2) + 1);
    let text = text.strip_suffix('\n').unwrap_or(text);
    Cow::Owned(format!("{fence}\n{text}\n{fence}"))
}

/// A tool's output while it still streams, fenced like [`as_code_block`] but left open: ending
/// the document closes the fence, so it shows the same, and the next chunk appends after what
/// was already parsed instead of moving the closing fence. The closed form replaces it when
/// the call ends.
pub(super) fn as_streaming_code_block(text: &str) -> Cow<'_, str> {
    if text.trim().is_empty() || is_code_block(text) {
        return Cow::Borrowed(text);
    }
    let fence = "`".repeat(longest_backtick_run(text).max(2) + 1);
    Cow::Owned(format!("{fence}\n{text}"))
}

/// The longest run of backticks in `text`. A long thread's tool outputs add up to megabytes,
/// all fenced as its view opens, so this jumps from backtick to backtick rather than looking
/// at every character.
fn longest_backtick_run(text: &str) -> usize {
    let mut longest = 0;
    let mut run_start = 0;
    let mut run_end = usize::MAX;
    for (index, _) in text.match_indices('`') {
        if index != run_end {
            run_start = index;
        }
        run_end = index + 1;
        longest = longest.max(run_end - run_start);
    }
    longest
}

/// Whether the text is a single fenced code block: its first line opens one, and the first line
/// to close it is its last.
fn is_code_block(text: &str) -> bool {
    let text = text.trim();
    // Most output doesn't open a fence: it's answered without going through its lines.
    if !text.starts_with("```") {
        return false;
    }
    let lines: Vec<&str> = text.lines().collect();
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

/// A reply's body text, t3code's (#24865 "Chat text is at 90%"): bold text and headings at the
/// full text color lead it.
const REPLY_TEXT_OPACITY: f32 = 0.9;
/// Inline code to the text around it, t3code's `font-size: 0.85em`.
const INLINE_CODE_SCALE: f32 = 0.85;
/// The text's share of inline code's fill, as agentZ's quiet fills (`theme_colors`).
const INLINE_CODE_FILL: f32 = 0.08;
/// A code block's corners, t3code's `rounded-lg`.
const CODE_BLOCK_RADIUS: Pixels = px(8.);

/// The messages' markdown, with t3code's chat hierarchy (`.chat-markdown` in its
/// `apps/web/src/index.css`): bold text and headings semibold at the full text color, inline
/// code a size down on a soft fill with no border, code blocks with 8 px corners, and tables at
/// the body's size with t3code's cell padding (#25251).
pub(crate) fn chat_style(window: &Window, cx: &App) -> MarkdownStyle {
    let colors = cx.theme().colors();
    let mut style = MarkdownStyle::themed(MarkdownFont::Agent, window, cx);
    style.strong.font_weight = Some(FontWeight::SEMIBOLD);
    style.strong.color = Some(colors.text);
    style.heading.text.font_weight = Some(FontWeight::SEMIBOLD);
    style.heading.text.color = Some(colors.text);
    let body_size = style.base_text_style.font_size.to_pixels(window.rem_size());
    style.inline_code.font_size = Some((body_size * INLINE_CODE_SCALE).into());
    style.inline_code.color = Some(colors.text);
    style.inline_code.background_color = Some(colors.text.opacity(INLINE_CODE_FILL));
    let radius = Some(AbsoluteLength::Pixels(CODE_BLOCK_RADIUS));
    let corners = &mut style.code_block.corner_radii;
    corners.top_left = radius;
    corners.top_right = radius;
    corners.bottom_left = radius;
    corners.bottom_right = radius;
    // Lines are `border` (AGENTS.md), as t3code's `pre` has its `--contrast-border`.
    style.code_block.border_color = Some(colors.border);
    // t3code's `th, td { padding: 0.45rem 0.75rem }`.
    style.table_cell_padding = point(px(12.), px(7.));
    if crate::responsive::is_phone(window) {
        // A narrow thread keeps long lines scrolling sideways inside the card; the smaller mono
        // leaves more of them in view (`design/mobile-view`, topic 7 A).
        style.code_block.text.font_size = Some(rems_from_px(12_f32).into());
    }
    style
}

/// An agent's reply: the chat's markdown with its body text at 90%.
pub(super) fn reply_style(window: &Window, cx: &App) -> MarkdownStyle {
    let mut style = chat_style(window, cx);
    style.base_text_style.color = style.base_text_style.color.opacity(REPLY_TEXT_OPACITY);
    style
}

/// Prose a tool gave back (a fetched page's notes, findings, a plan): markdown in the
/// thread's own font, a size down from the agent's messages.
pub(super) fn prose_style(window: &Window, cx: &App) -> MarkdownStyle {
    let mut style = MarkdownStyle::themed(MarkdownFont::Agent, window, cx);
    style.base_text_style.font_size = rems_from_px(13_f32).into();
    style.base_text_style.line_height = rems_from_px(20_f32).into();
    style.strong.font_weight = Some(FontWeight::SEMIBOLD);
    style.heading.text.font_weight = Some(FontWeight::SEMIBOLD);
    style
}
