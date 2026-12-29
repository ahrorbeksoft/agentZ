//! Images kept by a thread's server ([`agentz_protocol::attachments`]) and image files on its
//! machine, fetched from it to show: a thumbnail on hover, and the original in a viewer over the
//! whole window, as t3code's expanded image preview.

mod copy_image;
mod image_viewer;

pub(crate) use image_viewer::{
    CLICK_ZOOM, DRAG_DISTANCE, ImageViewer, MAX_ZOOM, Press, ViewedImage, ViewerLayout,
    wheel_growth,
};

use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::{Request, Response};
use anyhow::{Context as _, anyhow};
use base64::Engine as _;
use gpui::{
    App, Asset, Entity, ImageCacheError, ImageFormat, ImageSource, ImgResourceLoader, KeyBinding,
    RenderImage, Resource, SharedUri, Window,
};
use projects::ThreadId;
use text_input::{CHIP_IMAGE_PREVIEW_SIZE, FittedImage, secondary};
use ui::prelude::*;

use crate::image_assets::{ImageAssetKey, note_image_asset};
use crate::image_markup::MARKUP_TEXT_KEY_CONTEXT;
use crate::machines::{MachineId, Machines};
use crate::quick_loading::loading_ring;
use crate::server_client::ServerClient;

pub(crate) const VIEWER_KEY_CONTEXT: &str = "ImageViewer";
/// In the viewer's key context while a label or note is typed on the image, whose field takes
/// the keys the viewer otherwise has.
const TYPING_KEY_CONTEXT: &str = "typing";

gpui::actions!(
    image_viewer,
    [
        /// Shows the image before this one, or moves a zoomed image left.
        PreviousImage,
        /// Shows the image after this one, or moves a zoomed image right.
        NextImage,
        /// Moves a zoomed image up.
        PanUp,
        /// Moves a zoomed image down.
        PanDown,
        /// Zooms to 200%, or back to the whole image.
        ToggleZoom,
        /// Zooms in a step.
        ZoomIn,
        /// Zooms out a step.
        ZoomOut,
        /// Shows the whole image again.
        ZoomToFit,
        /// Undoes the last change to the image's marks.
        UndoMark,
        /// Does again the change to the marks last undone.
        RedoMark,
        /// Copies the image shown to the clipboard, as an image.
        CopyImage,
    ]
);

pub fn init(cx: &mut App) {
    let context = Some(VIEWER_KEY_CONTEXT);
    let not_typing = Some("ImageViewer && !typing");
    cx.bind_keys([
        KeyBinding::new("escape", menu::Cancel, context),
        KeyBinding::new("left", PreviousImage, context),
        KeyBinding::new("right", NextImage, context),
        KeyBinding::new("up", PanUp, not_typing),
        KeyBinding::new("down", PanDown, not_typing),
        KeyBinding::new("enter", ToggleZoom, not_typing),
        KeyBinding::new("space", ToggleZoom, not_typing),
        KeyBinding::new("=", ZoomIn, not_typing),
        KeyBinding::new("+", ZoomIn, not_typing),
        KeyBinding::new("-", ZoomOut, not_typing),
        KeyBinding::new("0", ZoomToFit, not_typing),
        KeyBinding::new(secondary!("z"), UndoMark, not_typing),
        KeyBinding::new(secondary!("shift-z"), RedoMark, not_typing),
        // While a label is typed, its field copies its text.
        KeyBinding::new(secondary!("c"), CopyImage, not_typing),
        KeyBinding::new("enter", menu::Confirm, Some(MARKUP_TEXT_KEY_CONTEXT)),
    ]);
}

/// An image kept for a thread, on the thread's machine.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct AttachmentImage {
    pub machine: MachineId,
    pub thread_id: ThreadId,
    pub id: AttachmentId,
}

impl AttachmentImage {
    /// A copy that fits a hover preview, which the server makes so a large image isn't sent
    /// whole.
    pub fn thumbnail(&self) -> ImageSource {
        self.source(true)
    }

    pub fn original(&self) -> ImageSource {
        self.source(false)
    }

