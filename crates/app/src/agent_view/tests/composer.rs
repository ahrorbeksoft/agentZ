//! Tests of the composer: unsent text, renaming, new lines and sending, @-mentions, its menu,
//! queued messages and drafts.

use super::*;

#[gpui::test]
fn unsent_text_comes_back_and_goes_when_discarded(cx: &mut TestAppContext) {
    let (view, cx) = open(3, false, cx);
    let composer_text = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string())
    };
    assert_eq!(composer_text(cx), "Fix the login");
    assert!(view.read_with(cx, |view, cx| view.is_draft(cx)));
    assert!(!view.read_with(cx, |view, cx| view.is_untouched_draft(cx)));

    // Another window's save leaves this composer alone, and so does that text going, as when
    // it's sent there: this one's is kept again.
    let requests = record_requests(&view, cx);
    let store = view.read_with(cx, |view, _| view.store.clone());
    let show = |text: Option<&str>, cx: &mut VisualTestContext| {
        store.update(cx, |store, cx| store.set_snapshot(snapshot(text), cx));
        cx.run_until_parked();
    };
    show(Some("Fix the login page"), cx);
    assert_eq!(composer_text(cx), "Fix the login");
    show(None, cx);
    assert_eq!(composer_text(cx), "Fix the login");
    cx.executor().advance_clock(UNSENT_TEXT_SAVE_DELAY * 2);
    cx.run_until_parked();
    assert!(requests.borrow().contains(&Request::SetUnsentText {
        thread_id: ThreadId(3),
        text: Some("Fix the login".into()),
        mentions: Vec::new(),
    }));

    // Discarding the text this composer saved empties it.
    show(Some("Fix the login"), cx);
    show(None, cx);
    assert_eq!(composer_text(cx), "");
    assert!(view.read_with(cx, |view, cx| view.is_untouched_draft(cx)));
}

