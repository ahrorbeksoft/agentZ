//! Tests of the phone's message actions (`design/mobile-view`, topic 16 A/B): the touch
//! reply footer's 44 × 44 Copy and More, the sheets More and the long press open, and the
//! desktop keeping its hover footer.

use super::*;

fn phone_size(cx: &mut VisualTestContext) {
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(390.), px(660.)));
    cx.run_until_parked();
}

/// A finished turn: the user's message, the agent's reply, and a completed tool call.
fn finished_thread(view: &Entity<AgentView>, cx: &mut VisualTestContext) {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Fix the login".into()),
                Entry::AgentMessage("Fixed, the redirect loop is gone.".into()),
                tool_call(acp::ToolCallStatus::Completed),
            ],
            cx,
        );
        thread.set_status_for_test(ConnectionStatus::Ready, cx);
    });
    cx.run_until_parked();
}

#[gpui::test]
fn the_touch_footer_and_sheets_copy(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    finished_thread(&view, cx);
    open_work(&view, cx);
    phone_size(cx);

    // The footer's Copy and More are 44×44 tap targets.
    let copy = cx
        .debug_bounds("copy-reply-1")
        .expect("the Copy target is shown");
    assert_eq!(copy.size.width, px(44.));
    assert_eq!(copy.size.height, px(44.));
    let more = cx
        .debug_bounds("reply-more-1")
        .expect("the More target is shown");
    assert_eq!(more.size.width, px(44.));
    assert_eq!(more.size.height, px(44.));

    // Copy copies the reply and shows a check for two seconds.
    click("copy-reply-1", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("Fixed, the redirect loop is gone."));
    assert!(cx.debug_bounds("copied-reply-1").is_some());
    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    assert!(cx.debug_bounds("copied-reply-1").is_none());

    // More opens the Response sheet with its labelled rows.
    cx.simulate_click(more.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("phone-sheet").is_some());
    assert!(cx.debug_bounds("message-action-copy").is_some());
    assert!(cx.debug_bounds("message-action-reply").is_some());
    assert!(cx.debug_bounds("message-action-read-aloud").is_some());

    // Copy in it copies the reply, and closes the sheet.
    click("message-action-copy", cx);
    assert!(cx.debug_bounds("phone-sheet").is_none());
    let copied = cx.read_from_clipboard().expect("the reply is copied");
    assert_eq!(
        copied.text().as_deref(),
        Some("Fixed, the redirect loop is gone."),
        "{copied:?}"
    );

    // A long press on the user's bubble opens the Message sheet, and Copy Message copies it.
    let bubble = cx
        .debug_bounds("user-bubble-0")
        .expect("the user bubble is shown");
    let position = bubble.center();
    cx.update(|window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::Touch(gpui::TouchEvent {
                id: gpui::TouchId(1),
                phase: gpui::TouchPhase::Started,
                position,
                predicted_position: None,
                force: None,
            }),
            cx,
        );
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(501));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::Touch(gpui::TouchEvent {
                id: gpui::TouchId(1),
                phase: gpui::TouchPhase::Ended,
                position,
                predicted_position: None,
                force: None,
            }),
            cx,
        );
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("phone-sheet").is_some(),
        "the long press opens the sheet"
    );
    assert!(
        cx.debug_bounds("message-action-edit").is_some()
            || cx.debug_bounds("message-action-copy").is_some(),
        "the Message sheet has the message's rows"
    );
    click("message-action-copy", cx);
    let copied = cx.read_from_clipboard().expect("the message is copied");
    assert!(
        copied
            .text()
            .is_some_and(|text| text.contains("Fix the login")),
        "{copied:?}"
    );

    // A tap — not a long press — on a tool row still toggles it, the sensor in place.
    let row = cx
        .debug_bounds("tool-call-row-2")
        .expect("the tool row is shown");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
    assert!(
        cx.debug_bounds("tool-call-output-2").is_some(),
        "the tap still opens the tool call"
    );

    // At 1024 there is no More target: the footer's own buttons show on hover as today.
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(1024.), px(768.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("reply-more-1").is_none());
    assert!(cx.debug_bounds("fork-reply-1").is_some());
}
