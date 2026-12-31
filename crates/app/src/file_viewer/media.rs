//! Pictures and videos in the viewer (`design/small-and-wide`, topic 17 B): a picture fitted to
//! the space, zoomed by scrolling or pinching and moved by dragging as in the viewer over the
//! window, and under it a strip of every picture and video of the thread, which ← and → go
//! through. GPUI can't play a video, so one shows as its file's icon with a button that opens
//! it in the default app.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Result, ensure};
use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, ImageFormat, ImageSource, KeyBinding,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, PinchEvent, Pixels,
    Point, RenderImage, ScrollEvent, ScrollHandle, Size, SvgRenderer, WeakEntity, Window, canvas,
    container_query, img, point,
};
use text_input::image_size;
use ui::prelude::*;
use util::ResultExt as _;

use super::colors::Colors;
use super::render::{file_icon, file_name};
use super::text::FileText;
use super::{Content, FileViewer, FileViewerEvent, Loaded, content_hash, file_bytes};
use crate::agent_view::{AgentView, MediaPlace, ThreadMedia};
use crate::attachment_image::{
    AttachmentImage, CLICK_ZOOM, DRAG_DISTANCE, FileImage, MAX_ZOOM, NextImage, Press,
    PreviousImage, ViewerLayout, load_image, web_image, wheel_growth,
};
use crate::quick_loading::{loading_ring, shown_once_slow};
use crate::status_marks::render_failed_icon;

pub(crate) const MEDIA_KEY_CONTEXT: &str = "FileViewerMedia";
const STRIP_HEIGHT: Pixels = px(84.);
/// Between two thumbnails.
const STRIP_GAP: Rems = rems(0.5);
const THUMBNAIL_SIZE: Size<Pixels> = Size {
    width: px(88.),
    height: px(56.),
};
/// Around the picture.
const STAGE_MARGIN: Pixels = px(24.);

pub(super) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("left", PreviousImage, Some(MEDIA_KEY_CONTEXT)),
        KeyBinding::new("right", NextImage, Some(MEDIA_KEY_CONTEXT)),
    ]);
}

/// Whether the file is a picture the viewer shows, by its extension.
pub(crate) fn is_picture(path: &Path) -> bool {
    picture_format(path).is_some()
}

pub(crate) fn is_video(path: &Path) -> bool {
    extension(path).is_some_and(|extension| {
        matches!(
            extension.as_str(),
            "mp4" | "mov" | "m4v" | "webm" | "mkv" | "avi" | "ogv"
        )
    })
}

fn extension(path: &Path) -> Option<String> {
    Some(path.extension()?.to_str()?.to_ascii_lowercase())
}

fn picture_format(path: &Path) -> Option<ImageFormat> {
    Some(match extension(path)?.as_str() {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "webp" => ImageFormat::Webp,
        "gif" => ImageFormat::Gif,
        "svg" => ImageFormat::Svg,
        "bmp" => ImageFormat::Bmp,
        "ico" => ImageFormat::Ico,
        "tif" | "tiff" => ImageFormat::Tiff,
        "pbm" | "pgm" | "ppm" | "pnm" => ImageFormat::Pnm,
        _ => return None,
    })
}

/// The tab's picture or video, and the thread's others.
pub(super) struct Media {
    /// The thread's, whose pictures and videos these are.
    view: Option<WeakEntity<AgentView>>,
    items: Vec<Item>,
    shown: usize,
    picture: Picture,
    /// The file's [`content_hash`], to be sent it again only once it's another.
    hash: Option<String>,
    zoom: f32,
    /// How far a zoomed picture is scrolled in its frame.
    scroll: Point<Pixels>,
    press: Option<Press>,
    /// Where the picture has room in the window, as last drawn.
    room: Bounds<Pixels>,
    /// The picture last drawn, and the item it's of.
    drawn: Option<(usize, Arc<RenderImage>)>,
    strip: ScrollHandle,
}

/// The tab's own picture, which the viewer reads, so it's as the file is now.
enum Picture {
    Loading,
    Shown(Arc<RenderImage>),
    Failed(SharedString),
}

struct Item {
    source: Source,
    path: Option<PathBuf>,
    name: SharedString,
    is_video: bool,
}

#[derive(Clone, PartialEq)]
enum Source {
    /// The tab's file.
    Own,
    Attachment(AttachmentImage),
    File(FileImage),
    Web(String),
}

