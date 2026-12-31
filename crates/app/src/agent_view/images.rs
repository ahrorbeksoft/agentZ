//! Images in the conversation and composer: tool calls' and messages' images, those a turn
//! viewed, the viewer with its markup, and hover previews.

use std::ops::Range;
use std::path::{Path, PathBuf};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::attachments::{AttachmentId, MAX_ATTACHMENT_SIZE};
use agentz_protocol::thread::{Entry, ToolCall};
use agentz_protocol::{Request, Response};
use anyhow::Context as _;
use gpui::{
    Anchor, AnyElement, App, Context, DismissEvent, Focusable, ImageSource, ObjectFit, Pixels,
    Point, Window, anchored, deferred, img,
};
use text_input::{ChipId, ChipPreview, FittedImage};
use ui::prelude::*;
use util::ResultExt as _;

use crate::attachment_image::{
    AttachmentImage, FileImage, ImageViewer, ViewedImage, is_loading, load_image,
    render_hover_preview,
};
use crate::image_markup::{
    Mark, MarkedImage, MarkupEvent, draw_marks, marked_image, remember_marked_image,
};
use crate::mention_menu::Mention;
use crate::sizes::format_size;
use crate::status_marks::render_failed_icon;
use crate::tool_calls;

use super::attachments::encode_base64;
use super::generated_images::{GENERATED_IMAGE_SIZE, generates_image, saved_pictures};
use super::work_groups::is_work;
use super::{AgentView, ImagePlace, MarkdownKey};

/// The most an image in a tool call's output takes, as Zed's `max_w_96` and `max_h_96`.
pub(super) const TOOL_IMAGE_SIZE: gpui::Size<Pixels> = gpui::Size {
    width: px(384.),
    height: px(384.),
};
/// t3code's thumbnails of a message's images, cropped to fill.
pub(super) const MESSAGE_IMAGE_SIZE: gpui::Size<Pixels> = gpui::Size {
    width: px(100.),
    height: px(75.),
};
/// The most an image the agent viewed takes under its work group's line, t3code's 10rem high.
const VIEWED_IMAGE_SIZE: gpui::Size<Pixels> = gpui::Size {
    width: px(480.),
    height: px(160.),
};
/// The extensions of the image files a tool can open, which then show as viewed.
const IMAGE_FILE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "svg", "bmp", "ico", "tiff", "avif",
];

/// An image of `size` fitted in `max` keeping its shape, as [`FittedImage`] draws it once
/// it's loaded: the server's thumbnails are larger than `max`, so they fit to the same size.
fn fitted_size(
    size: agentz_protocol::thread::ImageSize,
    max: gpui::Size<Pixels>,
) -> gpui::Size<Pixels> {
    let (width, height) = (px(size.width.max(1) as f32), px(size.height.max(1) as f32));
    let scale = (max.width / width).min(max.height / height).min(1.);
    gpui::size(width * scale, height * scale)
}

/// t3code's chip for an image that can't load, in the image's place.
pub(super) fn render_unavailable_image(label: String, cx: &App) -> Div {
    let colors = cx.theme().colors();
    h_flex()
        .px_2()
        .py_1()
        .gap_1p5()
        .rounded_md()
        .border_1()
        .border_color(colors.border)
        .bg(colors.element_background)
        .child(render_failed_icon().size(IconSize::XSmall))
        .child(Label::new(label).size(LabelSize::Small).color(Color::Muted))
}

/// An image link in a message under the mouse, whose thumbnail shows above it.
pub(super) struct HoveredImage {
    pub(super) key: MarkdownKey,
    pub(super) id: AttachmentId,
    /// Where the mouse first came onto the link, so the preview stays put on it.
    pub(super) position: Point<Pixels>,
}

/// An image in the composer the viewer opened on, which it can mark up: its chip, the image as
/// it was pasted, and the marks a copy of it has drawn in.
pub(super) struct ComposerImage {
    chip: ChipId,
    original: AttachmentId,
    marks: Vec<Mark>,
}

impl AgentView {
    /// t3code's viewed images at the end of a run: the distinct images its tools opened, in
    /// the order they did. A click opens one in the viewer, with the others to go through.
    pub(super) fn render_viewed_images(
        &self,
        steps: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let header = steps.start;
        let mut images = viewed_work_images(&self.thread.read(cx).entries()[steps]);
        if images.iter().any(|image| image.is_generated) && self.reply_has_pictures(header, cx) {
            images.retain(|image| !image.is_generated);
        }
        self.render_work_images(header, header, images, false, window, cx)
    }

