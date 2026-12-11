//! Tests of steering and queueing from the composer, and of editing queued messages in it.

use super::*;

/// Enter steers a message into a working agent that takes steering; holding ⌘ turns the
/// button into Queue, and ⌘↵ sends it to the queue instead (`design/composer-subthreads`,
/// topic 2 B).
#[gpui::test]
fn enter_steers_and_cmd_enter_queues(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Run the tests".into())], cx);
        thread.set_working_for_test(true, cx);
        thread.update_state_for_test(|state| state.supports_steering = true, cx);
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));

    cx.simulate_input("Use tabs");
    cx.run_until_parked();
    assert!(cx.debug_bounds("stop-box").is_some());
    assert!(cx.debug_bounds("send-message-steer").is_some());
    assert!(cx.debug_bounds("send-message-queue").is_none());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(sent(&client, cx).iter().any(|request| matches!(request,
        Request::SteerMessage { prompt, .. } if *prompt == PromptPart::text("Use tabs"))));
    assert!(
        !sent(&client, cx)
            .iter()
            .any(|request| matches!(request, Request::QueueMessage { .. }))
    );

    cx.simulate_input("Then the docs");
    let secondary = cx.update(|_, cx| gpui::Modifiers::secondary_key(cx));
    cx.simulate_modifiers_change(secondary);
    cx.run_until_parked();
    assert!(cx.debug_bounds("send-message-queue").is_some());
    assert!(cx.debug_bounds("send-message-steer").is_none());
    cx.simulate_modifiers_change(gpui::Modifiers::none());
    cx.simulate_keystrokes(crate::platform_keys("cmd-enter", "ctrl-enter"));
    cx.run_until_parked();
    assert!(sent(&client, cx).iter().any(|request| matches!(request,
        Request::QueueMessage { prompt, .. } if *prompt == PromptPart::text("Then the docs"))));
    assert_eq!(
        sent(&client, cx)
            .iter()
            .filter(|request| matches!(request, Request::SteerMessage { .. }))
            .count(),
        1,
        "the queued message didn't steer"
    );
}

/// Sending an edit replaces its queued message in place, and the composer gets back what
/// was typed before the edit (`design/composer-subthreads`, topic 3 A).
#[gpui::test]
fn updating_a_queued_message_keeps_its_place_and_the_draft(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Run the tests".into())], cx);
        thread.set_working_for_test(true, cx);
        thread.set_queued_messages_for_test(
            vec![QueuedMessage {
                id: 7,
                prompt: PromptPart::text("Then the docs"),
            }],
            cx,
        );
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("Draft after the edit");
    cx.run_until_parked();

    view.update_in(cx, |view, window, cx| {
        view.edit_queued_message(7, window, cx)
    });
    cx.simulate_input(" and the changelog");
    cx.run_until_parked();
    assert!(cx.debug_bounds("send-message-update").is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert!(sent(&client, cx).iter().any(|request| matches!(request,
        Request::UpdateQueuedMessage { id: 7, prompt, .. }
            if *prompt == PromptPart::text("Then the docs and the changelog"))));
    assert!(
        !sent(&client, cx)
            .iter()
            .any(|request| matches!(request, Request::QueueMessage { .. })),
        "the update doesn't queue another message"
    );
    let composer = view.read_with(cx, |view, cx| view.composer.read(cx).plain_text());
    assert_eq!(composer, "Draft after the edit");
    assert!(cx.debug_bounds("cancel-queued-edit").is_none());
}

/// A queue change with no entry change ends the edit at once: the message may have been
/// removed by another client, and the composer gets its untouched draft back.
#[gpui::test]
fn a_queued_edit_ends_as_soon_as_its_message_leaves_the_queue(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Run the tests".into())], cx);
        thread.set_working_for_test(true, cx);
        thread.set_queued_messages_for_test(
            vec![QueuedMessage {
                id: 7,
                prompt: PromptPart::text("Then the docs"),
            }],
            cx,
        );
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("Draft after the edit");
    cx.run_until_parked();
    view.update_in(cx, |view, window, cx| {
        view.edit_queued_message(7, window, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("cancel-queued-edit").is_some());

    thread.update(cx, |thread, cx| {
        thread.set_queued_messages_for_test(Vec::new(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("cancel-queued-edit").is_none());
    let composer = view.read_with(cx, |view, cx| view.composer.read(cx).plain_text());
    assert_eq!(composer, "Draft after the edit");
}