/// A picture read: as it was, or changed, an SVG with its text.
enum ReadPicture {
    Unchanged,
    Changed {
        hash: String,
        image: Arc<RenderImage>,
        text: Option<FileText>,
    },
}

impl Item {
    fn own(path: &Path) -> Self {
        Self {
            source: Source::Own,
            name: file_name(path),
            is_video: is_video(path),
            path: Some(path.to_path_buf()),
        }
    }
}

impl Media {
    /// The picture shown, once it's drawn, for ⌘C to copy.
    pub(super) fn drawn_picture(&self) -> Option<Arc<RenderImage>> {
        let (index, image) = self.drawn.as_ref()?;
        (*index == self.shown).then(|| image.clone())
    }

    pub(super) fn of(path: &Path, view: Option<WeakEntity<AgentView>>) -> Option<Self> {
        (is_picture(path) || is_video(path)).then(|| Self {
            view,
            items: vec![Item::own(path)],
            shown: 0,
            picture: Picture::Loading,
            hash: None,
            zoom: 1.,
            scroll: Point::default(),
            press: None,
            room: Bounds::default(),
            drawn: None,
            strip: ScrollHandle::new(),
        })
    }

    /// Frees the picture, which nothing else has.
    pub(super) fn release(&mut self, cx: &mut App) {
        if let Picture::Shown(image) = std::mem::replace(&mut self.picture, Picture::Loading) {
            cx.drop_image(image, None);
        }
    }

    fn shown(&self) -> Option<&Item> {
        self.items.get(self.shown)
    }

    fn show(&mut self, index: usize) {
        self.shown = index;
        self.zoom = 1.;
        self.scroll = Point::default();
        self.press = None;
        self.strip.scroll_to_item(index);
    }

    fn image(&self, source: &Source, is_thumbnail: bool) -> Option<ImageSource> {
        Some(match source {
            Source::Own => match &self.picture {
                Picture::Shown(image) => ImageSource::Render(image.clone()),
                Picture::Loading | Picture::Failed(_) => return None,
            },
            Source::Attachment(image) if is_thumbnail => image.thumbnail(),
            Source::Attachment(image) => image.original(),
            Source::File(image) if is_thumbnail => image.thumbnail(),
            Source::File(image) => image.original(),
            Source::Web(url) => web_image(url.clone()),
        })
    }

    fn zoom_to(&mut self, zoom: f32, at: Point<Pixels>, image: Size<Pixels>) {
        let zoom = zoom.clamp(1., MAX_ZOOM);
        let before = ViewerLayout::in_room(self.room, image, self.zoom);
        let after = ViewerLayout::in_room(self.room, image, zoom);
        self.scroll = before.scroll_after(&after, self.scroll, at);
        self.zoom = zoom;
    }
}

impl FileViewer {
    /// Whether a picture or video shows, rather than a file's lines.
    pub(super) fn shows_media(&self) -> bool {
        self.media.is_some() && (self.is_preview || self.text().is_none())
    }

    /// The file shown: the tab's, or another of the thread's pictures, which may have none.
    pub(super) fn shown_path(&self) -> Option<&Path> {
        match &self.media {
            Some(media) if self.shows_media() => media.shown()?.path.as_deref(),
            _ => Some(&self.path),
        }
    }

    /// The name of what's shown, which names the tab too.
    pub(crate) fn shown_name(&self) -> SharedString {
        match self.media.as_ref().and_then(Media::shown) {
            Some(item) if self.shows_media() => item.name.clone(),
            _ => file_name(&self.path),
        }
    }

    pub(super) fn shows_own_file(&self) -> bool {
        !self.shows_media()
            || self
                .media
                .as_ref()
                .and_then(Media::shown)
                .is_some_and(|item| item.source == Source::Own)
    }

    /// Shows the tab's own file again, as opening it asks.
    pub(crate) fn show_own_file(&mut self, cx: &mut Context<Self>) {
        let own = self.media.as_ref().and_then(|media| {
            media
                .items
                .iter()
                .position(|item| item.source == Source::Own)
        });
        if let Some(own) = own.filter(|_| !self.shows_own_file()) {
            self.show_media(own, cx);
        }
    }

    fn show_media(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(media) = &mut self.media
            && index < media.items.len()
        {
            media.show(index);
            cx.emit(FileViewerEvent::ShownChanged);
            cx.notify();
        }
    }

    pub(super) fn next_media(&mut self, _: &NextImage, _: &mut Window, cx: &mut Context<Self>) {
        self.step_media(true, cx);
    }

    pub(super) fn previous_media(
        &mut self,
        _: &PreviousImage,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_media(false, cx);
    }