/// A draft discarded in this app stays so, though what was typed last wasn't saved yet.
#[gpui::test]
fn a_discarded_draft_takes_what_was_typed_last(cx: &mut TestAppContext) {
    let (view, cx) = open(3, false, cx);
    let requests = record_requests(&view, cx);
    view.update(cx, |view, cx| view.type_for_test("Fix the login page", cx));
    let store = view.read_with(cx, |view, _| view.store.clone());
    store.update(cx, |store, cx| store.discard_draft(ThreadId(3), cx));
    cx.run_until_parked();
    store.update(cx, |store, cx| store.set_snapshot(snapshot(None), cx));
    cx.executor().advance_clock(UNSENT_TEXT_SAVE_DELAY * 2);
    cx.run_until_parked();
    let text = view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string());
    assert_eq!(text, "");
    let saved: Vec<Option<String>> = requests
        .borrow()
        .iter()
        .filter_map(|request| match request {
            Request::SetUnsentText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(saved, [None]);
}

/// What's typed while the machine is gone, or just before it went, is saved once it's back.
#[gpui::test]
fn text_typed_offline_is_saved_once_back(cx: &mut TestAppContext) {
    use crate::server_client::MachineStatus;

    let (view, cx) = open(1, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let type_text = |text: &'static str, cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| view.type_for_test(text, cx));
        cx.executor().advance_clock(UNSENT_TEXT_SAVE_DELAY * 2);
        cx.run_until_parked();
    };
    let go = |status: MachineStatus, cx: &mut VisualTestContext| {
        client.update(cx, |client, cx| client.set_status_for_test(status, cx));
        cx.run_until_parked();
        cx.executor().advance_clock(UNSENT_TEXT_SAVE_DELAY * 2);
        cx.run_until_parked();
    };
    let saved = |requests: &RefCell<Vec<Request>>| {
        requests
            .borrow()
            .iter()
            .filter_map(|request| match request {
                Request::SetUnsentText { text, .. } => text.clone(),
                _ => None,
            })
            .collect::<Vec<String>>()
    };

    // On its way as the machine drops: the save fails.
    type_text("half a", cx);
    go(MachineStatus::Reconnecting("timed out".into()), cx);
    let requests = record_requests(&view, cx);
    go(MachineStatus::Online, cx);
    assert_eq!(saved(&requests), ["half a"]);

    // Typed while it's gone: nothing is sent until it's back.
    go(MachineStatus::Reconnecting("timed out".into()), cx);
    type_text("half a thought", cx);
    assert_eq!(saved(&requests), ["half a"]);
    go(MachineStatus::Online, cx);
    assert_eq!(saved(&requests), ["half a", "half a thought"]);
}

/// Renaming in the header follows the cursor past the field's end, as a browser's field
/// does, on one line.
#[gpui::test]
fn the_headers_rename_follows_the_cursor(cx: &mut TestAppContext) {
    use gpui::EntityInputHandler as _;
    let (view, cx) = open(2, false, cx);
    view.update_in(cx, |view, window, cx| view.start_rename(window, cx));
    cx.run_until_parked();
    let rename = view.read_with(cx, |view, _| view.rename_input.clone());
    let focus = rename.read_with(cx, |rename, cx| rename.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    let one_line = cx
        .debug_bounds("header-rename")
        .expect("the rename is shown")
        .size
        .height;
    cx.simulate_input(&"a title far longer than the header has room for ".repeat(10));
    cx.run_until_parked();
    let cursor = rename
        .update_in(cx, |rename, window, cx| {
            let end = rename.text().len();
            rename.bounds_for_range(end..end, Bounds::default(), window, cx)
        })
        .expect("the field is laid out");
    let frame = cx
        .debug_bounds("header-rename")
        .expect("the rename is shown");
    assert!(
        frame.left() <= cursor.left() && cursor.left() < frame.right(),
        "the cursor {cursor:?} is outside the field {frame:?}"
    );
    assert_eq!(frame.size.height, one_line);
}

#[gpui::test]
fn the_composer_takes_several_lines_and_has_a_menu(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("one");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("two");
    let text = view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string());
    assert_eq!(text, "one\ntwo");

    cx.run_until_parked();
    let bounds = cx.debug_bounds("composer").expect("the composer");
    let position = gpui::point(bounds.left() + px(4.), bounds.top() + px(8.));
    cx.simulate_mouse_down(position, gpui::MouseButton::Right, gpui::Modifiers::none());
    cx.run_until_parked();
    let has_menu = view.read_with(cx, |view, cx| view.composer.read(cx).has_edit_menu());
    assert!(has_menu);
    // With nothing selected Cut is disabled: it changes nothing. Paste as Plain Text is
    // there for the composer, which pastes through its owner.
    assert!(cx.debug_bounds("MENU_ITEM-Cut").is_some());
    assert!(cx.debug_bounds("MENU_ITEM-Paste as Plain Text").is_some());
    click_on("MENU_ITEM-Cut", cx);
    let text = view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string());
    assert_eq!(text, "one\ntwo");
}

/// t3code's editor rests two lines tall, so a second line doesn't grow it, and a third does.
#[gpui::test]
fn the_composer_rests_two_lines_tall(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    cx.run_until_parked();
    let height = |cx: &mut VisualTestContext| {
        cx.debug_bounds("composer")
            .expect("the composer")
            .size
            .height
    };
    let empty = height(cx);
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("one");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("two");
    cx.run_until_parked();
    assert_eq!(height(cx), empty, "two lines fit in its resting height");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("three");
    cx.run_until_parked();
    assert!(height(cx) > empty, "a third line grows it");
}

/// Send is a matched 30 px circle (`design/model-picker-3`, topics 6 B & 7 A) that grows 5%
/// under the pointer over its box's edges, so the footer doesn't move.
#[gpui::test]
fn send_is_30_px_and_grows_under_the_pointer(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_status_for_test(ConnectionStatus::Ready, cx)
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("hello");
    cx.run_until_parked();
    assert!(cx.debug_bounds("send-icon-send").is_some());
    assert!(cx.debug_bounds("ICON-Stop").is_none());
    let send_box = cx.debug_bounds("send-box").expect("Send's box");
    assert_eq!(send_box.size, gpui::size(px(30.), px(30.)));
    let send = cx.debug_bounds("send-message").expect("Send");
    assert_eq!(send.size, send_box.size);
    let footer = cx.debug_bounds("composer-footer").expect("the footer");

    cx.simulate_mouse_move(send.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
    let hovered = cx.debug_bounds("send-message").expect("Send");
    // 31.5 px, which layout rounds to whole pixels.
    for side in [hovered.size.width, hovered.size.height] {
        assert!((side - px(31.5)).abs() <= px(0.6), "{side:?}");
    }
    let moved = hovered.center() - send.center();
    assert!(
        moved.x.abs() <= px(0.5) && moved.y.abs() <= px(0.5),
        "it grows around its center"
    );
    assert_eq!(cx.debug_bounds("send-box"), Some(send_box));
    assert_eq!(cx.debug_bounds("composer-footer"), Some(footer));
}

#[gpui::test]
fn enter_makes_a_new_line_when_a_modifier_sends(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.use_modifier_to_send = true, cx)
        })
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    cx.simulate_input("one");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("two");
    let text = view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string());
    assert_eq!(text, "one\ntwo");
}

