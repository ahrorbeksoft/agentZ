//! The viewer over the whole window that shows an image's original, as t3code's expanded image
//! preview: zoomed and moved with the mouse, the keys and the trackpad, stepping through the
//! images beside it, and marked up.

use std::sync::Arc;

use gpui::{
    App, Bounds, CursorStyle, DismissEvent, EventEmitter, FocusHandle, Focusable, ImageSource,
    KeyContext, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, Point,
    RenderImage, ScrollEvent, Size, Stateful, Window, img, point, size,
};
use text_input::{FittedImage, image_size};
use ui::{Tooltip, prelude::*};

use super::copy_image::CopyNote;
use super::{
    NextImage, PanDown, PanUp, PreviousImage, RedoMark, TYPING_KEY_CONTEXT, ToggleZoom, UndoMark,
    VIEWER_KEY_CONTEXT, ZoomIn, ZoomOut, ZoomToFit, load_image,
};
use crate::image_markup::{Mark, Markup, MarkupColor, MarkupEvent, MarkupTool};
use crate::quick_loading::loading_ring;

/// An image the viewer shows, and the name under it.
#[derive(Clone)]
pub(crate) struct ViewedImage {
    pub source: ImageSource,
    pub name: SharedString,
}

pub(crate) const MAX_ZOOM: f32 = 8.;
pub(crate) const CLICK_ZOOM: f32 = 2.;
const KEY_ZOOM_STEP: f32 = 1.5;
/// How far a press on a zoomed image moves before it's a drag rather than a click.
pub(crate) const DRAG_DISTANCE: f32 = 4.;
const PAN_STEP: Pixels = px(40.);
const ARROW_SIZE: Pixels = px(32.);
/// Room above the close button for the markup toolbar, in a viewer that can mark up.
const TOOLBAR_ROOM: Pixels = px(44.);

/// t3code's expanded image preview: the image as large as the window allows, over a dark
/// backdrop, with arrows to the other images it was opened with. A click zooms to 200% where
/// it's clicked and back; scrolling zooms, and dragging moves a zoomed image. Escape, the
/// close button or a click beside the image closes it.
pub(crate) struct ImageViewer {
    focus_handle: FocusHandle,
    images: Vec<ViewedImage>,
    index: usize,
    zoom: f32,
    /// How far a zoomed image is scrolled in its frame.
    scroll: Point<Pixels>,
    /// The shown image's size, once it's loaded.
    image_size: Option<Size<Pixels>>,
    /// The window's size the image was last fitted to.
    viewport: Size<Pixels>,
    press: Option<Press>,
    /// The marks of an image opened from the composer, which can mark it up.
    markup: Option<Markup>,
    /// The image shown, as it was last drawn, which ⌘C copies.
    pub(super) shown_image: Option<Arc<RenderImage>>,
    pub(super) copy_note: Option<CopyNote>,
}

/// A press on the image: a click zooms, and a drag moves a zoomed image.
pub(crate) struct Press {
    pub(crate) position: Point<Pixels>,
    pub(crate) scroll: Point<Pixels>,
    pub(crate) is_drag: bool,
}

/// Where the viewer draws an image: fitted to the room the window has for it, then zoomed, in
/// a frame centered in the window that shows as much of it as fits.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ViewerLayout {
    pub(crate) image: Size<Pixels>,
    pub(crate) frame: Bounds<Pixels>,
}

impl ViewerLayout {
    fn new(viewport: Size<Pixels>, image: Size<Pixels>, zoom: f32, toolbar: bool) -> Self {
        let room = viewer_room(viewport, toolbar);
        let toolbar_room = if toolbar { TOOLBAR_ROOM } else { px(0.) };
        let center = point(viewport.width * 0.5, (viewport.height + toolbar_room) * 0.5);
        Self::in_room(Bounds::centered_at(center, room), image, zoom)
    }

    /// The image in the middle of `room`, no larger than it is unless zoomed.
    pub(crate) fn in_room(room: Bounds<Pixels>, image: Size<Pixels>, zoom: f32) -> Self {
        let fit = (room.size.width / image.width)
            .min(room.size.height / image.height)
            .min(1.);
        let image = size(image.width * (fit * zoom), image.height * (fit * zoom));
        let frame = size(
            image.width.min(room.size.width),
            image.height.min(room.size.height),
        );
        Self {
            image,
            frame: Bounds::centered_at(room.center(), frame),
        }
    }