    /// The images of the work from the entry `start` on, in the row of the entry `header`:
    /// under the reply that has them, or under the work.
    pub(super) fn render_work_images(
        &self,
        header: usize,
        start: usize,
        images: Vec<WorkImage>,
        in_reply: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if images.is_empty() {
            return None;
        }
        let kind = if in_reply { "generated" } else { "viewed" };
        let machine = self.client.read(cx).machine();
        let thread_id = self.thread_id;
        let source = |image: &WorkImage, thumbnail: bool| match &image.source {
            WorkImageSource::Attachment(id) => {
                let image = AttachmentImage {
                    machine,
                    thread_id,
                    id: id.clone(),
                };
                if thumbnail {
                    image.thumbnail()
                } else {
                    image.original()
                }
            }
            WorkImageSource::File(path) => {
                let image = FileImage {
                    machine,
                    thread_id,
                    path: path.clone(),
                    entry: start + image.step,
                };
                if thumbnail {
                    image.thumbnail()
                } else {
                    image.original()
                }
            }
        };
        // The viewer goes through those already opened.
        let viewed: Vec<ViewedImage> = images
            .iter()
            .filter(|image| !image.pending)
            .map(|image| ViewedImage {
                source: source(image, false),
                name: image.name.clone(),
            })
            .collect();
        let colors = cx.theme().colors();
        let (border, background) = (colors.border, colors.element_background);
        let mut viewer_index = 0;
        let mut thumbnails = Vec::with_capacity(images.len());
        for (index, image) in images.iter().enumerate() {
            let name = format!("{kind}-image-{header}-{index}");
            let frame = div()
                .id(SharedString::from(name.clone()))
                .debug_selector(move || name)
                .flex_none()
                .rounded_md()
                .border_1()
                .border_color(border)
                .overflow_hidden();
            let placeholder = |frame: gpui::Stateful<Div>, icon: Icon| {
                frame
                    .size(px(64.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(background)
                    .child(icon)
                    .into_any_element()
            };
            if image.pending {
                // A running tool is still opening it, so its file may not be there yet.
                let icon = Icon::new(IconName::Image)
                    .size(IconSize::Small)
                    .color(Color::Muted);
                thumbnails.push(placeholder(frame, icon));
                continue;
            }
            let max_size = if image.is_generated {
                GENERATED_IMAGE_SIZE
            } else {
                VIEWED_IMAGE_SIZE
            };
            let thumbnail = source(image, !image.is_generated);
            let shown = viewer_index;
            viewer_index += 1;
            let place = if in_reply {
                ImagePlace::Generated(index)
            } else {
                ImagePlace::Viewed(index)
            };
            match load_image(&thumbnail, window, cx) {
                None => {
                    self.loading_images
                        .borrow_mut()
                        .insert((header, place), thumbnail.clone());
                    // Its size is only known once it's here: a slot as tall as most images take,
                    // so the conversation doesn't jump open under the image as it loads.
                    let slot = if image.is_generated {
                        max_size
                    } else {
                        gpui::size(max_size.height * (16. / 9.), max_size.height)
                    };
                    thumbnails.push(
                        frame
                            .bg(background)
                            .child(div().w(slot.width).h(slot.height))
                            .into_any_element(),
                    );
                }
                Some(Err(_)) => {
                    thumbnails.push(placeholder(frame, render_failed_icon()));
                }
                Some(Ok(loaded)) => {
                    let viewed = viewed.clone();
                    thumbnails.push(
                        frame
                            .cursor_zoom_in()
                            .child(
                                FittedImage::new(ImageSource::Render(loaded), max_size)
                                    .map_image(|image| image.rounded(px(5.))),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.view_images(viewed.clone(), shown, cx)
                            }))
                            .into_any_element(),
                    );
                }
            }
        }
        Some(
            h_flex()
                .debug_selector(move || format!("{kind}-images-{header}"))
                .flex_wrap()
                .items_start()
                .gap_2()
                .pt_1()
                .px_0p5()
                .children(thumbnails)
                .into_any_element(),
        )
    }