#[gpui::test]
fn at_mentions_files_and_threads(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::ListFiles(_) => Some(Response::Files(agentz_protocol::FileListing {
                root: "/tmp/demo".into(),
                entries: ["src/total.ts", "README.md"]
                    .into_iter()
                    .map(|path| agentz_protocol::FileEntry {
                        path: path.into(),
                        is_dir: false,
                    })
                    .collect(),
            })),
            _ => None,
        })
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("look at @tot");
    cx.run_until_parked();
    let labels = view.read_with(cx, |view, _| {
        view.mention_matches
            .iter()
            .map(|found| found.label.to_string())
            .collect::<Vec<_>>()
    });
    assert_eq!(labels, ["total.ts"]);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    // Threads too: thread 1 is the project's other thread.
    cx.simulate_input("and @new");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let (text, prompt) = view.read_with(cx, |view, cx| {
        (
            view.composer.read(cx).plain_text(),
            view.composer_prompt(cx),
        )
    });
    assert_eq!(text, "look at @total.ts and @New thread ");
    assert_eq!(
        prompt,
        [
            PromptPart::Text("look at ".into()),
            PromptPart::Path("/tmp/demo/src/total.ts".into()),
            PromptPart::Text(" and ".into()),
            PromptPart::Thread(ThreadId(1)),
            PromptPart::Text(" ".into()),
        ]
    );
}

/// @ goes on past a space while a name goes on that way, and lets the rest of a sentence be.
#[gpui::test]
fn at_finds_names_with_spaces(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::ListFiles(_) => Some(Response::Files(agentz_protocol::FileListing {
                root: "/tmp/demo".into(),
                entries: ["docs/Meeting notes.md", "meeting.rs"]
                    .into_iter()
                    .map(|path| agentz_protocol::FileEntry {
                        path: path.into(),
                        is_dir: false,
                    })
                    .collect(),
            })),
            _ => None,
        })
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    let found = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        view.read_with(cx, |view, _| {
            let is_open = view.mention_query.is_some();
            let names = view.mention_matches.iter();
            let names: Vec<_> = names.map(|found| found.label.to_string()).collect();
            is_open.then_some(names)
        })
    };
    cx.simulate_input("see @meeting not");
    assert_eq!(found(cx), Some(vec!["Meeting notes.md".to_string()]));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let prompt = view.read_with(cx, |view, cx| view.composer_prompt(cx));
    assert!(prompt.contains(&PromptPart::Path("/tmp/demo/docs/Meeting notes.md".into())));

    // Past the chip, and after a name left as a word, it's a sentence.
    cx.simulate_input("and more");
    assert_eq!(found(cx), None);
    cx.simulate_input(" @meeting.rs is short");
    assert_eq!(found(cx), None);
}