    fn source(&self, thumbnail: bool) -> ImageSource {
        image_source(AttachmentRequest {
            machine: self.machine,
            thread_id: self.thread_id,
            image: RequestedImage::Attachment(self.id.clone()),
            thumbnail,
        })
    }
}

/// An image file on a thread's machine, which its agent's markdown names or a tool read:
/// absolute, from `~`, or in the folder the thread works in ([`Request::ImageFile`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FileImage {
    pub machine: MachineId,
    pub thread_id: ThreadId,
    pub path: String,
    /// The entry of the conversation that shows it. An agent writes a file again under the
    /// same name, so each asks for the file anew instead of showing an earlier one's picture.
    pub entry: usize,
}

impl FileImage {
    /// A thumbnail sized for conversation strips and hover previews, so full-resolution
    /// screenshots on disk don't fill the decoded image cache.
    pub fn thumbnail(&self) -> ImageSource {
        self.source(true)
    }

    pub fn original(&self) -> ImageSource {
        self.source(false)
    }

    fn source(&self, thumbnail: bool) -> ImageSource {
        image_source(AttachmentRequest {
            machine: self.machine,
            thread_id: self.thread_id,
            image: RequestedImage::File {
                path: self.path.clone(),
                entry: self.entry,
            },
            thumbnail,
        })
    }
}

fn image_source(request: AttachmentRequest) -> ImageSource {
    ImageSource::Custom(Arc::new(move |window, cx| {
        let result = window.use_asset::<AttachmentLoader>(&request, cx)?;
        match result {
            Ok(image) => {
                note_image_asset(ImageAssetKey::Attachment(request.clone()), &image, cx);
                Some(Ok(image))
            }
            Err(failure) => {
                if failure.is_worth_retrying(request.machine, cx) {
                    cx.remove_asset::<AttachmentLoader>(&request);
                }
                Some(Err(failure.error))
            }
        }
    }))
}

/// A web image, loaded as `img` loads it, but as a custom source, so its size can be read
/// once it's loaded ([`text_input::image_size`]).
pub(crate) fn web_image(uri: String) -> ImageSource {
    let resource = Resource::Uri(SharedUri::from(uri));
    ImageSource::Custom(Arc::new(move |window, cx| {
        let result = window.use_asset::<ImgResourceLoader>(&resource, cx)?;
        if let Ok(image) = &result {
            note_image_asset(ImageAssetKey::Web(resource.clone()), image, cx);
        }
        Some(result)
    }))
}

/// Where a markdown image's bytes come from, as t3code's `classifyMarkdownImageSource` sorts
/// them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MarkdownImageSource {
    Web(String),
    Attachment(AttachmentId),
    /// A path on the thread's machine, absolute, from `~`, or in the thread's folder.
    File(String),
}

/// Where the image a markdown image names is: on the web, kept for the thread, or a file on
/// its machine. Anything else (another scheme, a fragment) isn't an image to load.
pub(crate) fn classify_markdown_image(source: &str) -> Option<MarkdownImageSource> {
    let source = source.trim();
    if source.is_empty() || source.starts_with('#') || source.starts_with('?') {
        return None;
    }
    let lowercase = source.to_ascii_lowercase();
    if lowercase.starts_with("http://") || lowercase.starts_with("https://") {
        return Some(MarkdownImageSource::Web(source.to_string()));
    }
    if source.starts_with("//") {
        return Some(MarkdownImageSource::Web(format!("https:{source}")));
    }
    if let Some(id) = AttachmentId::from_uri(source) {
        return Some(MarkdownImageSource::Attachment(id));
    }
    if lowercase.starts_with("file:") {
        let path = crate::file_urls::to_path(&url::Url::parse(source).ok()?)?;
        return Some(MarkdownImageSource::File(
            path.to_string_lossy().into_owned(),
        ));
    }
    let path = source.split(['?', '#']).next().unwrap_or_default();
    let path = percent_encoding::percent_decode_str(path)
        .decode_utf8()
        .ok()?
        .into_owned();
    let has_scheme = path.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|character: char| character.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "+.-".contains(character))
    });
    if path.is_empty() || has_scheme {
        return None;
    }
    Some(MarkdownImageSource::File(path))
}

