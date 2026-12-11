//! How much work the input does: shaping once per frame, painting only the lines in view,
//! keeping a bounded undo history, and finding a character's edges without reading the text.

use super::*;
use crate::element::{PREPAINTS, SHAPED};

/// Forty lines, more than the input shows.
fn long_text() -> String {
    (1..=40)
        .map(|line| format!("line {line}: the quick brown fox"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn shaped() -> usize {
    SHAPED.with(|shaped| shaped.get())
}

#[gpui::test]
fn a_blink_shapes_the_text_once_and_paints_only_the_lines_in_view(cx: &mut TestAppContext) {
    let (input, cx) = input_with(|input| input.wrapping(3), cx);
    input.update(cx, |input, cx| input.set_text(long_text(), cx));
    cx.run_until_parked();
    // The cursor at the end, so the last lines are in view.
    let before = shaped();
    let prepaints = PREPAINTS.with(|prepaints| prepaints.get());
    cx.executor().advance_clock(CURSOR_BLINK_INTERVAL);
    cx.run_until_parked();
    let frames = PREPAINTS.with(|prepaints| prepaints.get()) - prepaints;
    let shapes = shaped() - before;
    println!("frames: {frames}");
    let painted = input.read_with(cx, |input, _| {
        input.layout.as_ref().map(|layout| layout.painted.clone())
    });
    println!("shapes per blink: {shapes}; lines painted: {painted:?}");
    assert_eq!(shapes, frames, "shaped {shapes} times for a frame");
    let painted = painted.expect("a layout");
    assert!(painted.len() <= 5, "painted lines {painted:?}");
    assert_eq!(painted.end, 40);
}

#[gpui::test]
fn undo_keeps_the_latest_edits_within_a_size(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    for _ in 0..1_000 {
        input.update(cx, |input, cx| input.insert("x", cx));
        cx.executor().advance_clock(UNDO_GROUP_INTERVAL * 2);
    }
    input.read_with(cx, |input, _| {
        assert_eq!(input.undo_stack.len(), UNDO_LIMIT);
        // The oldest kept is the text before the 200th edit from the end.
        assert_eq!(input.undo_stack[0].content.len(), 1_000 - UNDO_LIMIT);
    });

    // A long text keeps fewer: its history stays within the size.
    let long = "y".repeat(1024 * 1024);
    for edit in 0..40 {
        input.update(cx, |input, cx| input.set_text(format!("{edit}{long}"), cx));
    }
    input.read_with(cx, |input, _| {
        let kept: usize = input
            .undo_stack
            .iter()
            .map(|snapshot| snapshot.content.len())
            .sum();
        assert!(kept <= UNDO_BYTES_LIMIT, "{kept} bytes kept");
        assert_eq!(input.undo_stack.len(), 15);
    });
}

/// The boundaries as they were found before: by reading the text from its start.
fn scanned_boundaries(text: &str, offset: usize) -> (usize, usize) {
    use unicode_segmentation::UnicodeSegmentation as _;
    let previous = text
        .grapheme_indices(true)
        .rev()
        .find_map(|(index, _)| (index < offset).then_some(index))
        .unwrap_or(0);
    let next = text
        .grapheme_indices(true)
        .find_map(|(index, _)| (index > offset).then_some(index))
        .unwrap_or(text.len());
    (previous, next)
}

#[gpui::test]
fn boundaries_are_found_around_the_offset_as_from_the_start(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    let text = "ae\u{301}b 👩\u{200d}💻\r\nx🇺🇸y漢\u{0}";
    input.update(cx, |input, cx| input.set_text(text, cx));
    input.read_with(cx, |input, _| {
        for offset in 0..=text.len() {
            assert_eq!(
                (input.previous_boundary(offset), input.next_boundary(offset)),
                scanned_boundaries(text, offset),
                "at {offset}"
            );
        }
    });
}

/// Times finding a character's edges in the middle of a megabyte of text, from the start as
/// before and around the offset now. Run with `--ignored --nocapture`.
#[gpui::test]
#[ignore]
fn boundary_benchmark(cx: &mut TestAppContext) {
    let (input, cx) = input(true, cx);
    let text = "the quick brown fox jumps over the lazy dog\n".repeat(24_000);
    let offset = text.len() / 2;
    input.update(cx, |input, cx| input.set_text(text.clone(), cx));
    let iterations = 20;
    let started = std::time::Instant::now();
    for _ in 0..iterations {
        std::hint::black_box(scanned_boundaries(&text, offset));
    }
    let scanned = started.elapsed() / iterations;
    let started = std::time::Instant::now();
    input.read_with(cx, |input, _| {
        for _ in 0..iterations {
            std::hint::black_box((input.previous_boundary(offset), input.next_boundary(offset)));
        }
    });
    let local = started.elapsed() / iterations;
    println!("boundaries in 1 MB: from the start {scanned:?}, around the offset {local:?}");
}
