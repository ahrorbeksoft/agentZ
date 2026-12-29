//! Tests of an opened file's page (`design/small-and-wide`, topics 6 C and 7 A): the header,
//! wrapped lines, the thread's changes and the colors.

use agentz_protocol::diff::FileChanges;
use gpui::{Bounds, TestAppContext, VisualTestContext, point, size};

use super::lines::{LineChange, line_change};
use super::tests::open_viewer;
use super::*;

const LAPTOP_PANEL: Pixels = px(560.);
const ULTRAWIDE_PANEL: Pixels = px(1700.);

fn bounds(selector: &str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str()))
        .unwrap_or_else(|| panic!("{selector} is shown"))
}

fn resize(width: Pixels, cx: &mut VisualTestContext) {
    cx.simulate_resize(size(width, px(600.)));
    cx.run_until_parked();
}

/// A line longer than the panel goes on in rows under its first, all inside the panel, and has
/// one row again where there's room. A click on any of its rows selects the line.
#[gpui::test]
fn long_lines_wrap_to_the_panel(cx: &mut TestAppContext) {
    let text = "short\nconst total = cart.items.map((item) => item.price * item.count).reduce((sum, price) => sum + price, 0) + shipping\nend\n";
    let (viewer, cx) = open_viewer("/tmp/demo/pay.ts", text, cx);
    resize(LAPTOP_PANEL, cx);
    let first = bounds("file-line-2", cx);
    let after = bounds("file-line-3", cx);
    assert!(after.top() - first.top() >= first.size.height * 2.);
    assert!(first.right() <= LAPTOP_PANEL);

    let second_row = point(first.center().x, first.bottom() + px(5.));
    cx.simulate_click(second_row, gpui::Modifiers::none());
    assert_eq!(
        viewer.read_with(cx, |viewer, _| viewer.selection().map(|s| s.range())),
        Some(1..=1)
    );

    resize(ULTRAWIDE_PANEL, cx);
    let first = bounds("file-line-2", cx);
    let after = bounds("file-line-3", cx);
    assert_eq!(after.top() - first.top(), first.size.height);
}