/// `design/artifacts-2` topic 20: @ lists artifacts first, this thread's, then the
/// project's, then any other's, and a mention is a short reference the agent reads it by.
#[gpui::test]
fn at_mentions_artifacts_this_threads_first(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let now = crate::clock::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64);
    let artifact = |id: &str, title: &str, thread: u64, project: u64, minutes_ago: u64| Artifact {
        id: ArtifactId(id.into()),
        title: title.into(),
        kind: ArtifactKind::Document,
        versions: vec![agentz_protocol::artifacts::ArtifactVersion {
            published_at: now - minutes_ago * 60_000,
            bytes: 1,
            files: Vec::new(),
        }],
        thread_id: Some(ThreadId(thread)),
        project_id: Some(ProjectId(project)),
        agent_id: None,
        preview: String::new(),
        design: None,
        frame_key: "key".into(),
    };
    // Newest first would put them the other way around.
    let artifacts = vec![
        artifact("mine", "Plan notes", 2, 1, 30),
        artifact("project", "Plan for login", 1, 1, 20),
        artifact("elsewhere", "Planning research", 9, 2, 10),
        artifact("other", "Release notes", 2, 1, 5),
    ];
    client.update(cx, |client, cx| {
        client.set_artifacts_for_test(
            agentz_protocol::artifacts::Artifacts {
                artifacts,
                pages: None,
            },
            cx,
        )
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("@plan");
    cx.run_until_parked();
    let found = view.read_with(cx, |view, _| {
        view.mention_matches
            .iter()
            .filter(|found| matches!(found.target, MentionTarget::Artifact { .. }))
            .map(|found| (found.label.to_string(), found.detail.to_string()))
            .collect::<Vec<_>>()
    });
    let pair = |label: &str, detail: &str| (label.to_string(), detail.to_string());
    assert_eq!(
        found,
        [
            pair("Plan notes", "This thread"),
            pair("Plan for login", "New thread"),
            pair("Planning research", "From a deleted thread"),
        ]
    );

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let prompt = view.read_with(cx, |view, cx| view.composer_prompt(cx));
    assert_eq!(
        prompt,
        [
            PromptPart::Conversation {
                uri: "agentz://artifact/mine/1".into(),
                title: "Plan notes".into(),
                text: "Plan notes: a document (v1), from this thread.\nRead it with \
                       agentz_artifact_read {\"artifactId\":\"mine\",\"version\":1}."
                    .into(),
            },
            PromptPart::Text(" ".into()),
        ]
    );
}

#[gpui::test]
fn the_plus_menus_artifacts_lists_only_artifacts(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        client.answer_for_test(|request| match request {
            Request::ListFiles(_) => Some(Response::Files(agentz_protocol::FileListing {
                root: "/tmp/demo".into(),
                entries: vec![agentz_protocol::FileEntry {
                    path: "README.md".into(),
                    is_dir: false,
                }],
            })),
            _ => None,
        });
        client.set_artifacts_for_test(
            agentz_protocol::artifacts::Artifacts {
                artifacts: vec![Artifact {
                    id: ArtifactId("notes".into()),
                    title: "Plan notes".into(),
                    kind: ArtifactKind::Document,
                    versions: vec![agentz_protocol::artifacts::ArtifactVersion {
                        published_at: 0,
                        bytes: 1,
                        files: Vec::new(),
                    }],
                    thread_id: Some(ThreadId(2)),
                    project_id: Some(ProjectId(1)),
                    agent_id: None,
                    preview: String::new(),
                    design: None,
                    frame_key: "key".into(),
                }],
                pages: None,
            },
            cx,
        )
    });
    let labels = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.mention_matches
                .iter()
                .map(|found| found.label.to_string())
                .collect::<Vec<_>>()
        })
    };
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("@");
    cx.run_until_parked();
    assert_eq!(labels(cx), ["Plan notes", "README.md", "New thread"]);
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();

    click_on("add-context", cx);
    click_on("MENU_ITEM-Artifacts", cx);
    let text = view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string());
    assert_eq!(text, "@");
    assert_eq!(labels(cx), ["Plan notes"]);
}