    /// The next or the one before, around the ends as in the viewer over the window.
    fn step_media(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(media) = self.media.as_ref().filter(|media| media.items.len() > 1) else {
            return;
        };
        let count = media.items.len();
        let step = if forward { 1 } else { count - 1 };
        self.show_media((media.shown + step) % count, cx);
    }

    /// Looks again for the thread's pictures and videos, staying at the one shown.
    pub(super) fn find_thread_media(&mut self, cx: &mut Context<Self>) {
        let machine = self.client.read(cx).machine();
        let thread_id = self.thread_id;
        let Some(media) = &mut self.media else {
            return;
        };
        let found = media
            .view
            .as_ref()
            .and_then(WeakEntity::upgrade)
            .map(|view| view.read(cx).thread_media(cx))
            .unwrap_or_default();
        let own_path = self.path.as_path();
        let mut items: Vec<Item> = found
            .into_iter()
            .filter_map(|found| {
                let ThreadMedia {
                    place,
                    path,
                    name,
                    entry,
                } = found;
                if path.as_deref() == Some(own_path) {
                    return Some(Item::own(own_path));
                }
                let source = match place {
                    MediaPlace::Attachment(id) => Source::Attachment(AttachmentImage {
                        machine,
                        thread_id: thread_id?,
                        id,
                    }),
                    MediaPlace::File => Source::File(FileImage {
                        machine,
                        thread_id: thread_id?,
                        path: path.as_ref()?.to_string_lossy().into_owned(),
                        entry,
                    }),
                    MediaPlace::Web(url) => Source::Web(url),
                };
                Some(Item {
                    source,
                    is_video: path.as_deref().is_some_and(is_video),
                    path,
                    name,
                })
            })
            .collect();
        if !items.iter().any(|item| item.source == Source::Own) {
            items.push(Item::own(own_path));
        }
        // The same file, maybe shown again since, as another picture.
        let place = |shown: &Item| {
            items.iter().position(|item| {
                (item.path.is_some() && item.path == shown.path) || item.source == shown.source
            })
        };
        let index = media
            .shown()
            .and_then(place)
            .or_else(|| items.iter().position(|item| item.source == Source::Own))
            .unwrap_or(0);
        if index != media.shown {
            media.strip.scroll_to_item(index);
        }
        media.shown = index;
        media.items = items;
        cx.notify();
    }

    /// Reads the tab's picture and decodes it off the main thread. The one shown stays until
    /// then. A video isn't read: nothing here can show it.
    pub(super) fn reload_picture(&mut self, cx: &mut Context<Self>) {
        let Some(format) = picture_format(&self.path) else {
            self.content = Content::Media;
            cx.notify();
            return;
        };
        self.is_loading = true;
        let known = self.media.as_ref().and_then(|media| media.hash.clone());
        let read = self.read_file(known, cx);
        let svg_renderer = cx.svg_renderer();
        let path = self.path.clone();
        self._load = cx.spawn(async move |this, cx| {
            let read = async {
                let Some(data) = read.await? else {
                    return Ok(ReadPicture::Unchanged);
                };
                cx.background_spawn(async move { decode(&data, format, svg_renderer) })
                    .await
            }
            .await;
            if let Err(error) = &read {
                log::error!("couldn't show {}: {error:#}", path.display());
            }
            this.update(cx, |this, cx| this.set_picture(read, cx))
                .log_err();
        });
    }

    fn set_picture(&mut self, read: Result<ReadPicture>, cx: &mut Context<Self>) {
        self.is_loading = false;
        let Some(media) = &mut self.media else {
            return;
        };
        match read {
            Ok(ReadPicture::Unchanged) => {}
            Ok(ReadPicture::Changed { hash, image, text }) => {
                media.release(cx);
                media.picture = Picture::Shown(image);
                media.hash = Some(hash);
                match text {
                    Some(text) => {
                        self.color_later(text.clone(), cx);
                        self.set_loaded(
                            Loaded {
                                content: Content::Text(text),
                                hash: None,
                                is_unchanged: false,
                            },
                            cx,
                        );
                    }
                    None => self.content = Content::Media,
                }
            }
            Err(error) => {
                media.release(cx);
                media.hash = None;
                media.picture =
                    Picture::Failed(format!("Couldn't show the picture: {error:#}").into());
                self.content = Content::Media;
            }
        }
        if let Some(line) = self.pending_line.take() {
            self.go_to_line(line, cx);
        }
        cx.notify();
    }

