//! Tests of queueing and steering from the composer while the agent works.

use super::*;

/// Even when the agent can take a message into its turn, Enter first queues what's typed. The
/// working composer's one button is Queue with text and Stop with none; Enter again in the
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
    assert!(cx.debug_bounds("send-icon-queue").is_none());
    assert!(cx.debug_bounds("send-icon-send").is_none());

    cx.simulate_input("Use tabs");
    cx.run_until_parked();
    // Topic 7 A: Stop stays beside the "Steer ↵" pill when typing mid-turn.
    assert!(cx.debug_bounds("ICON-Stop").is_some());
    assert!(cx.debug_bounds("send-icon-queue").is_some());
    assert!(cx.debug_bounds("send-icon-send").is_none());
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

/// A queued message's Edit takes it out of the queue and back into the composer; sending the
/// edited text queues it again while the agent works.
#[gpui::test]
fn editing_a_queued_message_queues_the_edited_text(cx: &mut TestAppContext) {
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
    assert!(
        sent(&client, cx)
            .iter()
            .any(|request| matches!(request, Request::RemoveQueuedMessage { id: 7, .. }))
    );
    cx.simulate_input(" and the changelog");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(sent(&client, cx).iter().any(|request| matches!(request,
        Request::QueueMessage { prompt, .. }
            if *prompt == PromptPart::text("Then the docs and the changelog"))));
}