/// A message typed while the agent works goes to the queue the server keeps, and the
/// queue opens to show it, also after the user closed it.
#[gpui::test]
fn messages_typed_while_the_agent_works_queue_on_the_server(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Run the tests".into())], cx);
        thread.set_working_for_test(true, cx);
    });
    view.update(cx, |view, _| view.queue_expanded = false);
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("Then the docs");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let sent = sent(&client, cx);
    assert!(sent.iter().any(|request| matches!(request,
        Request::QueueMessage { prompt, .. } if *prompt == PromptPart::text("Then the docs"))));
    assert!(
        !sent
            .iter()
            .any(|request| matches!(request, Request::Prompt { .. }))
    );
    thread.update(cx, |thread, cx| {
        thread.set_queued_messages_for_test(
            vec![QueuedMessage {
                id: 1,
                prompt: PromptPart::text("Then the docs"),
                message_id: None,
            }],
            false,
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("queued-messages").is_some());
}

/// The queued message that couldn't be sent says why under its text, wherever it is in the
/// queue, and the others don't.
#[gpui::test]
fn a_queued_message_that_couldnt_be_sent_says_why(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let queued = |id, text: &str| QueuedMessage {
        id,
        prompt: PromptPart::text(text),
        message_id: None,
    };
    thread.update(cx, |thread, cx| {
        thread.set_queued_messages_for_test(
            vec![queued(3, "Then the docs"), queued(4, "And the changelog")],
            false,
            cx,
        );
        thread.update_state_for_test(
            |state| {
                state.queue_refusal = Some(QueueRefusal {
                    message: 4,
                    reason: "Its folder is gone".into(),
                })
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("queued-refusal-0").is_none());
    let reason = cx
        .debug_bounds("queued-refusal-1")
        .expect("why it's still here");
    let queue = cx.debug_bounds("queued-messages").expect("the queue");
    assert!(reason.size.height > px(0.) && reason.bottom() <= queue.bottom());

    // Sent, or taken out by another app.
    thread.update(cx, |thread, cx| {
        thread.set_queued_messages_for_test(vec![queued(3, "Then the docs")], false, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("queued-refusal-0").is_none());
}

/// Enter in the focused, empty composer steers the message next in the queue, once: a
/// message already steering is left as it is.
#[gpui::test]
fn enter_in_an_empty_composer_steers_the_next_queued_message(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let queue = |steering: bool, cx: &mut VisualTestContext| {
        thread.update(cx, |thread, cx| {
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
                steering,
                cx,
            );
        })
    };
    let steers = |cx: &mut VisualTestContext| {
        sent(&client, cx)
            .iter()
            .filter(|request| matches!(request, Request::SteerQueuedMessage { id: 3, .. }))
            .count()
    };
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Run the tests".into())], cx);
        thread.set_working_for_test(true, cx);
    });
    queue(false, cx);
    cx.run_until_parked();

    // Not while the composer isn't the focus, nor while it has text.
    cx.simulate_keystrokes("enter");
    assert_eq!(steers(cx), 0);
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("More");
    cx.simulate_keystrokes("enter");
    assert_eq!(steers(cx), 0);

    cx.simulate_keystrokes("enter");
    assert_eq!(steers(cx), 1);

    queue(true, cx);
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    assert_eq!(steers(cx), 1, "steering again would stop it");
}

/// A steered message the agent hasn't taken in yet stays in the queue, marked steering,
/// until it shows in the thread, and what's typed meanwhile queues behind it.
#[gpui::test]
fn a_steered_message_stays_in_the_queue_until_the_agent_takes_it(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Run the tests".into())], cx);
        thread.set_steering_messages_for_test(
            vec![QueuedMessage {
                id: 3,
                prompt: PromptPart::text("Use tabs"),
                message_id: None,
            }],
            cx,
        );
    });
    view.update(cx, |view, _| view.queue_expanded = true);
    cx.run_until_parked();
    assert!(cx.debug_bounds("queued-messages").is_some());
    assert!(cx.debug_bounds("steering-message-0").is_some());

    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("Then the docs");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let sent = sent(&client, cx);
    assert!(sent.iter().any(|request| matches!(request,
        Request::QueueMessage { prompt, .. } if *prompt == PromptPart::text("Then the docs"))));
    assert!(
        !sent
            .iter()
            .any(|request| matches!(request, Request::Prompt { .. }))
    );
    thread.update(cx, |thread, cx| {
        thread.set_steering_messages_for_test(Vec::new(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("steering-message-0").is_none());
    // The test's server isn't connected, so the queued message didn't get through: it stays,
    // to send again.
    assert!(cx.debug_bounds("queued-delivery-not-sent-0").is_some());
}

/// The queue shows what the server keeps. Editing a message keeps its place in the queue
/// and brings its text back to the composer as it was, its mentions as chips.
#[gpui::test]
fn editing_a_queued_message_brings_back_its_chips(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    serve_images(&client, cx);
    let prompt = vec![
        PromptPart::Text("Compare ".into()),
        PromptPart::Image(image_id()),
        PromptPart::Text(" with ".into()),
        PromptPart::Path("/tmp/demo/README.md".into()),
        PromptPart::Text(" ".into()),
    ];
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Run the tests".into())], cx);
        thread.set_working_for_test(true, cx);
        thread.set_queued_messages_for_test(
            vec![QueuedMessage {
                id: 7,
                prompt: prompt.clone(),
                message_id: None,
            }],
            false,
            cx,
        );
    });
    view.update(cx, |view, cx| {
        view.queue_expanded = true;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("queued-image-0-0").is_some());

    view.update_in(cx, |view, window, cx| {
        view.edit_queued_message(7, window, cx)
    });
    cx.run_until_parked();
    assert!(
        !sent(&client, cx)
            .iter()
            .any(|request| matches!(request, Request::RemoveQueuedMessage { id: 7, .. }))
    );
    let (text, restored) = view.read_with(cx, |view, cx| {
        (
            view.composer.read(cx).plain_text(),
            view.composer_prompt(cx),
        )
    });
    assert_eq!(text, "Compare @Image with @README.md ");
    assert_eq!(restored, prompt);
}

/// What's typed is kept when the user leaves the thread, and comes back with its images
/// and mentions as chips.
#[gpui::test]
fn a_draft_keeps_its_chips(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    serve_images(&client, cx);
    let png = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD
            .decode(TINY_PNG)
            .expect("a PNG")
    };
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.insert("Compare ", cx));
        view.insert_image(gpui::ImageFormat::Png, png, cx);
        view.composer
            .update(cx, |composer, cx| composer.insert("with ", cx));
        view.mention_path("/tmp/demo/README.md".into(), cx);
    });
    cx.run_until_parked();
    cx.executor().advance_clock(UNSENT_TEXT_SAVE_DELAY * 2);
    cx.run_until_parked();
    let saves = |cx: &mut VisualTestContext| -> Vec<(Option<String>, Vec<UnsentMention>)> {
        sent(&client, cx)
            .into_iter()
            .filter_map(|request| match request {
                Request::SetUnsentText { text, mentions, .. } => Some((text, mentions)),
                _ => None,
            })
            .collect()
    };
    let (text, mentions) = saves(cx).pop().expect("the draft is saved");
    assert_eq!(text.as_deref(), Some("Compare @Image with @README.md "));
    assert_eq!(
        mentions,
        [
            UnsentMention {
                range: 8..14,
                target: projects::Mentioned::Image(image_id().as_str().into()),
            },
            UnsentMention {
                range: 20..30,
                target: projects::Mentioned::Path("/tmp/demo/README.md".into()),
            },
        ]
    );

    // The server keeps it, and the thread opens with it again.
    let store = view.read_with(cx, |view, _| view.store.clone());
    store.update(cx, |store, cx| {
        let mut snapshot = snapshot(None);
        let typed = snapshot
            .threads
            .iter_mut()
            .find(|thread| thread.id == ThreadId(2))
            .expect("the thread");
        typed.unsent_text = text;
        typed.unsent_mentions = mentions;
        store.set_snapshot(snapshot, cx)
    });
    let save_count = saves(cx).len();
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let reopened = cx.update(|_, cx| {
        cx.new(|cx| {
            AgentView::new(
                ThreadId(2),
                thread,
                "New thread".into(),
                Some(AgentId::new("mock")),
                cx,
            )
        })
    });
    cx.run_until_parked();
    let (text, prompt) = reopened.read_with(cx, |view, cx| {
        (
            view.composer.read(cx).plain_text(),
            view.composer_prompt(cx),
        )
    });
    assert_eq!(text, "Compare @Image with @README.md ");
    assert_eq!(
        prompt,
        [
            PromptPart::Text("Compare ".into()),
            PromptPart::Image(image_id()),
            PromptPart::Text(" with ".into()),
            PromptPart::Path("/tmp/demo/README.md".into()),
            PromptPart::Text(" ".into()),
        ]
    );
    cx.executor().advance_clock(UNSENT_TEXT_SAVE_DELAY * 2);
    cx.run_until_parked();
    assert_eq!(saves(cx).len(), save_count, "nothing new to save");
}

