//! Tests of the composer's keys for the thread: Up and Down through the queue and the sent
//! prompts, and the command palette listing them where the composer has focus.

use super::*;

/// The command palette lists what's handled where it was opened (`Window::available_actions`),
/// so the composer's keys are there once it has focus.
#[gpui::test]
fn the_composers_keys_are_in_the_command_palette(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    let available: Vec<&'static str> = cx.update(|window, cx| {
        window
            .available_actions(cx)
            .iter()
            .map(|action| action.name())
            .collect()
    });
    for name in ["agent::CycleModeSelector"] {
        assert!(available.contains(&name), "{name} is available");
    }
}

fn composer_text(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.composer.read(cx).plain_text())
}

/// Zed's `handle_message_editor_move_up`: Up in the empty composer takes the last queued
/// message back into it to edit, before any sent prompt.
#[gpui::test]
fn up_in_an_empty_composer_edits_the_last_queued_message(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Run the tests".into())], cx);
        thread.set_working_for_test(true, cx);
        thread.set_queued_messages_for_test(
            vec![
                QueuedMessage {
                    id: 3,
                    prompt: PromptPart::text("Then the docs"),
                },
                QueuedMessage {
                    id: 4,
                    prompt: PromptPart::text("And the changelog"),
                },
            ],
            false,
            cx,
        );
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();

    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "And the changelog");
    assert!(
        sent(&client, cx)
            .iter()
            .any(|request| matches!(request, Request::RemoveQueuedMessage { id: 4, .. }))
    );
}

/// t3code's prompt history: Up from the start of the composer steps back through the
/// user's own prompts, mentions as chips again, and Down steps forward, then back to the
/// draft. Up inside the text moves the cursor, and an open menu keeps its keys.
#[gpui::test]
fn up_and_down_step_through_the_sent_prompts(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Run the tests".into()),
                Entry::AgentMessage("Done.".into()),
                Entry::UserMessage("Run the tests".into()),
                Entry::UserMessage("Compare [@README.md](file:///tmp/demo/README.md) again".into()),
            ],
            cx,
        )
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("one\ntwo", cx))
    });
    cx.run_until_parked();

    // From the end of a draft of two lines, Up moves the cursor first, to the start.
    cx.simulate_keystrokes("up");
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "one\ntwo");
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "Compare @README.md again");
    assert_eq!(
        view.read_with(cx, |view, cx| view.composer_prompt(cx)),
        vec![
            PromptPart::Text("Compare ".into()),
            PromptPart::Path("/tmp/demo/README.md".into()),
            PromptPart::Text(" again".into()),
        ]
    );
    // The same prompt twice in a row is one step, and the oldest stays.
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "Run the tests");
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "Run the tests");

    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "Compare @README.md again");
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "one\ntwo");

    // An edited prompt is the user's: Up moves its cursor to the start, and from there Up
    // steps back again, with the edited text as the draft.
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("", cx))
    });
    cx.simulate_keystrokes("up");
    cx.simulate_input("!");
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "Compare @README.md again!");
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "Compare @README.md again");
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "Compare @README.md again!");

    // While the mention menu is open, Up is the menu's.
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("", cx))
    });
    cx.simulate_input("@");
    cx.run_until_parked();
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "@");
}

/// A sent message's mentions come back as what they were; another machine's thread, whose
/// conversation the message doesn't hold, as its name.
#[test]
fn a_sent_message_gives_back_its_mentions() {
    let message = format!(
        "Look at {} and [@Plan](agentz://thread/7), not [@Theirs](agentz://thread/devbox1/3)",
        image_id().markdown_link()
    );
    assert_eq!(
        super::super::prompt_history::sent_prompt(&message),
        vec![
            PromptPart::Text("Look at ".into()),
            PromptPart::Image(image_id()),
            PromptPart::Text(" and ".into()),
            PromptPart::Thread(ThreadId(7)),
            PromptPart::Text(", not @Theirs".into()),
        ]
    );
}
