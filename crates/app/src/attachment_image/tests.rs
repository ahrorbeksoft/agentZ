use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Bounds, DismissEvent, Entity, Modifiers, MouseButton, RenderImage, ScrollDelta, ScrollEvent,
    TestAppContext, TouchPhase, VisualTestContext,
};

use super::*;

fn id(digit: &str) -> AttachmentId {
    AttachmentId::parse(&format!("{}.png", digit.repeat(64))).expect("an id")
}

#[test]
fn an_agents_images_show_where_they_are() {
    let (first, second, third) = (id("a"), id("b"), id("c"));
    let text = format!(
        "Before:\n\n{} {}\n\nBetween {} after.",
        first.markdown_link(),
        second.markdown_link(),
        third.markdown_link()
    );
    assert_eq!(
        message_pieces(&text),
        [
            MessagePiece::Text("Before:"),
            MessagePiece::Images(vec![first, second]),
            MessagePiece::Text("Between"),
            MessagePiece::Images(vec![third]),
            MessagePiece::Text("after."),
        ]
    );
    let text = "Not one: [@Image](https://example.com/a.png) ";
    assert_eq!(message_pieces(text), [MessagePiece::Text(text)]);
}

#[test]
fn a_messages_images_can_be_left_out_or_named() {
    let (first, second) = (id("a"), id("b"));
    let text = format!(
        "{} {} The sidebar is cut off.",
        first.markdown_link(),
        second.markdown_link()
    );
    assert_eq!(without_image_links(&text), "The sidebar is cut off.");
    assert_eq!(without_image_links("Plain"), "Plain");
    assert_eq!(message_images(&text), [first.clone(), second.clone()]);

    let text = format!(
        "In this {} it looks like that, and this: {}.",
        first.markdown_link(),
        second.markdown_link()
    );
    let (named, images) = with_image_names(&text);
    assert_eq!(
        named,
        "In this @Image it looks like that, and this: @Image."
    );
    assert_eq!(images.len(), 2);
    assert_eq!(&named[images[0].0.clone()], "@Image");
    assert_eq!(images[0].1, first);
    assert_eq!(&named[images[1].0.clone()], "@Image");
    assert_eq!(images[1].1, second);
    assert_eq!(with_image_names("Plain"), ("Plain".to_string(), Vec::new()));
}

#[test]
fn only_an_attachments_link_is_an_image_chip() {
    let link = id("a").markdown_link();
    let uri = link
        .trim_start_matches(IMAGE_LINK_OPENING)
        .trim_end_matches(')');
    assert_eq!(
        image_chip(uri).map(|chip| chip.copy_text.to_string()),
        Some("@Image".to_string())
    );
    assert!(image_chip("https://example.com/a.png").is_none());
}

#[test]
fn markdown_images_load_from_the_web_or_the_threads_machine() {
    use MarkdownImageSource::*;
    let file = |path: &str| Some(File(path.to_string()));
    assert_eq!(
        classify_markdown_image("https://example.com/a.png"),
        Some(Web("https://example.com/a.png".into()))
    );
    assert_eq!(
        classify_markdown_image("//example.com/a.png"),
        Some(Web("https://example.com/a.png".into()))
    );
    assert_eq!(
        classify_markdown_image(&id("a").uri()),
        Some(Attachment(id("a")))
    );
    assert_eq!(
        classify_markdown_image("shots/cart.png"),
        file("shots/cart.png")
    );
    assert_eq!(
        classify_markdown_image("./my%20cart.png?raw=1#top"),
        file("./my cart.png")
    );
    assert_eq!(
        classify_markdown_image("/tmp/cart.png"),
        file("/tmp/cart.png")
    );
    assert_eq!(classify_markdown_image("~/cart.png"), file("~/cart.png"));
    assert_eq!(
        classify_markdown_image("file:///tmp/my%20cart.png"),
        file("/tmp/my cart.png")
    );
    assert_eq!(classify_markdown_image("mailto:someone@example.com"), None);
    assert_eq!(
        classify_markdown_image("data:image/png;base64,broken"),
        None
    );
    assert_eq!(classify_markdown_image("#top"), None);
    assert_eq!(classify_markdown_image(""), None);
}