/// The slash-command menu above the composer, with many commands: at most about Zed's dozen
/// rows tall, scrolling, and no wider than the composer in a narrow pane; moving the
/// selection past its end scrolls to it.
#[gpui::test]
fn a_long_command_menu_scrolls_within_the_window(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.status = ConnectionStatus::Ready;
                state.available_commands = (0..30)
                    .map(|index| {
                        acp::AvailableCommand::new(
                            format!("command-{index}"),
                            "Does something useful",
                        )
                    })
                    .collect();
            },
            cx,
        )
    });
    cx.simulate_resize(gpui::size(px(320.), px(700.)));
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("/");
    cx.run_until_parked();
    let menu = cx
        .debug_bounds("slash-command-menu")
        .expect("the command menu");
    let composer = cx.debug_bounds("composer").expect("the composer");
    let rem = cx.update(|window, _| window.rem_size());
    assert!(menu.size.height <= rem * 18. + px(1.), "{menu:?}");
    assert!(menu.top() >= px(0.), "{menu:?}");
    assert!(menu.right() <= composer.right(), "{menu:?} in {composer:?}");
    assert!(menu.bottom() <= composer.top(), "above the composer");
    let agents_own = view.read_with(cx, |view, cx| {
        view.matching_commands(cx)
            .iter()
            .filter(|command| command.name.starts_with("command-"))
            .count()
    });
    assert_eq!(agents_own, 30, "every command is in it");
    let offset = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| view.command_menu_scroll.offset().y)
    };
    assert_eq!(offset(cx), px(0.));

    // Up from the first goes round to the last, which scrolls into view.
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    assert!(offset(cx) < px(0.), "the menu scrolled to its last row");
    // Typing narrows the list, which opens again at its top.
    cx.simulate_input("command-1");
    cx.run_until_parked();
    assert_eq!(offset(cx), px(0.));
}

