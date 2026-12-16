//! Tests of the composer's keys for the thread: Up and Down through the queue and the sent
//! prompts, large pastes and pasting them as they are, Zed's queue keys, and the command
//! palette listing them where the composer has focus.

use super::*;

/// The command palette lists what's handled where it was opened (`Window::available_actions`),
/// so the composer's keys are there once it has focus.
#[gpui::test]
fn the_composers_keys_are_in_the_command_palette(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_queued_messages_for_test(
            vec![QueuedMessage {
                id: 3,
                prompt: PromptPart::text("Then the docs"),
                message_id: None,
            }],
            false,
            cx,
        )
    });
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
    for name in [
        "agent::CycleModeSelector",
        "agent::PasteRaw",
        "agent::SendNextQueuedMessage",
        "agent::EditFirstQueuedMessage",
        "agent::ClearMessageQueue",
        "agent::ScrollOutputToPreviousMessage",
        "agent::ScrollOutputToNextMessage",
    ] {
        assert!(available.contains(&name), "{name} is available");
    }
}

fn composer_text(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.composer.read(cx).plain_text())
}

/// Zed's `handle_message_editor_move_up`: Up in the empty composer takes the last queued
/// message into it to edit while it keeps its place in the queue, before any sent prompt.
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
                    message_id: None,
                },
                QueuedMessage {
                    id: 4,
                    prompt: PromptPart::text("And the changelog"),
                    message_id: None,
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
        !sent(&client, cx)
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

/// A recalled message keeps its first line's indentation (t3code's #52566).
#[test]
fn a_recalled_message_keeps_its_first_lines_indentation() {
    let code = "    if ready:\n        print(\"go\")";
    assert_eq!(
        super::super::prompt_history::sent_prompt(code),
        vec![PromptPart::Text(code.into())]
    );
}

/// t3code's large paste: 32 KiB of text or more goes to the thread's machine as a file the
/// message mentions, and Cmd-Shift-V (Zed's PasteRaw) types it in instead.
#[gpui::test]
fn a_large_paste_becomes_a_file(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let uploaded = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    client.update(cx, |client, _| {
        let uploaded = uploaded.clone();
        client.answer_for_test(move |request| match request {
            Request::UploadFile { name, .. } => {
                uploaded.borrow_mut().push(name.clone());
                Some(Response::UploadedFile(
                    format!("/tmp/attachments/files/{name}").into(),
                ))
            }
            _ => None,
        })
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    let long =
        "a log line\n".repeat(super::super::attachments::PASTED_TEXT_ATTACHMENT_THRESHOLD / 10);
    cx.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(long.clone())));
    let uploads = || uploaded.borrow().clone();

    cx.simulate_keystrokes("secondary-v");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "@pasted-text.txt ");
    cx.simulate_keystrokes("secondary-v");
    cx.run_until_parked();
    assert_eq!(uploads(), ["pasted-text.txt", "pasted-text-2.txt"]);
    assert_eq!(
        view.read_with(cx, |view, cx| view.composer_prompt(cx)),
        vec![
            PromptPart::Path("/tmp/attachments/files/pasted-text.txt".into()),
            PromptPart::Text(" ".into()),
            PromptPart::Path("/tmp/attachments/files/pasted-text-2.txt".into()),
            PromptPart::Text(" ".into()),
        ]
    );

    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("", cx))
    });
    cx.simulate_keystrokes("secondary-shift-v");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), long);
    assert_eq!(uploads().len(), 2);

    // Short text is typed in.
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("", cx))
    });
    cx.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("short".into())));
    cx.simulate_keystrokes("secondary-v");
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "short");
}

/// Zed's queue keys act on the queue's next message as its buttons do: Send Now, Edit, and
/// Clear All for the whole queue.
#[gpui::test]
fn zeds_queue_keys_send_edit_and_clear(cx: &mut TestAppContext) {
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
                    message_id: None,
                },
                QueuedMessage {
                    id: 4,
                    prompt: PromptPart::text("And the changelog"),
                    message_id: None,
                },
            ],
            false,
            cx,
        );
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();

    cx.simulate_keystrokes(crate::platform_keys(
        "cmd-shift-alt-enter",
        "ctrl-shift-alt-enter",
    ));
    assert!(
        sent(&client, cx)
            .iter()
            .any(|request| matches!(request, Request::SendQueuedMessageNow { id: 3, .. }))
    );
    cx.simulate_keystrokes(crate::platform_keys("cmd-ctrl-e", "ctrl-alt-e"));
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "Then the docs");
    assert!(
        !sent(&client, cx)
            .iter()
            .any(|request| matches!(request, Request::RemoveQueuedMessage { id: 3, .. }))
    );
    cx.simulate_keystrokes(crate::platform_keys(
        "cmd-alt-backspace",
        "ctrl-alt-backspace",
    ));
    assert!(
        sent(&client, cx)
            .iter()
            .any(|request| matches!(request, Request::ClearQueue(..)))
    );
}