/// Narrowing the panel wraps the lines above, and the line at the top stays there.
#[gpui::test]
fn the_top_line_stays_as_the_panel_is_resized(cx: &mut TestAppContext) {
    let text: &'static str = Box::leak(
        "a line long enough that a narrow panel has to wrap it more than once, as code is\n"
            .repeat(300)
            .into_boxed_str(),
    );
    let (viewer, cx) = open_viewer("/tmp/demo/a.txt", text, cx);
    resize(ULTRAWIDE_PANEL, cx);
    let middle = bounds("file-viewer", cx).center();
    cx.simulate_event(gpui::ScrollEvent {
        position: middle,
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-2100.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let top = |cx: &mut VisualTestContext| {
        viewer.read_with(cx, |viewer, _| viewer.top_row().map(|(line, _, _)| line))
    };
    assert_eq!(top(cx), Some(100));
    resize(px(360.), cx);
    assert_eq!(top(cx), Some(100));
    resize(ULTRAWIDE_PANEL, cx);
    assert_eq!(top(cx), Some(100));
}

/// A line asked for lands in view though the lines above it are wrapped, and so does a match
/// far into a line of its own.
#[gpui::test]
fn places_asked_for_come_into_view(cx: &mut TestAppContext) {
    let text: &'static str = Box::leak(
        format!(
            "{}{} needle\nend\n",
            "word ".repeat(40).repeat(3) + "\n",
            "word ".repeat(4000)
        )
        .into_boxed_str(),
    );
    let (viewer, cx) = open_viewer("/tmp/demo/a.txt", text, cx);
    resize(LAPTOP_PANEL, cx);
    viewer.update(cx, |viewer, cx| viewer.go_to_line(3, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("file-line-3").is_some());
    viewer.update(cx, |viewer, cx| viewer.go_to_line(1, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("file-line-3").is_none());

    cx.simulate_keystrokes(text_input::secondary!("f"));
    cx.simulate_input("needle");
    cx.run_until_parked();
    // The match is on the last row of line 2, which line 3 follows.
    assert!(cx.debug_bounds("file-line-3").is_some());
    assert!(cx.debug_bounds("file-line-1").is_none());
}

/// The name is first and keeps its room; the folder, from the project's root, gives way.
#[gpui::test]
fn the_name_leads_and_its_folder_gives_way(cx: &mut TestAppContext) {
    let path = "/tmp/demo/src/a_folder/with/quite/a/long/path/to/it/checkout.ts";
    let (_, cx) = open_viewer(path, "let a = 1\n", cx);
    resize(ULTRAWIDE_PANEL, cx);
    let name = bounds("file-viewer-name", cx);
    let folder = bounds("file-viewer-folder", cx);
    assert!(name.right() <= folder.left());
    resize(px(320.), cx);
    assert_eq!(bounds("file-viewer-name", cx).size, name.size);
    assert!(bounds("file-viewer-folder", cx).size.width < folder.size.width);
    assert!(bounds("file-viewer-more", cx).right() <= px(320.));

    // With a line selected its buttons take the folder's room.
    let line = bounds("file-line-1", cx).center();
    cx.simulate_click(line, gpui::Modifiers::none());
    assert!(cx.debug_bounds("file-viewer-folder").is_none());
    assert!(bounds("file-viewer-more", cx).right() <= px(320.));
    // In a group of a split panel too.
    resize(px(216.), cx);
    assert!(cx.debug_bounds("file-viewer-add-to-prompt").is_some());
    assert!(bounds("file-viewer-more", cx).right() <= px(216.));
    resize(ULTRAWIDE_PANEL, cx);
    assert!(cx.debug_bounds("file-viewer-folder").is_some());
}

/// A bar at the panel's edge marks the lines the thread added or changed, and the header has
/// how many it added.
#[gpui::test]
fn the_threads_lines_are_marked(cx: &mut TestAppContext) {
    let (viewer, cx) = open_viewer("/tmp/demo/pay.ts", "one\ntwo\nthree\nfour\n", cx);
    assert!(cx.debug_bounds("file-viewer-additions").is_none());
    viewer.update(cx, |viewer, cx| {
        viewer.changes = Some(FileChanges {
            is_new: false,
            added: vec![1..2],
            changed: vec![3..4],
            additions: 2,
        });
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("file-change-1").is_none());
    let bar = bounds("file-change-2", cx);
    let line = bounds("file-line-2", cx);
    assert_eq!((bar.left(), bar.top()), (line.left(), line.top()));
    assert_eq!(bar.size.height, line.size.height);
    assert!(cx.debug_bounds("file-change-3").is_none());
    assert!(cx.debug_bounds("file-change-4").is_some());
    assert!(cx.debug_bounds("file-viewer-additions").is_some());
}

#[test]
fn a_lines_change_is_found_among_the_ranges() {
    let changes = FileChanges {
        is_new: false,
        added: vec![0..2, 10..11],
        changed: vec![4..6],
        additions: 5,
    };
    let of = |line| line_change(&changes, line);
    assert_eq!(of(1), Some(LineChange::Added));
    assert_eq!(of(2), None);
    assert_eq!(of(5), Some(LineChange::Changed));
    assert_eq!(of(10), Some(LineChange::Added));
    assert_eq!(of(11), None);
    let new = FileChanges {
        is_new: true,
        ..changes
    };
    assert_eq!(line_change(&new, 11), Some(LineChange::Added));
}

/// Code is colored, and stays so as the same text is read again.
#[gpui::test]
fn code_has_the_themes_colors(cx: &mut TestAppContext) {
    let (viewer, cx) = open_viewer("/tmp/demo/pay.rs", "fn pay() -> u32 { 8 }\n", cx);
    let colored = |cx: &mut VisualTestContext| {
        viewer.read_with(cx, |viewer, _| {
            viewer
                .colors
                .as_ref()
                .map_or(0, |colors| colors.in_range(0..21).len())
        })
    };
    assert!(colored(cx) > 0);
    viewer.update(cx, |viewer, cx| viewer.reload(cx));
    assert!(colored(cx) > 0);
    cx.run_until_parked();
    assert!(colored(cx) > 0);
}