/// The header's rename sends the title as it's typed; Escape takes it back to the title the
/// thread had (its automatic one here), and Enter keeps it. Both give the keys back to the
/// thread.
#[gpui::test]
fn escape_takes_the_headers_rename_back(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let renames = |cx: &mut VisualTestContext| -> Vec<String> {
        sent(&client, cx)
            .into_iter()
            .filter_map(|request| match request {
                Request::RenameThread { title, .. } => Some(title),
                _ => None,
            })
            .collect()
    };
    let rename = |cx: &mut VisualTestContext| {
        view.update_in(cx, |view, window, cx| view.start_rename(window, cx));
        cx.run_until_parked();
        let rename = view.read_with(cx, |view, _| view.rename_input.clone());
        let focus = rename.read_with(cx, |rename, cx| rename.focus_handle(cx));
        cx.update(|window, cx| window.focus(&focus, cx));
    };
    let view_has_focus = |cx: &mut VisualTestContext| {
        let focus = view.read_with(cx, |view, cx| view.focus_handle(cx));
        cx.update(|window, cx| focus.contains_focused(window, cx))
    };

    rename(cx);
    cx.simulate_input("Mine");
    cx.run_until_parked();
    assert_eq!(renames(cx).last().map(String::as_str), Some("Mine"));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(renames(cx).last().map(String::as_str), Some(""));
    assert!(cx.debug_bounds("header-rename").is_none());
    assert!(view_has_focus(cx));

    rename(cx);
    cx.simulate_input("Kept");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(renames(cx).last().map(String::as_str), Some("Kept"));
    assert!(view_has_focus(cx));
}

/// Enter sends a command typed in full that takes no words, as Zed does. One that takes some,
/// or isn't whole yet, is completed for them.
#[gpui::test]
fn enter_sends_a_whole_command_that_takes_no_words(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    let commands: Vec<acp::AvailableCommand> = serde_json::from_value(serde_json::json!([
        {"name": "review", "description": "Review the changes"},
        {"name": "compact", "description": "Compact the conversation",
         "input": {"hint": "what to keep"}},
    ]))
    .expect("commands");
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.status = ConnectionStatus::Ready;
                state.available_commands = commands;
            },
            cx,
        )
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    let prompts = |cx: &mut VisualTestContext| -> Vec<Vec<PromptPart>> {
        sent(&client, cx)
            .into_iter()
            .filter_map(|request| match request {
                Request::Prompt { prompt, .. } => Some(prompt),
                _ => None,
            })
            .collect()
    };
    for (typed, completed) in [("/compact", "/compact "), ("/rev", "/review ")] {
        view.update(cx, |view, cx| {
            view.composer
                .update(cx, |composer, cx| composer.set_text(typed, cx))
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let text = view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string());
        assert_eq!(text, completed);
        assert!(prompts(cx).is_empty());
    }

    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("/review", cx))
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(prompts(cx), [PromptPart::text("/review")]);
}

