//! Tests of image markup: notes, picking marks, editing them, and drawing them into a copy.

use std::io::Cursor;
use std::sync::Arc;

use gpui::SvgRenderer;

use super::*;

fn rectangle(from: (f32, f32), to: (f32, f32)) -> Mark {
    Mark::new(
        Shape::Rectangle {
            from: point(from.0, from.1),
            to: point(to.0, to.1),
        },
        MarkupColor::Red,
        1.,
    )
}

#[test]
fn notes_go_after_the_message_numbered_as_their_pins() {
    assert_eq!(notes_text(&[]), None);
    assert_eq!(notes_text(&[Vec::new()]), None);
    assert_eq!(
        notes_text(&[vec![
            "Make this full width".into(),
            "Remove the shipping line".into()
        ]])
        .as_deref(),
        Some("\n\n1: Make this full width\n2: Remove the shipping line")
    );
    assert_eq!(
        notes_text(&[
            vec!["Bigger".into()],
            Vec::new(),
            vec!["Blue".into(), "Round".into()]
        ])
        .as_deref(),
        Some("\n\nImage 1:\n1: Bigger\n\nImage 3:\n1: Blue\n2: Round")
    );
}

#[test]
fn a_press_picks_the_mark_drawn_there() {
    let mark = rectangle((10., 10.), (110., 60.));
    assert_eq!(mark.distance(point(60., 10.)), 0.);
    assert_eq!(mark.distance(point(110., 40.)), 0.);
    assert!(mark.distance(point(60., 35.)) > 20., "not inside it");
    let arrow = Mark::new(
        Shape::Arrow {
            from: point(0., 0.),
            to: point(100., 0.),
        },
        MarkupColor::Red,
        1.,
    );
    assert!(arrow.distance(point(50., 4.)) < 3.);
    let note = Mark::new(
        Shape::Note {
            at: point(50., 50.),
            text: "Here".into(),
        },
        MarkupColor::Red,
        1.,
    );
    assert_eq!(note.distance(point(55., 55.)), 0.);
    assert!(note.distance(point(70., 50.)) > 9.);
}

/// Moving, erasing and undoing, as the viewer's presses do them.
#[gpui::test]
fn marks_move_erase_and_undo(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let mut markup = Markup::new(Vec::new());
        markup.start();
        markup.set_tool(MarkupTool::Rectangle, cx);
        assert!(markup.press(point(10., 10.), 1., cx).is_none());
        markup.drag(point(110., 60.), 1.);
        assert!(markup.release().is_none());
        assert_eq!(markup.marks(), [rectangle((10., 10.), (110., 60.))]);

        // A click with the rectangle draws nothing.
        markup.press(point(300., 300.), 1., cx);
        markup.release();
        assert_eq!(markup.marks().len(), 1);

        markup.press(point(60., 10.), 1., cx);
        markup.drag(point(70., 30.), 1.);
        markup.release();
        assert_eq!(markup.marks(), [rectangle((20., 30.), (120., 80.))]);

        markup.set_tool(MarkupTool::Eraser, cx);
        markup.press(point(20., 50.), 1., cx);
        assert!(markup.marks().is_empty());

        markup.undo(cx);
        assert_eq!(markup.marks(), [rectangle((20., 30.), (120., 80.))]);
        markup.undo(cx);
        assert_eq!(markup.marks(), [rectangle((10., 10.), (110., 60.))]);
        markup.redo(cx);
        assert_eq!(markup.marks(), [rectangle((20., 30.), (120., 80.))]);

        assert_eq!(
            markup.finish(cx),
            Some(vec![rectangle((20., 30.), (120., 80.))])
        );
        assert_eq!(markup.finish(cx), None, "nothing changed since");
        markup.start();
        markup.set_tool(MarkupTool::Pen, cx);
        markup.press(point(400., 400.), 1., cx);
        markup.drag(point(420., 410.), 1.);
        markup.release();
        assert_eq!(markup.marks().len(), 2);
        markup.cancel();
        assert_eq!(markup.marks(), [rectangle((20., 30.), (120., 80.))]);
        assert!(markup.has_kept_marks());
        markup.revert();
        assert!(markup.marks().is_empty() && !markup.has_kept_marks());
    });
}

/// The marks are drawn over the image's own pixels, the rest of it as it was.
#[test]
fn marks_are_drawn_into_a_copy() {
    let mut original = Vec::new();
    image::RgbaImage::from_pixel(40, 30, image::Rgba([255, 255, 255, 255]))
        .write_to(&mut Cursor::new(&mut original), image::ImageFormat::Png)
        .expect("encodes");
    let renderer = SvgRenderer::new(Arc::new(()));
    let png = draw_marks(&original, &[rectangle((5., 5.), (35., 25.))], &renderer).expect("draws");
    let drawn = image::load_from_memory(&png).expect("a PNG").to_rgba8();
    assert_eq!(drawn.dimensions(), (40, 30));
    let edge = drawn.get_pixel(20, 5);
    assert!(edge[0] > 200 && edge[1] < 120 && edge[2] < 120, "{edge:?}");
    assert_eq!(drawn.get_pixel(20, 15), &image::Rgba([255, 255, 255, 255]));
    assert_eq!(drawn.get_pixel(1, 1), &image::Rgba([255, 255, 255, 255]));
}

/// A phone keeps a photo on its side with a tag to turn it by: the marks go where they were
/// drawn on it, and the copy is upright.
#[test]
fn marks_on_a_photo_are_where_they_were_drawn() {
    let mut photo = Vec::new();
    image::RgbImage::from_pixel(40, 30, image::Rgb([255, 255, 255]))
        .write_to(&mut Cursor::new(&mut photo), image::ImageFormat::Jpeg)
        .expect("encodes");
    let exif =
        b"\xff\xe1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
    photo.splice(2..2, exif.iter().copied());
    let renderer = SvgRenderer::new(Arc::new(()));
    let png = draw_marks(&photo, &[rectangle((5., 5.), (25., 35.))], &renderer).expect("draws");
    let drawn = image::load_from_memory(&png).expect("a PNG").to_rgba8();
    assert_eq!(drawn.dimensions(), (30, 40));
    let edge = drawn.get_pixel(15, 35);
    assert!(edge[0] > 200 && edge[1] < 120, "{edge:?}");
}