    /// An image a tool gave back, at most Zed's size, in a thin border; a click opens it whole
    /// in the viewer, with the tool call's other images.
    pub(super) fn render_tool_image(
        &self,
        entry_index: usize,
        tool_call: &ToolCall,
        image_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let thumbnail = self
            .attachment_image(tool_call.images[image_index].clone(), cx)
            .thumbnail();
        let size = tool_call.image_sizes.get(image_index).copied().flatten();
        let loaded = load_image(&thumbnail, window, cx);
        if loaded.is_none() {
            self.loading_images.borrow_mut().insert(
                (entry_index, ImagePlace::Tool(image_index)),
                thumbnail.clone(),
            );
        }
        let images = tool_call.images.clone();
        let file_name: Option<SharedString> = tool_calls::file_path(tool_call)
            .and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned().into()));
        // What it is, dim under it: "cart.png · 1280 × 800 · 212 KB".
        let caption = {
            let mut parts: Vec<String> = file_name.iter().map(ToString::to_string).collect();
            if let Some(size) = size {
                parts.push(format!("{} × {}", size.width, size.height));
                parts.push(format_size(size.bytes));
            }
            (!parts.is_empty()).then(|| parts.join(" · "))
        };
        let name = format!("tool-image-{entry_index}-{image_index}");
        let caption_name = format!("tool-image-caption-{entry_index}-{image_index}");
        let image = match loaded {
            Some(Err(_)) => render_unavailable_image("Image unavailable".to_string(), cx)
                .debug_selector(move || name)
                .into_any_element(),
            None => {
                let colors = cx.theme().colors();
                // Holds the room the image will take, as its size is known, or else a markdown
                // image's 16:9 slot, so the conversation doesn't jump open as it loads.
                let slot = size.map_or(
                    gpui::size(TOOL_IMAGE_SIZE.width, TOOL_IMAGE_SIZE.width * (9. / 16.)),
                    |size| fitted_size(size, TOOL_IMAGE_SIZE),
                );
                div()
                    .id(SharedString::from(name.clone()))
                    .debug_selector(move || name)
                    .rounded_md()
                    .border_1()
                    .border_color(colors.border)
                    .overflow_hidden()
                    .bg(colors.element_background)
                    .child(div().w(slot.width).h(slot.height))
                    .into_any_element()
            }
            Some(Ok(loaded)) => {
                let colors = cx.theme().colors();
                div()
                    .id(SharedString::from(name.clone()))
                    .debug_selector(move || name)
                    .rounded_md()
                    .border_1()
                    .border_color(colors.border)
                    .overflow_hidden()
                    .cursor_zoom_in()
                    .child(
                        FittedImage::new(ImageSource::Render(loaded), TOOL_IMAGE_SIZE)
                            .map_image(|image| image.rounded(px(5.))),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let images = this.viewed_images(&images, file_name.clone(), cx);
                        this.view_images(images, image_index, cx);
                    }))
                    .into_any_element()
            }
        };
        v_flex()
            .gap_1()
            .child(h_flex().child(image))
            .children(caption.map(|caption| {
                let colors = cx.theme().colors();
                div()
                    .debug_selector(move || caption_name)
                    .font_ui(cx)
                    .text_size(rems_from_px(12_f32))
                    .text_color(colors.text_placeholder)
                    .child(caption)
            }))
            .into_any_element()
    }

    /// A message's images side by side as t3code's thumbnails, two to a row, each opening the
    /// viewer with the message's other images.
    pub(super) fn render_message_images(
        &self,
        entry_index: usize,
        images: &[AttachmentId],
        shown: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = cx.theme().colors();
        let (border, background) = (colors.border, colors.element_background);
        let thumbnails = shown.map(|image_index| {
            let thumbnail = self
                .attachment_image(images[image_index].clone(), cx)
                .thumbnail();
            let source = match load_image(&thumbnail, window, cx) {
                Some(Ok(loaded)) => ImageSource::Render(loaded),
                _ => thumbnail,
            };
            let images = images.to_vec();
            let name = format!("message-image-{entry_index}-{image_index}");
            div()
                .id(SharedString::from(name.clone()))
                .debug_selector(move || name)
                .flex_none()
                .w(MESSAGE_IMAGE_SIZE.width)
                .h(MESSAGE_IMAGE_SIZE.height)
                .rounded_lg()
                .border_1()
                .border_color(border)
                .bg(background)
                .overflow_hidden()
                .cursor_zoom_in()
                .child(
                    img(source)
                        .size_full()
                        .rounded(px(7.))
                        .object_fit(ObjectFit::Cover),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let images = this.viewed_images(&images, None, cx);
                    this.view_images(images, image_index, cx);
                }))
        });
        h_flex()
            .flex_wrap()
            .gap_2()
            .max_w(MESSAGE_IMAGE_SIZE.width * 2. + px(8.))
            .children(thumbnails)
    }

    /// An image kept for this thread, on its machine.
    pub(super) fn attachment_image(&self, id: AttachmentId, cx: &App) -> AttachmentImage {
        AttachmentImage {
            machine: self.client.read(cx).machine(),
            thread_id: self.thread_id,
            id,
        }
    }

    /// Measures again the rows whose images were drawn before they loaded. A row
    /// above the view keeps the height it was measured at, and the conversation would jump as
    /// it scrolls into view. The view is told when each image it drew has loaded.
    pub(super) fn remeasure_loaded_images(&mut self, window: &mut Window, cx: &mut App) {
        let mut loading = self.loading_images.borrow_mut();
        if loading.is_empty() {
            return;
        }
        let mut loaded = Vec::new();
        loading.retain(|(entry_index, _), source| {
            let is_loading = is_loading(source, window, cx);
            if !is_loading {
                loaded.push(*entry_index);
            }
            is_loading
        });
        drop(loading);
        for entry_index in loaded {
            self.remeasure_entry(entry_index);
        }
    }

    /// This thread's images as the viewer shows them, whole, under `name` or "Image": nothing
    /// keeps the name of an image pasted or given back.
    pub(super) fn viewed_images(
        &self,
        ids: &[AttachmentId],
        name: Option<SharedString>,
        cx: &App,
    ) -> Vec<ViewedImage> {
        let name = name.unwrap_or_else(|| "Image".into());
        ids.iter()
            .map(|id| ViewedImage {
                source: self.attachment_image(id.clone(), cx).original(),
                name: name.clone(),
            })
            .collect()
    }

    /// Opens the image viewer at `images[index]` at the next render, which has the window to
    /// focus it in.
    pub(super) fn view_images(
        &mut self,
        images: Vec<ViewedImage>,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        self.hovered_image = None;
        self.pending_image_viewer = Some((images, index, None));
        cx.notify();
    }

    /// Opens a composer chip's image in the viewer, which can mark it up. A marked-up image
    /// opens as its original under the marks, to change or revert.
    pub(super) fn view_composer_image(
        &mut self,
        chip: ChipId,
        id: AttachmentId,
        cx: &mut Context<Self>,
    ) {
        let marked = self
            .marked_chips
            .get(&chip)
            .cloned()
            .or_else(|| marked_image(&self.attachment_image(id.clone(), cx), cx));
        let (original, marks) = match marked {
            Some(marked) => (marked.original, marked.marks),
            None => (id, Vec::new()),
        };
        let images = self.viewed_images(std::slice::from_ref(&original), None, cx);
        self.hovered_image = None;
        self.pending_image_viewer = Some((
            images,
            0,
            Some(ComposerImage {
                chip,
                original,
                marks,
            }),
        ));
        cx.notify();
    }

    pub(super) fn open_image_viewer(
        &mut self,
        images: Vec<ViewedImage>,
        index: usize,
        composer_image: Option<ComposerImage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let marks = composer_image.as_ref().map(|image| image.marks.clone());
        let first = images.first().cloned();
        let viewer = cx.new(|cx| match (marks, first) {
            (Some(marks), Some(image)) => ImageViewer::new_for_markup(image, marks, window, cx),
            _ => ImageViewer::new(images, index, window, cx),
        });
        let mut subscriptions =
            vec![
                cx.subscribe_in(&viewer, window, |this, _, _: &DismissEvent, window, cx| {
                    this.image_viewer = None;
                    window.focus(&this.focus_handle(cx), cx);
                    cx.notify();
                }),
            ];
        if let Some(ComposerImage { chip, original, .. }) = composer_image {
            subscriptions.push(
                cx.subscribe(
                    &viewer,
                    move |this, _, event: &MarkupEvent, cx| match event {
                        MarkupEvent::Done(marks) => {
                            this.apply_marks(chip, original.clone(), marks.clone(), cx)
                        }
                        MarkupEvent::Revert => this.revert_marks(chip, original.clone(), cx),
                    },
                ),
            );
        }
        self.image_viewer = Some((viewer, subscriptions));
    }

    /// Done on a composer's image: its chip shows a pencil, and keeps the marks to draw in as
    /// the message is sent.
    pub(super) fn apply_marks(
        &mut self,
        chip: ChipId,
        original: AttachmentId,
        marks: Vec<Mark>,
        cx: &mut Context<Self>,
    ) {
        if marks.is_empty() {
            self.revert_marks(chip, original, cx);
            return;
        }
        self.set_chip_image(chip, original.clone(), IconName::Pencil, cx);
        self.marked_chips
            .insert(chip, MarkedImage { original, marks });
        cx.notify();
    }

    /// Revert to Original: the chip sends the image as it was pasted again.
    fn revert_marks(&mut self, chip: ChipId, original: AttachmentId, cx: &mut Context<Self>) {
        self.marked_chips.remove(&chip);
        self.set_chip_image(chip, original, IconName::Image, cx);
        cx.notify();
    }

    fn set_chip_image(
        &mut self,
        chip: ChipId,
        id: AttachmentId,
        icon: IconName,
        cx: &mut Context<Self>,
    ) {
        let preview = ChipPreview::Image(self.attachment_image(id.clone(), cx).thumbnail());
        self.composer.update(cx, |composer, cx| {
            composer.set_chip_look(chip, icon.path().into(), preview, cx)
        });
        self.set_mention(chip, Mention::Image(id), cx);
        self.save_unsent_text(cx);
    }

    /// Draws a chip's marks into a copy of its image, which the thread's server keeps, and
    /// which the chip then sends. The copy remembers its original and marks, so a message put
    /// back in the composer can still be marked up again or reverted.
    pub(super) fn draw_marked_image(
        &mut self,
        chip: ChipId,
        marked: MarkedImage,
        cx: &mut Context<Self>,
    ) {
        let client = self.client.clone();
        let thread_id = self.thread_id;
        let svg_renderer = cx.svg_renderer();
        let original = marked.original.clone();
        let marks = marked.marks.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = async {
                let response = client
                    .read_with(cx, |client, _| {
                        client.request(Request::Attachment {
                            thread_id,
                            id: original,
                            thumbnail: false,
                        })
                    })
                    .await?;
                let Response::AttachmentData(data) = response else {
                    anyhow::bail!("unexpected response: {response:?}");
                };
                let data = cx
                    .background_spawn(async move {
                        use base64::Engine as _;
                        let bytes = base64::engine::general_purpose::STANDARD
                            .decode(data.data)
                            .context("decoding the image")?;
                        let png = draw_marks(&bytes, &marks, &svg_renderer)?;
                        anyhow::ensure!(
                            png.len() <= MAX_ATTACHMENT_SIZE,
                            "it's larger than {} MB",
                            MAX_ATTACHMENT_SIZE >> 20
                        );
                        Ok(encode_base64(&png))
                    })
                    .await?;
                // Not `send`, which would write the whole request into its log line.
                let response = client
                    .read_with(cx, |client, _| {
                        client.request(Request::AddAttachment {
                            thread_id,
                            mime_type: "image/png".to_string(),
                            data,
                        })
                    })
                    .await?;
                match response {
                    Response::Attachment(id) => Ok(id),
                    response => Err(anyhow::anyhow!("unexpected response: {response:?}")),
                }
            }
            .await;
            this.update(cx, |this, cx| this.marks_drawn(chip, marked, result, cx))
                .log_err();
        });
        self.uploads.insert(chip, task);
    }

    fn marks_drawn(
        &mut self,
        chip: ChipId,
        marked: MarkedImage,
        result: anyhow::Result<AttachmentId>,
        cx: &mut Context<Self>,
    ) {
        // Its chip was deleted meanwhile.
        if self.uploads.remove(&chip).is_none() {
            return;
        }
        match result {
            Ok(id) => {
                remember_marked_image(self.attachment_image(id.clone(), cx), marked, cx);
                self.set_mention(chip, Mention::Image(id), cx);
                self.note_arrivals(cx);
                if self.send_after_uploads && self.uploads.is_empty() {
                    self.send_after_uploads = false;
                    self.send_message(cx);
                }
            }
            Err(error) => {
                self.send_after_uploads = false;
                self.marked_chips.insert(chip, marked);
                self.stop_remaking(cx);
                self.attachment_failed(format!("Couldn't mark up the image: {error:#}"), cx);
            }
        }
        cx.notify();
    }

    pub(super) fn render_image_viewer(&self) -> Option<AnyElement> {
        let (viewer, _) = self.image_viewer.as_ref()?;
        Some(
            deferred(
                anchored()
                    .position(gpui::point(px(0.), px(0.)))
                    .child(viewer.clone()),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }

    /// The thumbnail of the image link under the mouse, above where the mouse came onto it.
    pub(super) fn render_image_hover(&self, cx: &App) -> Option<AnyElement> {
        let hovered = self.hovered_image.as_ref()?;
        let image = self.attachment_image(hovered.id.clone(), cx);
        Some(
            deferred(
                anchored()
                    .position(hovered.position - gpui::point(px(0.), px(8.)))
                    .anchor(Anchor::BottomLeft)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        div()
                            .debug_selector(|| "image-hover-preview".into())
                            .child(render_hover_preview(image.thumbnail(), cx)),
                    ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

/// Where an image a turn's work viewed is: kept for the thread, or a file on its machine.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum WorkImageSource {
    Attachment(AttachmentId),
    /// As the tool named it: absolute, or in the folder the thread works in.
    File(String),
}

/// An image a turn's work viewed (t3code's `ViewedImage`).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct WorkImage {
    pub(super) source: WorkImageSource,
    pub(super) name: SharedString,
    /// The last of the entries that viewed it, counted from the first of them.
    pub(super) step: usize,
    /// The agent made it.
    pub(super) is_generated: bool,
    /// Only tools still running opened it, so its file may not be there yet.
    pub(super) pending: bool,
}

pub(super) fn is_image_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            IMAGE_FILE_EXTENSIONS
                .iter()
                .any(|image| extension.eq_ignore_ascii_case(image))
        })
}