/// A press on the composer's own ground, beside its buttons, leaves the keys in its text, and
/// brings them there from elsewhere in the thread.
#[gpui::test]
fn a_press_on_the_composers_footer_types_in_it(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("hello");
    cx.run_until_parked();
    let controls = cx
        .debug_bounds("composer-controls")
        .expect("the composer's buttons");
    // The buttons keep to the right of what their row gives them.
    let ground = gpui::point(controls.left() + px(12.), controls.center().y);
    cx.simulate_click(ground, gpui::Modifiers::none());
    cx.simulate_input(" more");
    let typed = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string())
    };
    assert_eq!(typed(cx), "hello more");

    let thread_focus = view.read_with(cx, |view, _| view.focus_handle.clone());
    cx.update(|window, cx| window.focus(&thread_focus, cx));
    cx.run_until_parked();
    cx.simulate_click(ground, gpui::Modifiers::none());
    cx.simulate_input("!");
    assert_eq!(typed(cx), "hello more!");
}

/// Each new @ lists the folder again, over the last listing until the new one is here, so a
/// file the agent just wrote is found. A listing that failed isn't kept, and one a moment old
/// serves the next @.
#[gpui::test]
fn a_new_at_finds_the_files_written_since(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let files: Rc<std::cell::RefCell<Option<Vec<&'static str>>>> = Rc::default();
    client.update(cx, |client, _| {
        let files = files.clone();
        client.answer_for_test(move |request| match request {
            Request::ListFiles(_) => files.borrow().as_ref().map(|files| {
                Response::Files(agentz_protocol::FileListing {
                    root: "/tmp/demo".into(),
                    entries: files
                        .iter()
                        .map(|path| agentz_protocol::FileEntry {
                            path: path.to_string(),
                            is_dir: false,
                        })
                        .collect(),
                })
            }),
            _ => None,
        })
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    let listings = |cx: &mut VisualTestContext| {
        sent(&client, cx)
            .iter()
            .filter(|request| matches!(request, Request::ListFiles(_)))
            .count()
    };
    let find = |query: &str, cx: &mut VisualTestContext| -> Vec<String> {
        view.update(cx, |view, cx| {
            view.composer
                .update(cx, |composer, cx| composer.set_text("", cx))
        });
        cx.run_until_parked();
        cx.simulate_input(query);
        cx.run_until_parked();
        view.read_with(cx, |view, _| {
            view.mention_matches
                .iter()
                .map(|found| found.label.to_string())
                .collect()
        })
    };

    // The machine doesn't answer: asked once for the whole query.
    assert!(find("@total", cx).is_empty());
    assert_eq!(listings(cx), 1);
    *files.borrow_mut() = Some(vec!["src/total.ts"]);
    assert_eq!(find("@total", cx), ["total.ts"]);
    assert_eq!(listings(cx), 2);

    *files.borrow_mut() = Some(vec!["src/total.ts", "src/total_test.ts"]);
    assert_eq!(find("@total_t", cx), Vec::<String>::new());
    assert_eq!(listings(cx), 2);
    view.update(cx, |view, _| {
        view.files_listed_at = Some(crate::clock::now() - Duration::from_secs(60))
    });
    assert_eq!(find("@total_t", cx), ["total_test.ts"]);
    assert_eq!(listings(cx), 3);

    // One that fails now leaves the last.
    *files.borrow_mut() = None;
    view.update(cx, |view, _| {
        view.files_listed_at = Some(crate::clock::now() - Duration::from_secs(60))
    });
    assert_eq!(find("@total_t", cx), ["total_test.ts"]);
    assert_eq!(listings(cx), 4);
}
