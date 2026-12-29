//! The user's own long messages, cut to their first lines until they're opened.

use super::*;

/// The numbered lines of a message, one of them holding `word`.
fn lines(count: usize, word: &str) -> String {
    (1..=count)
        .map(|line| {
            if line == count {
                format!("line {line} {word}")
            } else {
                format!("line {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn height(selector: &'static str, cx: &mut VisualTestContext) -> Pixels {
    cx.debug_bounds(selector).expect(selector).size.height
}

/// Over 16 lines a message shows 12, and Show Full Message the rest until Show Less; one of 14
/// is never cut.
#[gpui::test]
fn a_long_message_shows_its_first_lines(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage(lines(14, "end")),
                Entry::AgentMessage("Done.".into()),
                Entry::UserMessage(lines(40, "coupon")),
                Entry::AgentMessage("Done too.".into()),
            ],
            cx,
        )
    });
    cx.simulate_resize(gpui::size(px(1200.), px(2400.)));
    cx.run_until_parked();

    assert!(cx.debug_bounds("show-full-message-0").is_none());
    let line = height("user-bubble-0", cx) - px(16.);
    let line = line / 14.;
    assert_eq!(height("long-message-2", cx), line * 12.);

    click_on("show-full-message-2", cx);
    cx.executor()
        .advance_clock(crate::animated_height::HEIGHT_DURATION * 2);
    cx.run_until_parked();
    assert_eq!(height("long-message-2", cx), line * 40.);

    click_on("show-full-message-2", cx);
    cx.executor()
        .advance_clock(crate::animated_height::HEIGHT_DURATION * 2);
    cx.run_until_parked();
    assert_eq!(height("long-message-2", cx), line * 12.);
}

/// Find opens the message its match is in, as the match would be out of sight.
#[gpui::test]
fn find_opens_a_long_message(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage(lines(40, "coupon")),
                Entry::AgentMessage("Done.".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    view.update_in(cx, |view, window, cx| {
        view.find_at_message("coupon".into(), 0, window, cx)
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.expanded_messages.contains(&0)));
}

/// Closing one whose start is scrolled away goes back to its start, so its end and the reply
/// stay in view rather than what comes long after.
#[gpui::test]
fn closing_a_long_message_from_its_end_keeps_it_in_view(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut entries = vec![Entry::UserMessage(lines(80, "coupon"))];
    for index in 0..30 {
        entries.push(Entry::AgentMessage(format!(
            "Reply {index}.\n\nMore of it."
        )));
        entries.push(Entry::UserMessage(format!("Question {index}")));
    }
    thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();
    let row = view.update(cx, |view, cx| {
        let row = view.entry_row(0);
        view.expanded_messages.insert(0);
        view.remeasure_entry(0);
        view.list_state.scroll_to(gpui::ListOffset {
            item_ix: row,
            offset_in_item: px(1400.),
        });
        cx.notify();
        row
    });
    cx.run_until_parked();
    click_on("show-full-message-0", cx);
    cx.executor()
        .advance_clock(crate::animated_height::HEIGHT_DURATION * 2);
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |view, _| view.list_state.logical_scroll_top().item_ix),
        row
    );
    let button = cx
        .debug_bounds("show-full-message-0")
        .expect("Show Full Message in view");
    let conversation = cx.debug_bounds("agent-conversation").expect("it");
    assert!(conversation.contains(&button.center()));
}

/// On a phone the text is larger, and so is what decides whether it's cut: what's measured is as
/// tall as what's drawn.
#[gpui::test]
fn a_phones_long_message_is_measured_as_its_drawn(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let text = "Checkout is slow on phones, and I think it's the order summary. ".repeat(14);
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage(text),
                Entry::AgentMessage("Done.".into()),
            ],
            cx,
        )
    });
    cx.simulate_resize(gpui::size(px(390.), px(1600.)));
    cx.run_until_parked();
    click_on("show-full-message-0", cx);
    cx.executor()
        .advance_clock(crate::animated_height::HEIGHT_DURATION * 2);
    cx.run_until_parked();
    let measured = view.read_with(cx, |view, _| {
        view.measured_texts
            .borrow()
            .get(&(0, 0))
            .map(|measured| measured.height)
    });
    assert_eq!(measured, Some(height("long-message-0", cx)));
}

/// The first message waits for its worktree cut as its entry will be, so nothing moves once
/// that takes its place, and opens there too.
#[gpui::test]
fn a_long_message_waiting_for_its_workspace_is_cut(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let message = lines(40, "coupon");
    let setup = WorkspaceSetup::new(
        projects::WorkspaceKind::Worktree,
        "main".into(),
        message.clone(),
        false,
    );
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(Vec::new(), cx);
        thread.update_state_for_test(|state| state.workspace_setup = Some(setup), cx);
    });
    cx.simulate_resize(gpui::size(px(1200.), px(2400.)));
    cx.run_until_parked();
    let waiting = height("long-message-0", cx);
    click_on("show-full-message-0", cx);
    assert!(height("long-message-0", cx) > waiting);
    click_on("show-full-message-0", cx);

    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.workspace_setup = None, cx);
        thread.set_entries_for_test(vec![Entry::UserMessage(message)], cx);
    });
    cx.run_until_parked();
    assert_eq!(height("long-message-0", cx), waiting);
}