/// A blank image of this many pixels, as the viewer has one once it's loaded.
fn blank(width: u32, height: u32) -> ImageSource {
    let frame = image::Frame::new(image::RgbaImage::new(width, height));
    ImageSource::Render(Arc::new(RenderImage::new([frame])))
}

/// A viewer of blank images of these sizes and names, and whether it was dismissed.
fn open_viewer<'a>(
    images: &[(u32, u32, &str)],
    cx: &'a mut TestAppContext,
) -> (
    Entity<ImageViewer>,
    Rc<Cell<bool>>,
    &'a mut VisualTestContext,
) {
    cx.update(crate::init_for_test);
    let images = images
        .iter()
        .map(|(width, height, name)| ViewedImage {
            source: blank(*width, *height),
            name: name.to_string().into(),
        })
        .collect();
    let (viewer, cx) = cx.add_window_view(|window, cx| ImageViewer::new(images, 0, window, cx));
    let dismissed = Rc::new(Cell::new(false));
    cx.update(|_, cx| {
        let dismissed = dismissed.clone();
        cx.subscribe(&viewer, move |_, _: &DismissEvent, _| dismissed.set(true))
            .detach();
    });
    cx.run_until_parked();
    (viewer, dismissed, cx)
}

fn caption(viewer: &Entity<ImageViewer>, cx: &mut VisualTestContext) -> String {
    viewer.read_with(cx, |viewer, _| viewer.caption())
}

fn image_bounds(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds("image-viewer-image")
        .expect("the viewer's image")
}

/// The arrows and the ← → keys step through the images, around from the last to the
/// first, each named with where it is.
#[gpui::test]
fn arrows_step_through_the_images(cx: &mut TestAppContext) {
    let (viewer, dismissed, cx) = open_viewer(&[(800, 600, "one.png"), (600, 800, "two.png")], cx);
    assert_eq!(caption(&viewer, cx), "one.png · 1 of 2");
    cx.simulate_keystrokes("right");
    assert_eq!(caption(&viewer, cx), "two.png · 2 of 2");
    cx.simulate_keystrokes("right");
    assert_eq!(caption(&viewer, cx), "one.png · 1 of 2");
    cx.simulate_keystrokes("left");
    assert_eq!(caption(&viewer, cx), "two.png · 2 of 2");

    let next = cx
        .debug_bounds("image-viewer-next")
        .expect("arrows, with more than one image");
    cx.simulate_click(next.center(), Modifiers::none());
    assert_eq!(caption(&viewer, cx), "one.png · 1 of 2");
    assert!(!dismissed.get());

    cx.simulate_click(gpui::point(px(4.), px(4.)), Modifiers::none());
    assert!(dismissed.get(), "a click beside the image closes it");
}

/// t3code's zoom: a click zooms to 200% keeping the point clicked under the mouse, and
/// another shows the whole image again.
#[gpui::test]
fn a_click_zooms_in_where_it_is_and_back(cx: &mut TestAppContext) {
    let (viewer, dismissed, cx) = open_viewer(&[(1600, 1000, "wide.png")], cx);
    assert_eq!(caption(&viewer, cx), "wide.png");
    assert!(cx.debug_bounds("image-viewer-previous").is_none());
    let fitted = image_bounds(cx);
    let at = fitted.origin + gpui::point(fitted.size.width * 0.4, fitted.size.height * 0.6);
    cx.simulate_click(at, Modifiers::none());
    assert_eq!(caption(&viewer, cx), "wide.png · 200% zoom");
    let zoomed = image_bounds(cx);
    assert_eq!(zoomed.size.width, fitted.size.width * 2.);
    let on_image = (
        (at.x - zoomed.left()) / zoomed.size.width,
        (at.y - zoomed.top()) / zoomed.size.height,
    );
    assert!(
        (on_image.0 - 0.4).abs() < 0.01 && (on_image.1 - 0.6).abs() < 0.01,
        "{on_image:?}"
    );

    cx.simulate_click(at, Modifiers::none());
    assert_eq!(caption(&viewer, cx), "wide.png");
    assert_eq!(image_bounds(cx), fitted);
    assert!(!dismissed.get());
}