/// Fetches a custom image source once for this render: `None` while loading, `Some(Ok(..))`
/// once decoded, or `Some(Err(..))` if it failed. Callers pass the returned `Arc<RenderImage>`
/// via `ImageSource::Render` so layout and paint don't re-query the asset cache.
pub(crate) fn load_image(
    source: &ImageSource,
    window: &mut Window,
    cx: &mut App,
) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
    match source {
        ImageSource::Custom(load) => load(window, cx),
        ImageSource::Render(image) => Some(Ok(image.clone())),
        _ => None,
    }
}

/// Whether the image is still being fetched, so its size isn't known yet.
pub(crate) fn is_loading(source: &ImageSource, window: &mut Window, cx: &mut App) -> bool {
    match source {
        ImageSource::Custom(load) => load(window, cx).is_none(),
        _ => false,
    }
}

const IMAGE_LINK_OPENING: &str = "[@Image](";

/// A message's image links ([`AttachmentId::markdown_link`]), and where each is in it.
fn image_links(text: &str) -> Vec<(Range<usize>, AttachmentId)> {
    let mut links = Vec::new();
    let mut cursor = 0;
    while let Some(found) = text[cursor..].find(IMAGE_LINK_OPENING) {
        let start = cursor + found;
        let uri_start = start + IMAGE_LINK_OPENING.len();
        cursor = uri_start;
        let Some(length) = text[uri_start..].find(')') else {
            break;
        };
        if let Some(id) = AttachmentId::from_uri(&text[uri_start..uri_start + length]) {
            cursor = uri_start + length + 1;
            links.push((start..cursor, id));
        }
    }
    links
}

/// A piece of an agent's message as it shows: text, or images side by side.
#[derive(Debug, PartialEq)]
pub(crate) enum MessagePiece<'a> {
    Text(&'a str),
    Images(Vec<AttachmentId>),
}

/// An agent's message cut at its images, which show where they are: the text between them,
/// and the images that only spaces part together.
pub(crate) fn message_pieces(text: &str) -> Vec<MessagePiece<'_>> {
    let links = image_links(text);
    if links.is_empty() {
        return vec![MessagePiece::Text(text)];
    }
    let mut pieces = Vec::new();
    let mut text_start = 0;
    for (range, id) in links {
        let before = text[text_start..range.start].trim();
        if !before.is_empty() {
            pieces.push(MessagePiece::Text(before));
        }
        match pieces.last_mut() {
            Some(MessagePiece::Images(images)) => images.push(id),
            _ => pieces.push(MessagePiece::Images(vec![id])),
        }
        text_start = range.end;
    }
    let rest = text[text_start..].trim();
    if !rest.is_empty() {
        pieces.push(MessagePiece::Text(rest));
    }
    pieces
}

/// The message's text without its image links, for where images don't show.
pub(crate) fn without_image_links(text: &str) -> Cow<'_, str> {
    let links = image_links(text);
    if links.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut rest = String::new();
    let mut text_start = 0;
    for (range, _) in links {
        rest.push_str(&text[text_start..range.start]);
        text_start = range.end;
    }
    rest.push_str(&text[text_start..]);
    Cow::Owned(rest.trim().to_string())
}

/// Where a message's image links are, which show as chips rather than as their text.
pub(crate) fn image_link_ranges(text: &str) -> Vec<Range<usize>> {
    image_links(text)
        .into_iter()
        .map(|(range, _)| range)
        .collect()
}

/// The images a message links, in order.
pub(crate) fn message_images(text: &str) -> Vec<AttachmentId> {
    image_links(text).into_iter().map(|(_, id)| id).collect()
}

/// What copying an image's mention gives, as the composer's chip does.
const IMAGE_MENTION: &str = "@Image";

/// The message's text with each image link as `@Image`, as copying the composer's chip gives,
/// and where each is in the result.
pub(crate) fn with_image_names(text: &str) -> (String, Vec<(Range<usize>, AttachmentId)>) {
    let mut named = String::new();
    let mut images = Vec::new();
    let mut text_start = 0;
    for (range, id) in image_links(text) {
        named.push_str(&text[text_start..range.start]);
        let start = named.len();
        named.push_str(IMAGE_MENTION);
        images.push((start..named.len(), id));
        text_start = range.end;
    }
    named.push_str(&text[text_start..]);
    (named, images)
}