    /// The scroll that keeps the point of the image at `at` where it is as `self` becomes
    /// `after`, scrolled by `scroll`, as t3code does.
    pub(crate) fn scroll_after(
        &self,
        after: &Self,
        scroll: Point<Pixels>,
        at: Point<Pixels>,
    ) -> Point<Pixels> {
        let growth = after.image.width / self.image.width;
        let on_image = scroll + (at - self.frame.origin);
        after.clamp_scroll(on_image * growth - (at - after.frame.origin))
    }

    pub(crate) fn clamp_scroll(&self, scroll: Point<Pixels>) -> Point<Pixels> {
        let max = point(
            (self.image.width - self.frame.size.width).max(px(0.)),
            (self.image.height - self.frame.size.height).max(px(0.)),
        );
        scroll.clamp(&Point::default(), &max)
    }
}

/// t3code's room for an image: most of the window, less room for the arrows beside it, and
/// for the close button and name above and below it, and the markup toolbar.
fn viewer_room(viewport: Size<Pixels>, toolbar: bool) -> Size<Pixels> {
    let toolbar_room = if toolbar { TOOLBAR_ROOM } else { px(0.) };
    let arrows = if viewport.width >= px(640.) {
        px(96.)
    } else {
        px(0.)
    };
    size(
        (viewport.width * 0.92 - arrows).max(px(1.)),
        ((viewport.height * 0.86).min(viewport.height - px(160.)) - toolbar_room).max(px(1.)),
    )
}

/// How much scrolling zooms, at t3code's rates: faster with control, which browsers add to a
/// trackpad's pinch.
pub(crate) fn wheel_growth(event: &ScrollEvent) -> Option<f32> {
    let delta = f32::from(event.delta.pixel_delta(px(16.)).y);
    let rate = if event.modifiers.control { 0.01 } else { 0.002 };
    (delta != 0.).then(|| (delta * rate).exp())
}

impl EventEmitter<DismissEvent> for ImageViewer {}

impl EventEmitter<MarkupEvent> for ImageViewer {}

impl Focusable for ImageViewer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ImageViewer {
    /// Shows `images[index]`, with arrows to the others.
    pub fn new(
        images: Vec<ViewedImage>,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        Self {
            focus_handle,
            index: index.min(images.len().saturating_sub(1)),
            images,
            zoom: 1.,
            scroll: Point::default(),
            image_size: None,
            viewport: window.viewport_size(),
            press: None,
            markup: None,
            shown_image: None,
            copy_note: None,
        }
    }

    /// Shows an image of the composer's under the marks it has, with Markup to change them.
    pub fn new_for_markup(
        image: ViewedImage,
        marks: Vec<Mark>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut viewer = Self::new(vec![image], 0, window, cx);
        viewer.markup = Some(Markup::new(marks));
        viewer
    }

    /// The marks, if it was opened from the composer, with Markup.
    #[cfg(test)]
    pub(crate) fn marks(&self) -> Option<&[Mark]> {
        self.markup.as_ref().map(Markup::marks)
    }

    fn is_marking_up(&self) -> bool {
        self.markup.as_ref().is_some_and(Markup::is_editing)
    }

    /// Escape: while marking up, drops the marks made since Markup, else closes the viewer.
    pub(crate) fn close(&mut self, _: &menu::Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_marking_up() {
            self.cancel_markup(window, cx);
            return;
        }
        cx.emit(DismissEvent);
    }

    pub(crate) fn start_markup(&mut self, cx: &mut Context<Self>) {
        if let Some(markup) = self.markup.as_mut() {
            markup.start();
            cx.notify();
        }
    }

