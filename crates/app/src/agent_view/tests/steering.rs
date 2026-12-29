//! Tests of queueing and steering from the composer while the agent works.

use super::*;

/// Even when the agent can take a message into its turn, Enter first queues what's typed. The
/// working composer's one button is Send with text and Stop with none; Enter again in the
/// focused, empty composer steers the first queued message.
#[gpui::test]
fn enter_queues_then_enter_again_steers(cx: &mut TestAppContext) {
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

    cx.run_until_parked();
    assert!(cx.debug_bounds("ICON-Stop").is_some());
    assert!(cx.debug_bounds("send-icon-send").is_none());

    cx.simulate_input("Use tabs");
    cx.run_until_parked();
    // One button: typing mid-turn turns Stop into the regular Send, no Steer pill.
    assert!(cx.debug_bounds("ICON-Stop").is_none());
    assert!(cx.debug_bounds("send-icon-send").is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(sent(&client, cx).iter().any(|request| matches!(request,
        Request::QueueMessage { prompt, .. } if *prompt == PromptPart::text("Use tabs"))));
    assert!(
        !sent(&client, cx)
            .iter()
            .any(|request| matches!(request, Request::Prompt { .. }))
    );

    thread.update(cx, |thread, cx| {
        thread.set_queued_messages_for_test(
            vec![QueuedMessage {
                id: 7,
                prompt: PromptPart::text("Use tabs"),
                message_id: None,
            }],
            false,
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("ICON-Stop").is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        sent(&client, cx)
            .iter()
            .any(|request| matches!(request, Request::SteerQueuedMessage { id: 7, .. }))
    );
}

/// A queued message's Edit keeps it in the queue while it changes in the composer; sending
/// the edited text updates that same message in place.
#[gpui::test]
fn editing_a_queued_message_updates_it_in_place(cx: &mut TestAppContext) {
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
                message_id: None,
            }],
            false,
            cx,
        );
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    view.update(cx, |view, cx| {
        view.queue_expanded = true;
        cx.notify();
    });

    view.update_in(cx, |view, window, cx| {
        view.edit_queued_message(7, window, cx)
    });
    cx.run_until_parked();
    assert!(
        !sent(&client, cx)
            .iter()
            .any(|request| matches!(request, Request::RemoveQueuedMessage { id: 7, .. }))
    );
    assert!(cx.debug_bounds("queued-editing-0").is_some());

    cx.simulate_input(" and the changelog");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(sent(&client, cx).iter().any(|request| matches!(request,
        Request::UpdateQueuedMessage { id: 7, prompt, .. }
            if *prompt == PromptPart::text("Then the docs and the changelog"))));
    assert!(
        !sent(&client, cx)
            .iter()
            .any(|request| matches!(request, Request::QueueMessage { .. }))
    );

    // The connection dropped with it: only the composer has the edit, to send again.
    let composer = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let text = view.composer.read(cx).plain_text();
            (text, view.editing_queued_message(cx))
        })
    };
    assert_eq!(
        composer(cx),
        ("Then the docs and the changelog".to_string(), Some(7))
    );
    assert!(cx.debug_bounds("composer-error").is_some(), "it says so");
    client.update(cx, |client, _| {
        client.answer_for_test(|request| {
            matches!(request, Request::UpdateQueuedMessage { .. }).then_some(Response::Ok)
        })
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(composer(cx), (String::new(), None));
}

/// Escape leaves a queued message's edit and clears the composer without stopping the turn.
#[gpui::test]
fn escape_leaves_a_queued_messages_edit(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    thread.update(cx, |thread, cx| {
        thread.set_working_for_test(true, cx);
        thread.set_queued_messages_for_test(
            vec![QueuedMessage {
                id: 7,
                prompt: PromptPart::text("Then the docs"),
                message_id: None,
            }],
            false,
            cx,
        );
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));

    view.update_in(cx, |view, window, cx| {
        view.edit_queued_message(7, window, cx)
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |view, cx| view.composer.read(cx).plain_text()),
        ""
    );
    assert!(
        !sent(&client, cx)
            .iter()
            .any(|request| matches!(request, Request::Cancel(..)))
    );
}

/// If the message leaves the queue during its edit, what the composer holds is a normal
/// draft again: Enter queues it as a new message rather than updating a message that's gone.
#[gpui::test]
fn an_edit_of_a_message_gone_from_the_queue_sends_normally(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    thread.update(cx, |thread, cx| {
        thread.set_working_for_test(true, cx);
        thread.set_queued_messages_for_test(
            vec![QueuedMessage {
                id: 7,
                prompt: PromptPart::text("Then the docs"),
                message_id: None,
            }],
            false,
            cx,
        );
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));

    view.update_in(cx, |view, window, cx| {
        view.edit_queued_message(7, window, cx)
    });
    thread.update(cx, |thread, cx| {
        thread.set_queued_messages_for_test(vec![], false, cx)
    });
    cx.run_until_parked();
    cx.simulate_input(" instead");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(sent(&client, cx).iter().any(|request| matches!(request,
        Request::QueueMessage { prompt, .. }
            if *prompt == PromptPart::text("Then the docs instead"))));
    assert!(
        !sent(&client, cx)
            .iter()
            .any(|request| matches!(request, Request::UpdateQueuedMessage { .. }))
    );
}