/// Scrolling zooms at the mouse, and dragging moves a zoomed image without zooming back.
#[gpui::test]
fn scrolling_zooms_and_dragging_moves_the_image(cx: &mut TestAppContext) {
    let (viewer, _, cx) = open_viewer(&[(1600, 1000, "wide.png")], cx);
    let center = image_bounds(cx).center();
    cx.simulate_event(ScrollEvent {
        position: center,
        delta: ScrollDelta::Pixels(gpui::point(px(0.), px(200.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
        ..Default::default()
    });
    assert_eq!(caption(&viewer, cx), "wide.png · 149% zoom");

    let zoomed = image_bounds(cx);
    let moved = center - gpui::point(px(100.), px(0.));
    cx.simulate_mouse_down(center, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(moved, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(moved, MouseButton::Left, Modifiers::none());
    assert_eq!(image_bounds(cx).left(), zoomed.left() - px(100.));
    assert_eq!(caption(&viewer, cx), "wide.png · 149% zoom");

    cx.simulate_event(ScrollEvent {
        position: center,
        delta: ScrollDelta::Pixels(gpui::point(px(0.), px(-2000.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
        ..Default::default()
    });
    assert_eq!(
        caption(&viewer, cx),
        "wide.png",
        "no smaller than the whole image"
    );
}

#[gpui::test]
fn decode_image_scales_large_thumbnails_and_keeps_originals(cx: &mut TestAppContext) {
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(1600, 1000, image::Rgba([200, 40, 10, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encoded test png");

    let svg_renderer = cx.update(|cx| cx.svg_renderer());
    let thumbnail = decode_image(ImageFormat::Png, png.clone(), true, svg_renderer.clone())
        .expect("thumbnail decoded");
    let thumb_size = thumbnail.size(0);
    assert_eq!((thumb_size.width.0, thumb_size.height.0), (640, 400));
    // GPUI expects BGRA pixel order.
    assert_eq!(
        &thumbnail.as_bytes(0).expect("frame bytes")[..4],
        &[10, 40, 200, 255]
    );

    let original =
        decode_image(ImageFormat::Png, png, false, svg_renderer).expect("original decoded");
    let orig_size = original.size(0);
    assert_eq!((orig_size.width.0, orig_size.height.0), (1600, 1000));
    assert_eq!(
        &original.as_bytes(0).expect("frame bytes")[..4],
        &[10, 40, 200, 255]
    );
}

/// ⌘C (Ctrl+C elsewhere) copies the image shown to the clipboard as an image: a PNG of its
/// pixels, whatever it was loaded from.
#[gpui::test]
fn the_secondary_c_key_copies_the_image(cx: &mut TestAppContext) {
    cx.update(crate::init_for_test);
    // GPUI keeps decoded frames in BGRA: this pixel is red.
    let mut pixels = image::RgbaImage::new(3, 2);
    pixels.put_pixel(1, 0, image::Rgba([0, 0, 255, 255]));
    let source = ImageSource::Render(Arc::new(RenderImage::new([image::Frame::new(pixels)])));
    let images = vec![ViewedImage {
        source,
        name: "red.png".into(),
    }];
    let (_, cx) = cx.add_window_view(|window, cx| ImageViewer::new(images, 0, window, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-c"
    } else {
        "ctrl-c"
    });

    let copied = cx
        .update(|_, cx| cx.read_from_clipboard())
        .expect("something was copied");
    let Some(gpui::ClipboardEntry::Image(copied)) = copied.entries().first() else {
        panic!("an image was copied: {copied:?}");
    };
    assert_eq!(copied.format, ImageFormat::Png);
    let decoded = image::load_from_memory_with_format(&copied.bytes, image::ImageFormat::Png)
        .expect("a PNG")
        .to_rgba8();
    assert_eq!(decoded.dimensions(), (3, 2));
    assert_eq!(decoded.get_pixel(1, 0), &image::Rgba([255, 0, 0, 255]));
    assert_eq!(decoded.get_pixel(0, 0), &image::Rgba([0, 0, 0, 0]));
}