    /// Done: keeps the marks, which the composer sends drawn into the image.
    pub(crate) fn finish_markup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(markup) = self.markup.as_mut() else {
            return;
        };
        let kept = markup.finish(cx);
        window.focus(&self.focus_handle, cx);
        if let Some(marks) = kept {
            cx.emit(MarkupEvent::Done(marks));
        }
        cx.notify();
    }

    pub(crate) fn cancel_markup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(markup) = self.markup.as_mut() {
            markup.cancel();
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    fn revert_markup(&mut self, cx: &mut Context<Self>) {
        if let Some(markup) = self.markup.as_mut() {
            markup.revert();
            cx.emit(MarkupEvent::Revert);
            cx.notify();
        }
    }

    pub(crate) fn set_markup_tool(
        &mut self,
        tool: MarkupTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(markup) = self.markup.as_mut() {
            markup.set_tool(tool, cx);
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub(crate) fn set_markup_color(&mut self, color: MarkupColor, cx: &mut Context<Self>) {
        if let Some(markup) = self.markup.as_mut() {
            markup.set_color(color);
            cx.notify();
        }
    }

    pub(crate) fn undo_mark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(markup) = self.markup.as_mut().filter(|markup| markup.is_editing()) {
            markup.undo(cx);
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub(crate) fn redo_mark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(markup) = self.markup.as_mut().filter(|markup| markup.is_editing()) {
            markup.redo(cx);
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    /// Ends typing a label or note: Enter keeps it, Escape drops it.
    pub(crate) fn end_typing(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(markup) = self.markup.as_mut() {
            if keep {
                markup.finish_typing(cx);
            } else {
                markup.cancel_typing();
            }
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    /// Where `position` in the window is on the shown image, in its pixels, and how many of
    /// them a point of the screen is.
    fn image_point(&self, position: Point<Pixels>, window: &Window) -> Option<(Point<f32>, f32)> {
        let image_size = self.image_size?;
        let layout = self.layout(window.viewport_size())?;
        let scale = layout.image.width / image_size.width;
        let on_image = position - layout.frame.origin + self.scroll;
        Some((
            point(f32::from(on_image.x) / scale, f32::from(on_image.y) / scale),
            1. / scale,
        ))
    }

    /// Shows the next or previous image, wrapping around as t3code's does, whole.
    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let count = self.images.len();
        if count < 2 {
            return;
        }
        self.index = if forward {
            (self.index + 1) % count
        } else {
            (self.index + count - 1) % count
        };
        self.zoom = 1.;
        self.scroll = Point::default();
        self.image_size = None;
        self.press = None;
        self.shown_image = None;
        self.copy_note = None;
        cx.notify();
    }

    fn layout(&self, viewport: Size<Pixels>) -> Option<ViewerLayout> {
        Some(ViewerLayout::new(
            viewport,
            self.image_size?,
            self.zoom,
            self.markup.is_some(),
        ))
    }

    /// Moves a zoomed image. Sideways, an image no wider than its frame doesn't move, so the
    /// arrow keys step through the images instead, as in t3code.
    fn pan(&mut self, delta: Point<Pixels>, window: &Window, cx: &mut Context<Self>) -> bool {
        if self.zoom <= 1. {
            return false;
        }
        let Some(layout) = self.layout(window.viewport_size()) else {
            return false;
        };
        if delta.x != px(0.) && layout.image.width <= layout.frame.size.width {
            return false;
        }
        self.scroll = layout.clamp_scroll(self.scroll + delta);
        cx.notify();
        true
    }

    fn previous(&mut self, _: &PreviousImage, window: &mut Window, cx: &mut Context<Self>) {
        if !self.pan(point(-PAN_STEP, px(0.)), window, cx) {
            self.step(false, cx);
        }
    }

    fn next(&mut self, _: &NextImage, window: &mut Window, cx: &mut Context<Self>) {
        if !self.pan(point(PAN_STEP, px(0.)), window, cx) {
            self.step(true, cx);
        }
    }

    fn pan_up(&mut self, _: &PanUp, window: &mut Window, cx: &mut Context<Self>) {
        self.pan(point(px(0.), -PAN_STEP), window, cx);
    }

    fn pan_down(&mut self, _: &PanDown, window: &mut Window, cx: &mut Context<Self>) {
        self.pan(point(px(0.), PAN_STEP), window, cx);
    }

    fn toggle_zoom(&mut self, _: &ToggleZoom, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_zoom_at(None, window, cx);
    }

    fn zoom_in(&mut self, _: &ZoomIn, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom_to(self.zoom * KEY_ZOOM_STEP, None, window, cx);
    }

    fn zoom_out(&mut self, _: &ZoomOut, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom_to(self.zoom / KEY_ZOOM_STEP, None, window, cx);
    }

    fn zoom_to_fit(&mut self, _: &ZoomToFit, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom_to(1., None, window, cx);
    }

    fn toggle_zoom_at(
        &mut self,
        at: Option<Point<Pixels>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let zoom = if self.zoom > 1. { 1. } else { CLICK_ZOOM };
        self.zoom_to(zoom, at, window, cx);
    }

    /// Zooms, keeping the point of the image at `at` (or the frame's center) where it is, as
    /// t3code does.
    fn zoom_to(
        &mut self,
        zoom: f32,
        at: Option<Point<Pixels>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let zoom = zoom.clamp(1., MAX_ZOOM);
        let viewport = window.viewport_size();
        let (Some(image_size), Some(before)) = (self.image_size, self.layout(viewport)) else {
            return;
        };
        if zoom == self.zoom {
            return;
        }
        let at = at.unwrap_or_else(|| before.frame.center());
        let after = ViewerLayout::new(viewport, image_size, zoom, self.markup.is_some());
        self.scroll = before.scroll_after(&after, self.scroll, at);
        self.zoom = zoom;
        cx.notify();
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A press on the image isn't one beside it, which closes the viewer.
        cx.stop_propagation();
        if self.is_marking_up() {
            let Some((at, unit)) = self.image_point(event.position, window) else {
                return;
            };
            let Some(markup) = self.markup.as_mut() else {
                return;
            };
            let was_typing = markup.is_typing();
            if let Some((index, before)) = markup.press(at, unit, cx) {
                markup.start_typing(index, before, window, cx);
            } else if was_typing {
                window.focus(&self.focus_handle, cx);
            }
            cx.notify();
            return;
        }
        self.press = Some(Press {
            position: event.position,
            scroll: self.scroll,
            is_drag: false,
        });
        cx.notify();
    }

    fn drag(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.markup.as_ref().is_some_and(Markup::has_gesture) {
            let point = self.image_point(event.position, window);
            let Some(markup) = self.markup.as_mut() else {
                return;
            };
            if event.pressed_button != Some(MouseButton::Left) {
                // Released outside the window.
                markup.release();
            } else if let Some((at, unit)) = point {
                markup.drag(at, unit);
            }
            cx.notify();
            return;
        }
        if self.press.is_none() {
            return;
        }
        // Released outside the window.
        if event.pressed_button != Some(MouseButton::Left) {
            self.press = None;
            cx.notify();
            return;
        }
        let is_zoomed = self.zoom > 1.;
        let Some(press) = self.press.as_mut().filter(|_| is_zoomed) else {
            return;
        };
        let moved = event.position - press.position;
        if f32::from(moved.x).hypot(f32::from(moved.y)) > DRAG_DISTANCE {
            press.is_drag = true;
        }
        let scroll = press.scroll - moved;
        if let Some(layout) = self.layout(window.viewport_size()) {
            self.scroll = layout.clamp_scroll(scroll);
        }
        cx.notify();
    }

    fn release(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(markup) = self.markup.as_mut()
            && markup.has_gesture()
        {
            if let Some((index, before)) = markup.release() {
                markup.start_typing(index, before, window, cx);
            }
            cx.notify();
            return;
        }
        let Some(press) = self.press.take() else {
            return;
        };
        // A drag ends with a release that isn't a click, and a double click zooms once.
        if !press.is_drag && event.click_count <= 1 {
            self.toggle_zoom_at(Some(event.position), window, cx);
        }
        cx.notify();
    }

    fn wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(growth) = wheel_growth(event) else {
            return;
        };
        cx.stop_propagation();
        self.zoom_to(self.zoom * growth, Some(event.position), window, cx);
    }

    fn pinch(&mut self, event: &PinchEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom_to(
            self.zoom * (1. + event.delta),
            Some(event.position),
            window,
            cx,
        );
    }

    /// The image's name, where it is among the others, its zoom, and that it was just copied.
    pub(crate) fn caption(&self) -> String {
        let Some(image) = self.images.get(self.index) else {
            return String::new();
        };
        let mut caption = image.name.to_string();
        if self.images.len() > 1 {
            caption.push_str(&format!(" · {} of {}", self.index + 1, self.images.len()));
        }
        if self.zoom > 1. {
            caption.push_str(&format!(" · {}% zoom", (self.zoom * 100.).round()));
        }
        if let Some(note) = &self.copy_note {
            caption.push_str(&format!(" · {}", note.words));
        }
        caption
    }

    /// A loaded image, in its frame, with the close button above it and the caption under it.
    fn render_frame(
        &self,
        source: ImageSource,
        layout: ViewerLayout,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let frame = layout.frame;
        let room = viewer_room(self.viewport, self.markup.is_some());
        let scale = self
            .image_size
            .map_or(1., |image_size| layout.image.width / image_size.width);
        let image_origin = point(-self.scroll.x, -self.scroll.y);
        let marks = self.markup.as_ref().map(|markup| {
            markup
                .render_marks(scale)
                .absolute()
                .left(image_origin.x)
                .top(image_origin.y)
                .w(layout.image.width)
                .h(layout.image.height)
        });
        let typing = self
            .markup
            .as_ref()
            .and_then(|markup| markup.render_typing(image_origin, scale, cx));
        let toolbar = self
            .markup
            .as_ref()
            .filter(|markup| markup.is_editing())
            .map(|markup| {
                div()
                    .absolute()
                    .top(px(-30.) - px(40.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(markup.render_toolbar(cx))
            });
        let cursor = if self.is_marking_up() {
            CursorStyle::Crosshair
        } else if self.zoom <= 1. {
            CursorStyle::ZoomIn
        } else if self.press.is_some() {
            CursorStyle::ClosedHand
        } else {
            CursorStyle::OpenHand
        };
        div()
            .absolute()
            .left(frame.origin.x)
            .top(frame.origin.y)
            .w(frame.size.width)
            .h(frame.size.height)
            .child(
                div()
                    .id("image-viewer-frame")
                    .debug_selector(|| "image-viewer-frame".into())
                    .relative()
                    .size_full()
                    .overflow_hidden()
                    .rounded_lg()
                    .cursor(cursor)
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
                    .on_scroll(cx.listener(Self::wheel))
                    .on_pinch(cx.listener(Self::pinch))
                    .child(
                        img(source)
                            .debug_selector(|| "image-viewer-image".into())
                            .absolute()
                            .left(-self.scroll.x)
                            .top(-self.scroll.y)
                            .w(layout.image.width)
                            .h(layout.image.height)
                            .rounded_lg(),
                    )
                    .children(marks),
            )
            .child(
                h_flex()
                    .absolute()
                    .top(px(-30.))
                    .right_0()
                    .gap_1()
                    .children(self.render_markup_buttons(cx))
                    .child(self.render_close_button(cx)),
            )
            .children(toolbar)
            .children(typing)
            .child(
                self.render_caption()
                    .absolute()
                    .top(frame.size.height + px(8.))
                    .left((frame.size.width - room.width) * 0.5)
                    .w(room.width),
            )
            .into_any_element()
    }

    /// An image loading, or one that couldn't load, as large as it may be once it's shown.
    fn render_unsized(&self, source: ImageSource, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .items_end()
            .gap_2()
            .child(self.render_close_button(cx))
            .child(
                FittedImage::new(source, viewer_room(self.viewport, self.markup.is_some()))
                    .map_image(|image| {
                        image
                            .debug_selector(|| "image-viewer-image".into())
                            .rounded_lg()
                            .with_loading(|| loading_ring(IconSize::Small).into_any_element())
                            .with_fallback(|| {
                                div()
                                    .p_6()
                                    .rounded_lg()
                                    .bg(gpui::black())
                                    .text_sm()
                                    .text_color(gpui::white())
                                    .child("Image unavailable. It may have been deleted.")
                                    .into_any_element()
                            })
                    }),
            )
            .child(self.render_caption().w_full())
            .into_any_element()
    }

    /// Markup, and Revert to Original for an image whose marks Done kept, beside Close.
    fn render_markup_buttons(&self, cx: &mut Context<Self>) -> Option<Div> {
        let markup = self.markup.as_ref()?;
        let is_editing = markup.is_editing();
        // The backdrop is dark in every theme.
        let label_color = Color::Custom(gpui::white().opacity(0.9));
        let revert = (!is_editing && markup.has_kept_marks()).then(|| {
            Button::new("image-markup-revert", "Revert to Original")
                .label_size(LabelSize::Small)
                .color(label_color)
                .on_click(cx.listener(|viewer, _, _, cx| viewer.revert_markup(cx)))
        });
        Some(
            h_flex()
                .gap_1()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .children(revert)
                .child(
                    Button::new("image-markup", "Markup")
                        .start_icon(
                            Icon::new(IconName::Pencil)
                                .size(IconSize::Small)
                                .color(label_color),
                        )
                        .label_size(LabelSize::Small)
                        .color(label_color)
                        .style(ButtonStyle::OutlinedCustom(gpui::white().opacity(0.35)))
                        .toggle_state(is_editing)
                        .on_click(cx.listener(move |viewer, _, window, cx| {
                            if is_editing {
                                viewer.finish_markup(window, cx);
                            } else {
                                viewer.start_markup(cx);
                            }
                        })),
                ),
        )
    }

    fn render_close_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                IconButton::new("close-image-viewer", IconName::Close)
                    .icon_size(IconSize::Small)
                    // A light theme's gray didn't show on the backdrop, dark in every theme:
                    // this one is a dark theme's.
                    .icon_color(Color::Custom(gpui::white().opacity(0.65)))
                    .hover_background(gpui::white().opacity(0.12))
                    .active_background(gpui::white().opacity(0.2))
                    .tooltip(Tooltip::text("Close"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
            )
    }

    fn render_caption(&self) -> Div {
        div()
            .flex()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .debug_selector(|| "image-viewer-caption".into())
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(gpui::white().opacity(0.8))
                    .child(self.caption()),
            )
    }

    fn render_arrow(
        &self,
        id: &'static str,
        icon: IconName,
        label: &'static str,
        forward: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .debug_selector(move || id.into())
            .absolute()
            .size(ARROW_SIZE)
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(gpui::white().opacity(0.12))
            .hover(|style| style.bg(gpui::white().opacity(0.2)))
            .cursor_pointer()
            .child(
                Icon::new(icon)
                    .size(IconSize::Small)
                    .color(Color::Custom(gpui::white())),
            )
            .tooltip(Tooltip::text(label))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| this.step(forward, cx)))
    }
}

impl Render for ImageViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        if viewport != self.viewport {
            // As t3code's: a resized window shows the image whole again.
            self.viewport = viewport;
            self.zoom = 1.;
            self.scroll = Point::default();
        }
        let source = self
            .images
            .get(self.index)
            .map(|image| image.source.clone());
        self.image_size = source
            .as_ref()
            .and_then(|source| image_size(source, window, cx));
        self.shown_image = source
            .as_ref()
            .and_then(|source| load_image(source, window, cx)?.ok());
        let content = source.map(|source| match self.layout(viewport) {
            Some(layout) => {
                self.scroll = layout.clamp_scroll(self.scroll);
                self.render_frame(source, layout, cx)
            }
            None => self.render_unsized(source, cx),
        });
        let arrows = (self.images.len() > 1).then(|| {
            let top = (viewport.height - ARROW_SIZE) * 0.5;
            let inset = viewport.width * 0.04;
            [
                self.render_arrow(
                    "image-viewer-previous",
                    IconName::ChevronLeft,
                    "Previous Image",
                    false,
                    cx,
                )
                .left(inset)
                .top(top),
                self.render_arrow(
                    "image-viewer-next",
                    IconName::ChevronRight,
                    "Next Image",
                    true,
                    cx,
                )
                .right(inset)
                .top(top),
            ]
        });
        div()
            .id("image-viewer")
            .debug_selector(|| "image-viewer".into())
            .key_context({
                let mut context = KeyContext::new_with_defaults(cx.platform_info().os);
                context.add(VIEWER_KEY_CONTEXT);
                if self.markup.as_ref().is_some_and(Markup::is_typing) {
                    context.add(TYPING_KEY_CONTEXT);
                }
                context
            })
            .on_action(cx.listener(|viewer, _: &UndoMark, window, cx| {
                viewer.undo_mark(window, cx);
            }))
            .on_action(cx.listener(|viewer, _: &RedoMark, window, cx| {
                viewer.redo_mark(window, cx);
            }))
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::close))
            .on_action(cx.listener(Self::previous))
            .on_action(cx.listener(Self::next))
            .on_action(cx.listener(Self::pan_up))
            .on_action(cx.listener(Self::pan_down))
            .on_action(cx.listener(Self::toggle_zoom))
            .on_action(cx.listener(Self::zoom_in))
            .on_action(cx.listener(Self::zoom_out))
            .on_action(cx.listener(Self::zoom_to_fit))
            .on_action(cx.listener(Self::copy_image))
            .relative()
            .w(viewport.width)
            .h(viewport.height)
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.8))
            // As the shell's modal backdrop: nothing under it gets the mouse.
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|viewer, _, window, cx| {
                    // A stray click beside the image doesn't lose the marks being made.
                    if viewer.is_marking_up() {
                        viewer.end_typing(true, window, cx);
                        return;
                    }
                    cx.emit(DismissEvent)
                }),
            )
            .on_mouse_move(cx.listener(Self::drag))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release))
            .children(content)
            .children(arrows.into_iter().flatten())
    }
}