    /// Colors an SVG's text, which shows only once it's asked for.
    fn color_later(&mut self, text: FileText, cx: &mut Context<Self>) {
        let path = self.path.clone();
        self.colors = None;
        let colors = cx.background_spawn(async move { Colors::of(path, text) });
        self._colors = cx.spawn(async move |this, cx| {
            let colors = colors.await;
            this.update(cx, |this, cx| {
                this.colors = Some(colors);
                cx.notify();
            })
            .log_err();
        });
    }

    pub(super) fn render_media(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(media) = &self.media else {
            return gpui::Empty.into_any_element();
        };
        let Some(item) = media.shown() else {
            return gpui::Empty.into_any_element();
        };
        let stage = if item.is_video {
            self.render_unshown(
                item,
                "agentZ can't play videos. This one opens in the default app.",
                cx,
            )
        } else if let (Source::Own, Picture::Failed(error)) = (&item.source, &media.picture) {
            self.render_unshown(item, error.clone(), cx)
        } else {
            match media.image(&item.source, false) {
                Some(source) => match load_image(&source, window, cx) {
                    Some(Ok(image)) => self.render_picture(image, cx),
                    Some(Err(_)) => self.render_unshown(
                        item,
                        "Couldn't load the picture. It may have been deleted.",
                        cx,
                    ),
                    None => loading(),
                },
                None => loading(),
            }
        };
        let count = media.items.len();
        if count > 1 {
            // The ones ← and → go to are read ahead, so they show at once.
            for index in [media.shown + 1, media.shown + count - 1] {
                if let Some(next) = media.items.get(index % count)
                    && !next.is_video
                    && let Some(source) = media.image(&next.source, false)
                {
                    load_image(&source, window, cx);
                }
            }
        }
        v_flex()
            .size_full()
            .child(
                div()
                    .debug_selector(|| "file-viewer-stage".into())
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| window.focus(&this.focus_handle, cx)),
                    )
                    .child(stage),
            )
            .children((count > 1).then(|| self.render_strip(media, window, cx)))
            .into_any_element()
    }

    /// The picture in the middle of its room, whose size is known only once it's laid out.
    fn render_picture(&self, image: Arc<RenderImage>, cx: &mut Context<Self>) -> AnyElement {
        let viewer = cx.entity();
        container_query(move |size, window, cx| {
            let source = ImageSource::Render(image);
            let Some(image) = image_size(&source, window, cx) else {
                return gpui::Empty.into_any_element();
            };
            viewer.update(cx, |this, cx| {
                this.render_picture_in(source, image, size, cx)
            })
        })
        .into_any_element()
    }

    fn render_picture_in(
        &mut self,
        source: ImageSource,
        image: Size<Pixels>,
        size: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(media) = &mut self.media else {
            return gpui::Empty.into_any_element();
        };
        if let ImageSource::Render(picture) = &source {
            media.drawn = Some((media.shown, picture.clone()));
        }
        let margin = STAGE_MARGIN.min(size.width * 0.05);
        let room = Bounds::new(
            point(margin, margin),
            gpui::size(
                (size.width - margin * 2.).max(px(1.)),
                (size.height - margin * 2.).max(px(1.)),
            ),
        );
        let layout = ViewerLayout::in_room(room, image, media.zoom);
        media.scroll = layout.clamp_scroll(media.scroll);
        let cursor = if media.zoom <= 1. {
            CursorStyle::ZoomIn
        } else if media.press.is_some() {
            CursorStyle::ClosedHand
        } else {
            CursorStyle::OpenHand
        };
        let viewer = cx.entity();
        div()
            .size_full()
            .relative()
            // Where the room is in the window, as the mouse's places are.
            .child(
                canvas(
                    move |bounds, _, cx| {
                        viewer.update(cx, |this, _| {
                            if let Some(media) = &mut this.media {
                                media.room = Bounds::new(bounds.origin + room.origin, room.size);
                            }
                        })
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .on_mouse_move(cx.listener(move |this, event, _, cx| this.drag(event, image, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, event, _, cx| this.release(event, image, cx)),
            )
            .child(
                div()
                    .id("file-viewer-picture")
                    .debug_selector(|| "file-viewer-picture".into())
                    .absolute()
                    .left(layout.frame.origin.x)
                    .top(layout.frame.origin.y)
                    .w(layout.frame.size.width)
                    .h(layout.frame.size.height)
                    .overflow_hidden()
                    .rounded_lg()
                    .shadow_lg()
                    .cursor(cursor)
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
                    .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
                        if let Some(growth) = wheel_growth(event) {
                            cx.stop_propagation();
                            this.zoom_by(growth, event.position, image, cx);
                        }
                    }))
                    .on_pinch(cx.listener(move |this, event: &PinchEvent, _, cx| {
                        this.zoom_by(1. + event.delta, event.position, image, cx);
                    }))
                    .child(
                        img(source)
                            .absolute()
                            .left(-media.scroll.x)
                            .top(-media.scroll.y)
                            .w(layout.image.width)
                            .h(layout.image.height)
                            .rounded_lg(),
                    ),
            )
            .children(self.copy_note.as_ref().map(|note| {
                h_flex()
                    .debug_selector(|| "file-viewer-copy-note".into())
                    .absolute()
                    .bottom_2()
                    .left_0()
                    .w_full()
                    .justify_center()
                    .child(
                        div()
                            .px_2()
                            .py_1()
                            .elevation_2(cx)
                            .child(Label::new(note.words).size(LabelSize::Small)),
                    )
            }))
            .into_any_element()
    }

    fn zoom_by(
        &mut self,
        growth: f32,
        at: Point<Pixels>,
        image: Size<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if let Some(media) = &mut self.media {
            media.zoom_to(media.zoom * growth, at, image);
            cx.notify();
        }
    }

    fn press(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(media) = &mut self.media {
            media.press = Some(Press {
                position: event.position,
                scroll: media.scroll,
                is_drag: false,
            });
            cx.notify();
        }
    }

    fn drag(&mut self, event: &MouseMoveEvent, image: Size<Pixels>, cx: &mut Context<Self>) {
        let Some(media) = &mut self.media else {
            return;
        };
        let Some(press) = &mut media.press else {
            return;
        };
        // Released outside the window.
        if event.pressed_button != Some(MouseButton::Left) {
            media.press = None;
            cx.notify();
            return;
        }
        let moved = event.position - press.position;
        if f32::from(moved.x).hypot(f32::from(moved.y)) > DRAG_DISTANCE {
            press.is_drag = true;
        }
        if media.zoom > 1. {
            let layout = ViewerLayout::in_room(media.room, image, media.zoom);
            media.scroll = layout.clamp_scroll(press.scroll - moved);
            cx.notify();
        }
    }

    /// A click zooms in where it is and back, as in the viewer over the window.
    fn release(&mut self, event: &MouseUpEvent, image: Size<Pixels>, cx: &mut Context<Self>) {
        let Some(media) = &mut self.media else {
            return;
        };
        let Some(press) = media.press.take() else {
            return;
        };
        if !press.is_drag && event.click_count <= 1 {
            let zoom = if media.zoom > 1. { 1. } else { CLICK_ZOOM };
            media.zoom_to(zoom, event.position, image);
        }
        cx.notify();
    }

    /// What stands for a video, or a picture that can't show: the file's icon, why, and a
    /// button that opens it elsewhere.
    fn render_unshown(
        &self,
        item: &Item,
        why: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        v_flex()
            .debug_selector(|| "file-viewer-unshown".into())
            .size_full()
            .items_center()
            .justify_center()
            .px_4()
            .gap_2()
            .child(
                item_icon(item, cx)
                    .size(IconSize::XLarge)
                    .color(Color::Muted),
            )
            .child(
                div().min_w_0().text_center().child(
                    Label::new(why.into())
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                ),
            )
            .children(
                item.path
                    .clone()
                    .map(|path| self.render_open_in_default_app(path, cx)),
            )
            .into_any_element()
    }

    fn render_strip(
        &self,
        media: &Media,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let last = media.items.len() - 1;
        let colors = cx.theme().colors();
        let (accent, border, background) = (
            colors.border_focused,
            colors.border,
            colors.element_background,
        );
        let mut thumbnails = Vec::with_capacity(media.items.len());
        for (index, item) in media.items.iter().enumerate() {
            let is_shown = index == media.shown;
            let image = (!item.is_video && media.is_thumbnail_near(index, window))
                .then(|| media.image(&item.source, true))
                .flatten()
                .and_then(|source| load_image(&source, window, cx));
            let content = match image {
                Some(Ok(image)) => img(ImageSource::Render(image))
                    .size_full()
                    .rounded(px(5.))
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
                Some(Err(_)) => render_failed_icon().into_any_element(),
                None if item.is_video => item_icon(item, cx)
                    .size(IconSize::Medium)
                    .color(Color::Muted)
                    .into_any_element(),
                None => gpui::Empty.into_any_element(),
            };
            thumbnails.push(
                div()
                    .id(("file-viewer-thumbnail", index))
                    .debug_selector(move || format!("file-viewer-thumbnail-{index}"))
                    // Centered while they fit, without cutting off the first once they don't.
                    .when(index == 0, |thumbnail| thumbnail.ml_auto())
                    .when(index == last, |thumbnail| thumbnail.mr_auto())
                    .relative()
                    .flex_none()
                    .w(THUMBNAIL_SIZE.width)
                    .h(THUMBNAIL_SIZE.height)
                    .p(px(1.))
                    .rounded_md()
                    .border_1()
                    .border_color(if is_shown { accent } else { border })
                    .bg(background)
                    .overflow_hidden()
                    .cursor_pointer()
                    .when(!is_shown, |thumbnail| {
                        thumbnail.opacity(0.55).hover(|style| style.opacity(0.85))
                    })
                    .child(
                        h_flex()
                            .size_full()
                            .items_center()
                            .justify_center()
                            .child(content),
                    )
                    .when(item.is_video, |thumbnail| {
                        thumbnail.child(
                            div()
                                .absolute()
                                .left(px(4.))
                                .bottom(px(4.))
                                .child(Icon::new(IconName::PlayOutlined).size(IconSize::XSmall)),
                        )
                    })
                    .tooltip(ui::Tooltip::text(item.name.clone()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.focus(&this.focus_handle, cx);
                        this.show_media(index, cx);
                    })),
            );
        }
        // The padding is outside what scrolls, so the first and the last keep it.
        div()
            .debug_selector(|| "file-viewer-strip".into())
            .flex_none()
            .h(STRIP_HEIGHT)
            .w_full()
            .px_3()
            .child(
                h_flex()
                    .id("file-viewer-strip")
                    .size_full()
                    .gap(STRIP_GAP)
                    .overflow_x_scroll()
                    .track_scroll(&media.strip)
                    .children(thumbnails),
            )
            .into_any_element()
    }
}