/// The image files a tool call opened: those a read names, or those another tool points to.
/// One that changes files only wrote them.
fn viewed_image_files(tool_call: &ToolCall) -> Vec<PathBuf> {
    let changes_files = matches!(
        tool_call.kind,
        acp::ToolKind::Edit | acp::ToolKind::Delete | acp::ToolKind::Move
    ) || !tool_call.diffs.is_empty();
    if changes_files {
        return Vec::new();
    }
    let read = matches!(tool_call.kind, acp::ToolKind::Read)
        .then(|| tool_calls::file_path(tool_call))
        .flatten();
    read.into_iter()
        .chain(tool_call.locations.iter().cloned())
        .filter(|path| is_image_file(path))
        .collect()
}

/// The distinct images a turn's work viewed, in the order it did, as t3code's
/// `workEntriesViewedImages`: those its tools gave back, and the image files they read. A
/// failed or stopped tool viewed nothing.
pub(super) fn viewed_work_images(entries: &[Entry]) -> Vec<WorkImage> {
    let mut images: Vec<WorkImage> = Vec::new();
    let mut add =
        |source: WorkImageSource,
         name: SharedString,
         step: usize,
         pending: bool,
         is_generated: bool| match images.iter_mut().find(|image| image.source == source) {
            Some(image) => {
                if !pending {
                    image.step = step;
                }
                image.pending &= pending;
            }
            None => images.push(WorkImage {
                source,
                name,
                step,
                is_generated,
                pending,
            }),
        };
    let file_name = |path: &Path| -> Option<SharedString> {
        Some(path.file_name()?.to_string_lossy().into_owned().into())
    };
    for (step, entry) in entries.iter().enumerate() {
        let Entry::ToolCall(tool_call) = entry else {
            continue;
        };
        if !is_work(entry)
            || tool_call.stopped
            || matches!(tool_call.status, acp::ToolCallStatus::Failed)
        {
            continue;
        }
        let is_generated = generates_image(tool_call);
        // A read of an image gives it back, which is then the image it viewed.
        if !tool_call.images.is_empty() {
            let name = tool_calls::file_path(tool_call)
                .as_deref()
                .and_then(file_name)
                .unwrap_or_else(|| "Image".into());
            for id in &tool_call.images {
                add(
                    WorkImageSource::Attachment(id.clone()),
                    name.clone(),
                    step,
                    false,
                    is_generated,
                );
            }
            continue;
        }
        let saved = is_generated.then(|| saved_pictures(tool_call));
        let files = viewed_image_files(tool_call).into_iter();
        for path in files.chain(saved.into_iter().flatten()) {
            let name = file_name(&path).unwrap_or_else(|| "Image".into());
            add(
                WorkImageSource::File(path.to_string_lossy().into_owned()),
                name,
                step,
                tool_call.is_running(),
                is_generated,
            );
        }
    }
    images
}