/// An image link drawn as the composer draws the image's mention: an outlined box with the
/// image icon.
pub(crate) fn image_chip(url: &str) -> Option<markdown::LinkChip> {
    AttachmentId::from_uri(url)?;
    Some(markdown::LinkChip {
        icon: IconName::Image.path().into(),
        label: "Image".into(),
        detail: None,
        look: Default::default(),
        copy_text: IMAGE_MENTION.into(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct AttachmentRequest {
    machine: MachineId,
    thread_id: ThreadId,
    image: RequestedImage,
    thumbnail: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum RequestedImage {
    Attachment(AttachmentId),
    File { path: String, entry: usize },
}

impl RequestedImage {
    fn name(&self) -> &str {
        match self {
            RequestedImage::Attachment(id) => id.as_str(),
            RequestedImage::File { path, .. } => path,
        }
    }
}

/// An image a server couldn't send, and the connection it was asked for on, `None` while the
/// machine was offline.
#[derive(Clone)]
pub(crate) struct LoadFailure {
    pub error: ImageCacheError,
    pub connection: Option<u64>,
}

impl LoadFailure {
    pub(crate) fn connection(client: Option<&Entity<ServerClient>>, cx: &App) -> Option<u64> {
        let client = client?.read(cx);
        client.is_online().then(|| client.connection_number())
    }

    /// Whether the machine is back on another connection, so the image is asked for once more:
    /// the old one may have ended with it on its way.
    pub(crate) fn is_worth_retrying(&self, machine: MachineId, cx: &App) -> bool {
        let client = Machines::global(cx).read(cx).client(machine, cx);
        Self::connection(client.as_ref(), cx)
            .is_some_and(|connection| self.connection != Some(connection))
    }
}

/// Bounds decoded thumbnails in memory, matching the server's attachment thumbnails
/// (`640 × 640`, enough for 2× Retina conversation strips and hover previews).
const THUMBNAIL_MAX_SIZE: u32 = 640;

pub(crate) fn decode_image(
    format: ImageFormat,
    bytes: Vec<u8>,
    thumbnail: bool,
    svg_renderer: gpui::SvgRenderer,
) -> anyhow::Result<Arc<RenderImage>> {
    if thumbnail {
        let static_format = match format {
            ImageFormat::Png => Some(image::ImageFormat::Png),
            ImageFormat::Jpeg => Some(image::ImageFormat::Jpeg),
            ImageFormat::Bmp => Some(image::ImageFormat::Bmp),
            ImageFormat::Tiff => Some(image::ImageFormat::Tiff),
            ImageFormat::Ico => Some(image::ImageFormat::Ico),
            ImageFormat::Pnm => Some(image::ImageFormat::Pnm),
            ImageFormat::Webp | ImageFormat::Gif | ImageFormat::Svg => None,
        };
        if let Some(static_format) = static_format {
            return decode_static_thumbnail(&bytes, static_format);
        }
        if format == ImageFormat::Webp {
            let rendered = gpui::Image::from_bytes(format, bytes).to_image_data(svg_renderer)?;
            return Ok(shrink_single_frame_thumbnail(rendered));
        }
    }
    gpui::Image::from_bytes(format, bytes).to_image_data(svg_renderer)
}

/// The image turned as its EXIF tag says, as GPUI shows it: a phone's photo is often kept on
/// its side.
pub(crate) fn decode_upright(
    reader: image::ImageReader<std::io::Cursor<&[u8]>>,
) -> anyhow::Result<image::DynamicImage> {
    use image::ImageDecoder as _;

    let mut decoder = reader.into_decoder().context("creating image decoder")?;
    // A tag that can't be read turns nothing.
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut image = image::DynamicImage::from_decoder(decoder).context("decoding the image")?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn decode_static_thumbnail(
    bytes: &[u8],
    format: image::ImageFormat,
) -> anyhow::Result<Arc<RenderImage>> {
    let mut image = decode_upright(image::ImageReader::with_format(
        std::io::Cursor::new(bytes),
        format,
    ))?;
    if image.width() > THUMBNAIL_MAX_SIZE || image.height() > THUMBNAIL_MAX_SIZE {
        image = image.thumbnail(THUMBNAIL_MAX_SIZE, THUMBNAIL_MAX_SIZE);
    }
    let mut bgra = image.into_rgba8();
    for pixel in bgra.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(bgra)])))
}

fn shrink_single_frame_thumbnail(image: Arc<RenderImage>) -> Arc<RenderImage> {
    if image.frame_count() != 1 {
        return image;
    }
    let size = image.size(0);
    let (width, height) = (size.width.0 as u32, size.height.0 as u32);
    if width <= THUMBNAIL_MAX_SIZE && height <= THUMBNAIL_MAX_SIZE {
        return image;
    }
    let Some(bytes) = image.as_bytes(0) else {
        return image;
    };
    let Some(buffer) = image::RgbaImage::from_raw(width, height, bytes.to_vec()) else {
        return image;
    };
    let resized = image::DynamicImage::ImageRgba8(buffer)
        .thumbnail(THUMBNAIL_MAX_SIZE, THUMBNAIL_MAX_SIZE)
        .into_rgba8();
    Arc::new(RenderImage::new(vec![image::Frame::new(resized)]))
}

/// Fetches an image from its thread's server ([`Request::Attachment`], [`Request::ImageFile`])
/// and decodes it.
pub(crate) enum AttachmentLoader {}

impl Asset for AttachmentLoader {
    type Source = AttachmentRequest;
    type Output = Result<Arc<RenderImage>, LoadFailure>;

    fn load(
        source: Self::Source,
        cx: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        let client = Machines::global(cx).read(cx).client(source.machine, cx);
        let connection = LoadFailure::connection(client.as_ref(), cx);
        let thumbnail = source.thumbnail;
        let request = match &source.image {
            RequestedImage::Attachment(id) => Request::Attachment {
                thread_id: source.thread_id,
                id: id.clone(),
                thumbnail,
            },
            RequestedImage::File { path, .. } => Request::ImageFile {
                thread_id: source.thread_id,
                path: path.clone(),
            },
        };
        let response = client.map(|client| client.read(cx).request(request));
        let svg_renderer = cx.svg_renderer();
        async move {
            let image = async {
                let response = response.context("the machine was removed")?.await?;
                let Response::AttachmentData(data) = response else {
                    return Err(anyhow!("unexpected response: {response:?}"));
                };
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(data.data)
                    .context("decoding the image's base64")?;
                let format = ImageFormat::from_mime_type(&data.mime_type)
                    .with_context(|| format!("not an image: {}", data.mime_type))?;
                decode_image(format, bytes, thumbnail, svg_renderer)
            }
            .await;
            image.map_err(|error| {
                log::error!(
                    "failed to load the image {}: {error:#}",
                    source.image.name()
                );
                LoadFailure {
                    error: error.into(),
                    connection,
                }
            })
        }
    }
}

/// What hovering an image shows: a thumbnail, in a popover like the composer's chip previews.
pub(crate) fn render_hover_preview(source: ImageSource, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    div()
        .p_1()
        .bg(colors.elevated_surface_background)
        .border_1()
        .border_color(colors.border)
        .rounded_md()
        .shadow_md()
        .child(
            FittedImage::new(source, CHIP_IMAGE_PREVIEW_SIZE).map_image(|image| {
                image
                    .with_loading(|| {
                        div()
                            .p_2()
                            .child(loading_ring(IconSize::Small))
                            .into_any_element()
                    })
                    .with_fallback(|| {
                        div()
                            .px_2()
                            .py_1()
                            .child(
                                Label::new("Image unavailable")
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            )
                            .into_any_element()
                    })
            }),
        )
        .into_any_element()
}

/// [`render_hover_preview`] as a tooltip, for an image shown small.
pub(crate) struct ImagePreviewTooltip(pub ImageSource);

impl Render for ImagePreviewTooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        render_hover_preview(self.0.clone(), cx)
    }
}

#[cfg(test)]
mod tests;