fn item_icon(item: &Item, cx: &App) -> Icon {
    item.path
        .as_deref()
        .map_or_else(|| Icon::new(IconName::Image), |path| file_icon(path, cx))
}

impl Media {
    /// Whether a thumbnail is in view in the strip, or near it: only those are read, as a
    /// thread can have hundreds of pictures. What's shown is scrolled to as the strip is
    /// drawn, so those that then fit beside it count too.
    fn is_thumbnail_near(&self, index: usize, window: &Window) -> bool {
        let step = THUMBNAIL_SIZE.width + STRIP_GAP.to_pixels(window.rem_size());
        let strip = self.strip.bounds();
        let width = if strip.size.width > px(0.) {
            strip.size.width
        } else {
            window.viewport_size().width
        };
        if index.abs_diff(self.shown) <= (width / step).ceil() as usize {
            return true;
        }
        self.strip.bounds_for_item(index).is_some_and(|thumbnail| {
            let left = thumbnail.left() + self.strip.offset().x;
            left > strip.left() - step * 4. && left < strip.right() + step * 3.
        })
    }
}

/// Most pictures are there within a frame or two.
fn loading() -> AnyElement {
    h_flex()
        .size_full()
        .items_center()
        .justify_center()
        .child(shown_once_slow(
            "file-viewer-picture-loading",
            "file-viewer-picture-loading",
            loading_ring(IconSize::Small),
        ))
        .into_any_element()
}

fn decode(data: &str, format: ImageFormat, svg_renderer: SvgRenderer) -> Result<ReadPicture> {
    let bytes = file_bytes(data)?;
    let hash = content_hash(&bytes);
    ensure!(!bytes.is_empty(), "the file is empty");
    let text = (format == ImageFormat::Svg)
        .then(|| String::from_utf8(bytes.clone()).ok().map(FileText::new))
        .flatten();
    // Tools save one format under another's name often enough.
    let format = match image::guess_format(&bytes) {
        Ok(image::ImageFormat::Png) => ImageFormat::Png,
        Ok(image::ImageFormat::Jpeg) => ImageFormat::Jpeg,
        Ok(image::ImageFormat::WebP) => ImageFormat::Webp,
        Ok(image::ImageFormat::Gif) => ImageFormat::Gif,
        _ => format,
    };
    let image = gpui::Image::from_bytes(format, bytes).to_image_data(svg_renderer)?;
    Ok(ReadPicture::Changed { hash, image, text })
}
