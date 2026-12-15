//! Tests of the conversation at a phone's size (`design/mobile-view`, topics 6 and 7, mock
//! conversation-A): the 14 px margins the negative-margin wrapper gives every row, the
//! 36 px work rows, the touch chevron that shows without a hover, and folding exactly as the
//! desktop folds.

use super::*;

/// Resizes the window to a phone's, which the view reads as the phone layout.
fn phone_size(cx: &mut VisualTestContext) {
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(390.), px(660.)));
    cx.run_until_parked();
}

/// A finished turn's entries, its folds opened: the user message, then a tool call's row.
fn finished_work(view: &Entity<AgentView>, cx: &mut VisualTestContext) {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Fix the login".into()),
                work("read-1", acp::ToolKind::Read, None),
            ],
            cx,
        );
        thread.set_status_for_test(ConnectionStatus::Ready, cx);
    });
    cx.run_until_parked();
    open_work(view, cx);
}

#[gpui::test]
fn phone_rows_keep_14px_margins(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    finished_work(&view, cx);
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(1024.), px(768.)));
    cx.run_until_parked();
    let desktop_row = cx
        .debug_bounds("tool-call-row-1")
        .expect("the tool call's row is shown");
    phone_size(cx);

    let row = cx
        .debug_bounds("tool-call-row-1")
        .expect("the tool call's row is shown");
    assert_eq!(row.origin.x, px(14.));
    assert_eq!(row.origin.x + row.size.width, px(376.));

    let bubble = cx
        .debug_bounds("user-bubble-0")
        .expect("the user bubble is shown");
    assert_eq!(bubble.origin.x + bubble.size.width, px(376.));
    assert!(
        bubble.size.width <= px(0.84 * 362.),
        "the bubble is at most 84% of the row: {:?}",
        bubble.size.width
    );

    // At 1024 the same row is back to its desktop bounds.
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(1024.), px(768.)));
    cx.run_until_parked();
    let row = cx
        .debug_bounds("tool-call-row-1")
        .expect("the tool call's row is shown");
    assert_eq!(row, desktop_row);
    assert_ne!(row.origin.x, px(14.), "the desktop keeps its own margins");
}

#[gpui::test]
fn phone_work_rows_are_36px(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    finished_work(&view, cx);
    phone_size(cx);
    let row = cx
        .debug_bounds("tool-call-row-1")
        .expect("the tool call's row is shown");
    assert_eq!(row.size.height, px(36.));

    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(1024.), px(768.)));
    cx.run_until_parked();
    let row = cx
        .debug_bounds("tool-call-row-1")
        .expect("the tool call's row is shown");
    assert_eq!(row.size.height, px(24.));
}

#[gpui::test]
fn a_phone_folds_work_exactly_as_the_desktop(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Fix the login".into()),
                work("read-1", acp::ToolKind::Read, None),
            ],
            cx,
        );
        thread.set_working_for_test(true, cx);
    });
    cx.run_until_parked();
    let rows = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.rows.clone());

    // While the turn runs, the live run is not folded — same rows at both sizes.
    phone_size(cx);
    let phone_running = rows(cx);
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(1024.), px(768.)));
    cx.run_until_parked();
    let desktop_running = rows(cx);
    assert_eq!(phone_running, desktop_running);

    // Finished, the run folds into its line — the same rows at both sizes.
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_working_for_test(false, cx);
        thread.set_status_for_test(ConnectionStatus::Ready, cx);
    });
    cx.run_until_parked();
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(390.), px(660.)));
    cx.run_until_parked();
    let phone_finished = rows(cx);
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(1024.), px(768.)));
    cx.run_until_parked();
    let desktop_finished = rows(cx);
    assert_eq!(phone_finished, desktop_finished);
    assert_ne!(phone_running, phone_finished, "finishing folds the run");
}

#[gpui::test]
fn the_touch_chevron_shows_without_hover(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Run the tests".into()),
                tool_call(acp::ToolCallStatus::Completed),
            ],
            cx,
        );
        thread.set_status_for_test(ConnectionStatus::Ready, cx);
    });
    cx.run_until_parked();
    open_work(&view, cx);
    phone_size(cx);
    assert!(
        cx.debug_bounds("tool-call-chevron-1").is_some(),
        "the chevron has bounds at rest on touch"
    );

    // (The desktop's chevron is `visible_on_hover`: invisible elements still record
    // their bounds, so there is nothing to assert on that side through them.)
}

/// The phone's narrower card scrolls its long diff lines sideways too (topic 7).
#[gpui::test]
fn a_diffs_long_lines_scroll_sideways_on_the_phone(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![Entry::UserMessage("Edit it".into()), long_line_edit()],
            cx,
        );
        thread.set_working_for_test(false, cx);
        thread.set_status_for_test(ConnectionStatus::Ready, cx);
    });
    cx.run_until_parked();
    open_work(&view, cx);
    phone_size(cx);
    click("tool-call-row-1", cx);
    assert_diff_scrolls_sideways(cx);
}
