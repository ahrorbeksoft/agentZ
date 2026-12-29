//! The user's messages shown as they're sent (`thread_entity::pending`), before the server's
//! copy comes, and what they show of their delivery: nothing at first, "Sending…" after a
//! second without the server's answer, "Not read yet" while the agent hasn't taken them in,
//! and "Not sent · Retry" when they didn't get through.

use agentz_protocol::thread::{MessageMark, ThreadState, ThreadUpdate, ThreadView};
use agentz_protocol::{ConnectionId, Event};

use crate::thread_entity::{Delivery, SENDING_AFTER};

use super::*;

/// The conversation the server holds before the user sends.
fn before() -> Vec<Entry> {
    vec![
        Entry::UserMessage("Hello".into()),
        Entry::AgentMessage("Hi".into()),
    ]
}

/// What the server sends once it changes its thread from `before()` to `entries`, `marks`
/// and `queued`.
fn server_update(
    entries: Vec<Entry>,
    marks: Vec<MessageMark>,
    queued: Vec<QueuedMessage>,
) -> ThreadUpdate {
    let previous = ThreadView {
        state: ThreadState::default(),
        entries: before(),
    };
    let now = ThreadView {
        state: ThreadState {
            message_marks: marks,
            queued_messages: queued,
            ..ThreadState::default()
        },
        entries,
    };
    now.changes_since(&previous).expect("a change")
}

/// The id the last message went with.
fn sent_message_id(client: &Entity<ServerClient>, cx: &mut VisualTestContext) -> u64 {
    sent(client, cx)
        .iter()
        .rev()
        .find_map(|request| match request {
            Request::Prompt { message_id, .. } | Request::QueueMessage { message_id, .. } => {
                *message_id
            }
            _ => None,
        })
        .expect("a message sent with an id")
}

fn shown(selector: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(selector).is_some()
}

/// Whether a message leaves a snoozed thread snoozed is told to the server just before it, by
/// the setting as it's sent; without the setting the server wakes the thread itself, unless an
/// earlier message had left it snoozed. The notice over the message box says which holds.
#[gpui::test]
fn a_message_leaves_a_thread_snoozed_with_the_setting_on(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let (thread, client, store) = view.read_with(cx, |view, _| {
        (view.thread.clone(), view.client.clone(), view.store.clone())
    });
    let keep_snoozed = |keep: bool, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            crate::app_settings::AppSettingsStore::global(cx).update(cx, |settings, cx| {
                settings.update(|settings| settings.keep_snoozed = keep, cx)
            })
        });
    };
    let send = |cx: &mut VisualTestContext| -> Vec<Request> {
        let before = sent(&client, cx).len();
        thread.update(cx, |thread, cx| thread.send(PromptPart::text("Go on"), cx));
        cx.run_until_parked();
        sent(&client, cx).split_off(before)
    };
    let sends_prompt_last =
        |requests: &[Request]| matches!(requests.last(), Some(Request::Prompt { .. }));
    store.update(cx, |store, cx| {
        store
            .snooze_thread(ThreadId(2), projects::indefinitely(), cx)
            .expect("snooze");
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("snooze-notice").is_some());

    let requests = send(cx);
    assert!(
        matches!(requests.as_slice(), [Request::Prompt { .. }]),
        "{requests:?}"
    );
    keep_snoozed(true, cx);
    let requests = send(cx);
    assert_eq!(requests.first(), Some(&Request::KeepSnoozed(ThreadId(2))));
    assert!(sends_prompt_last(&requests), "{requests:?}");
    assert_eq!(send(cx).len(), 1, "it's kept already");
    keep_snoozed(false, cx);
    let requests = send(cx);
    assert_eq!(requests.first(), Some(&Request::WakeThread(ThreadId(2))));
    assert!(sends_prompt_last(&requests), "{requests:?}");
}

/// An archived thread's message box sends as any other's: the server brings the thread back.
#[gpui::test]
fn an_archived_thread_takes_a_message(cx: &mut TestAppContext) {
    let (view, cx) = open(2, true, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("Go on");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(sent(&client, cx).iter().any(|request| matches!(
        request,
        Request::Prompt { prompt, .. } if *prompt == PromptPart::text("Go on")
    )));
}

/// A sent message is in the conversation at once, with no mark; "Sending…" only once the
/// server hasn't answered for a second. The server's copy takes its place without a redraw,
/// "Not read yet" until the agent takes it in, then nothing.
#[gpui::test]
fn a_sent_message_shows_at_once_and_lands_in_place(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    client.update(cx, |client, _| client.hold_unanswered_for_test());
    thread.update(cx, |thread, cx| thread.set_entries_for_test(before(), cx));
    cx.run_until_parked();

    thread.update(cx, |thread, cx| {
        thread.send(PromptPart::text("Run the tests"), cx)
    });
    cx.run_until_parked();
    let message = Entry::UserMessage("Run the tests".into());
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.entries()[2].clone()),
        message
    );
    assert!(!shown("message-delivery-sending-2", cx), "no mark at first");

    cx.executor().advance_clock(SENDING_AFTER / 2);
    cx.run_until_parked();
    assert!(!shown("message-delivery-sending-2", cx));
    cx.executor().advance_clock(SENDING_AFTER);
    cx.run_until_parked();
    assert!(
        shown("message-delivery-sending-2", cx),
        "Sending… after a second"
    );

    let id = sent_message_id(&client, cx);
    let revision = thread.read_with(cx, |thread, _| thread.entry_revisions()[2]);
    let mut entries = before();
    entries.push(message);
    let unread = MessageMark {
        id,
        entry: Some(2),
        read: false,
    };
    thread.update(cx, |thread, cx| {
        thread.apply_update(
            server_update(entries.clone(), vec![unread.clone()], Vec::new()),
            cx,
        )
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.entries(), entries.as_slice(), "in its place, once");
        assert_eq!(thread.entry_revisions()[2], revision, "not drawn again");
        assert_eq!(thread.pending_at(2), None, "the server's copy now");
    });
    assert!(!shown("message-delivery-sending-2", cx));
    assert!(shown("message-delivery-not-read-2", cx));

    let read = MessageMark {
        read: true,
        ..unread
    };
    thread.update(cx, |thread, cx| {
        let mut update = server_update(entries.clone(), vec![read], Vec::new());
        // The entry is as the thread has it already.
        update.entries.clear();
        thread.apply_update(update, cx)
    });
    cx.run_until_parked();
    assert!(
        !shown("message-delivery-not-read-2", cx),
        "nothing once read"
    );
    assert_eq!(thread.read_with(cx, |thread, _| thread.entries().len()), 3);
}

/// One the connection dropped with goes again once the server is back, with its id, so the
/// server takes it once whatever became of the first.
#[gpui::test]
fn a_message_the_connection_took_goes_again_with_the_next(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    thread.update(cx, |thread, cx| thread.set_entries_for_test(before(), cx));
    // Not connected: every request fails.
    thread.update(cx, |thread, cx| {
        thread.send(PromptPart::text("Run the tests"), cx)
    });
    cx.run_until_parked();
    assert!(shown("message-delivery-not-sent-2", cx));
    let id = sent_message_id(&client, cx);
    let prompts = |cx: &mut VisualTestContext| {
        sent(&client, cx)
            .iter()
            .filter(|request| {
                matches!(request, Request::Prompt { message_id, .. } if *message_id == Some(id))
            })
            .count()
    };
    assert_eq!(prompts(cx), 1);

    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::SubscribeThread(_) => Some(Response::ThreadResumed { copy: 1 }),
            Request::Prompt { .. } => Some(Response::Ok),
            _ => None,
        })
    });
    thread.update(cx, |thread, cx| thread.reconnected(cx));
    cx.run_until_parked();
    assert_eq!(prompts(cx), 2);
    // Sent, it stays sent.
    thread.update(cx, |thread, cx| thread.reconnected(cx));
    cx.run_until_parked();
    assert_eq!(prompts(cx), 2);
}

/// A message the server took but holds (its files are read first, or the agent is busy)
/// reads "Not read yet" until it's in the conversation and read.
#[gpui::test]
fn a_held_message_reads_not_read_yet(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::Prompt { .. } => Some(Response::Ok),
            _ => None,
        })
    });
    thread.update(cx, |thread, cx| thread.set_entries_for_test(before(), cx));
    cx.run_until_parked();

    thread.update(cx, |thread, cx| {
        thread.send(PromptPart::text("Read the file"), cx);
        // The server's changes come before its answer.
        let id = thread.pending_at(2).expect("shown here");
        let held = MessageMark {
            id,
            entry: None,
            read: false,
        };
        thread.apply_update(server_update(before(), vec![held], Vec::new()), cx);
    });
    cx.run_until_parked();
    assert!(shown("message-delivery-not-read-2", cx));
    assert!(!shown("message-delivery-not-sent-2", cx));

    let id = sent_message_id(&client, cx);
    let mut entries = before();
    entries.push(Entry::UserMessage("Read the file".into()));
    let read = MessageMark {
        id,
        entry: Some(2),
        read: true,
    };
    thread.update(cx, |thread, cx| {
        thread.apply_update(server_update(entries.clone(), vec![read], Vec::new()), cx)
    });
    cx.run_until_parked();
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.entries().to_vec()),
        entries
    );
    assert!(!shown("message-delivery-not-read-2", cx));
}

/// The connection dropped before the server's answer, and back, the server holds the message:
/// it's sent, so it isn't offered to send again, nor to take back, until the server loses it.
#[gpui::test]
fn a_message_held_after_all_reads_not_read_yet(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(before(), cx);
        // Not connected: it fails at once.
        thread.send(PromptPart::text("Read the file"), cx);
    });
    cx.run_until_parked();
    let read = |cx: &mut VisualTestContext| {
        let can_edit = view.read_with(cx, |view, cx| view.can_edit_message(2, cx));
        let delivery = thread.read_with(cx, |thread, _| thread.delivery(2));
        (delivery, can_edit)
    };
    assert_eq!(read(cx), (Some(Delivery::NotSent), true));

    let id = thread.read_with(cx, |thread, _| thread.pending_at(2).expect("shown here"));
    let held = MessageMark {
        id,
        entry: None,
        read: false,
    };
    thread.update(cx, |thread, cx| {
        thread.apply_update(server_update(before(), vec![held], Vec::new()), cx)
    });
    assert_eq!(read(cx), (Some(Delivery::NotRead), false));
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.message_marks.clear(), cx);
        thread.set_entries_for_test(before(), cx);
    });
    assert_eq!(read(cx), (Some(Delivery::NotSent), true));
}

/// A message that didn't get through says so, keeps its text, and Retry sends it again with
/// the same id, so the server takes it once.
#[gpui::test]
fn a_message_not_sent_retries_with_its_id(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    thread.update(cx, |thread, cx| thread.set_entries_for_test(before(), cx));
    cx.run_until_parked();

    // Not connected: the request fails at once.
    thread.update(cx, |thread, cx| {
        thread.send(PromptPart::text("Deploy it"), cx)
    });
    cx.run_until_parked();
    assert!(shown("message-delivery-not-sent-2", cx));
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.entries()[2].clone()),
        Entry::UserMessage("Deploy it".into()),
        "the text stays"
    );
    let id = sent_message_id(&client, cx);

    client.update(cx, |client, _| client.hold_unanswered_for_test());
    click("message-delivery-retry-2", cx);
    cx.run_until_parked();
    assert!(!shown("message-delivery-not-sent-2", cx));
    let ids: Vec<Option<u64>> = sent(&client, cx)
        .iter()
        .filter_map(|request| match request {
            Request::Prompt { message_id, .. } => Some(*message_id),
            _ => None,
        })
        .collect();
    assert_eq!(ids, vec![Some(id), Some(id)]);

    let mut entries = before();
    entries.push(Entry::UserMessage("Deploy it".into()));
    let read = MessageMark {
        id,
        entry: Some(2),
        read: true,
    };
    thread.update(cx, |thread, cx| {
        thread.apply_update(server_update(entries.clone(), vec![read], Vec::new()), cx)
    });
    cx.run_until_parked();
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.entries().to_vec()),
        entries
    );
    assert!(!shown("message-delivery-retry-2", cx));
}

/// A message queued while the agent works is in the queue at once, with "Sending…" there
/// after a second, and the server's copy takes its place.
#[gpui::test]
fn a_queued_message_shows_in_the_queue_at_once(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    client.update(cx, |client, _| client.hold_unanswered_for_test());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(before(), cx);
        thread.set_working_for_test(true, cx);
    });
    cx.run_until_parked();

    thread.update(cx, |thread, cx| {
        thread.queue_message(PromptPart::text("Use tabs"), cx)
    });
    cx.run_until_parked();
    let queued = |cx: &mut VisualTestContext| {
        thread.read_with(cx, |thread, _| {
            thread
                .state
                .queued_messages
                .iter()
                .map(|message| message.prompt.clone())
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(queued(cx), vec![PromptPart::text("Use tabs")]);
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.entries().len()),
        2,
        "not in the conversation"
    );
    assert!(!shown("queued-delivery-sending-0", cx));
    cx.executor().advance_clock(SENDING_AFTER);
    cx.run_until_parked();
    assert!(shown("queued-delivery-sending-0", cx));

    let id = sent_message_id(&client, cx);
    let server_queued = QueuedMessage {
        id: 0,
        prompt: PromptPart::text("Use tabs"),
        message_id: Some(id),
    };
    thread.update(cx, |thread, cx| {
        thread.apply_update(server_update(before(), Vec::new(), vec![server_queued]), cx)
    });
    cx.run_until_parked();
    assert_eq!(queued(cx), vec![PromptPart::text("Use tabs")], "once");
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.state.queued_messages[0].id),
        0
    );
    assert!(!shown("queued-delivery-sending-0", cx));
}

/// Thread 2 in an app started again, with the messages kept in `folder`.
fn open_again(
    folder: &std::path::Path,
    cx: &mut VisualTestContext,
) -> (Entity<ServerClient>, Entity<AgentThread>) {
    let opened = cx.update(|_, cx| {
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, _| {
            client.keep_unsent_messages_for_test(folder.to_path_buf())
        });
        let thread = AgentThread::shared(&client, ThreadId(2), cx);
        (client, thread)
    });
    cx.run_until_parked();
    opened
}

/// A message that didn't get through comes back with its thread once the app starts again,
/// with its Retry, until the server has it: nothing else keeps it.
#[gpui::test]
fn a_message_not_sent_outlives_the_app(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().expect("temp dir");
    let (view, cx) = open(2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    client.update(cx, |client, _| {
        client.keep_unsent_messages_for_test(folder.path().to_path_buf())
    });
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(before(), cx);
        // Not connected: both fail at once.
        thread.send(PromptPart::text("Deploy it"), cx);
        thread.queue_message(PromptPart::text("Then tag it"), cx);
    });
    cx.run_until_parked();
    let ids: Vec<Option<u64>> = sent(&client, cx)
        .iter()
        .filter_map(|request| match request {
            Request::Prompt { message_id, .. } | Request::QueueMessage { message_id, .. } => {
                Some(*message_id)
            }
            _ => None,
        })
        .collect();

    // The app again, which has the thread as the server does.
    let (client, thread) = open_again(folder.path(), cx);
    thread.update(cx, |thread, cx| thread.set_entries_for_test(before(), cx));
    let id = thread.read_with(cx, |thread, _| {
        assert_eq!(thread.entries()[2], Entry::UserMessage("Deploy it".into()));
        assert_eq!(thread.delivery(2), Some(Delivery::NotSent));
        let queued: Vec<_> = thread.pending_queue().collect();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].prompt, PromptPart::text("Then tag it"));
        assert_eq!(ids, [thread.pending_at(2), Some(queued[0].id)]);
        thread.pending_at(2).expect("not sent")
    });
    thread.update(cx, |thread, cx| thread.retry_pending(id, cx));
    assert_eq!(sent_message_id(&client, cx), id, "the server takes it once");

    // The server has it now: the next start brings back only the other.
    let mut entries = before();
    entries.push(Entry::UserMessage("Deploy it".into()));
    let mark = MessageMark {
        id,
        entry: Some(2),
        read: true,
    };
    // As it comes, its client being updated.
    client.update(cx, |client, cx| {
        let event = Event::Thread {
            connection: ConnectionId::Thread(ThreadId(2)),
            update: server_update(entries, vec![mark], Vec::new()),
        };
        client.receive_for_test(event, cx)
    });
    let (_client, thread) = open_again(folder.path(), cx);
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(before(), cx);
        assert_eq!(thread.entries(), before());
        assert_eq!(thread.pending_queue().count(), 1);
    });
}

/// The server took the message as the connection dropped, and no longer knows its id: the
/// words are in the thread, sent since, so they aren't offered to send twice.
#[gpui::test]
fn a_kept_message_the_server_has_is_dropped(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().expect("temp dir");
    let (view, cx) = open(2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    client.update(cx, |client, _| {
        client.keep_unsent_messages_for_test(folder.path().to_path_buf())
    });
    thread.update(cx, |thread, cx| {
        thread.send(PromptPart::text("Deploy it"), cx)
    });
    cx.run_until_parked();

    let now = crate::clock::now();
    let earlier = now - std::time::Duration::from_secs(3600);
    // The same words sent just before, which the server knows as another message.
    let another = MessageMark {
        id: 1,
        entry: Some(0),
        read: true,
    };
    for (sent_at, marks, is_sent) in [
        (earlier, Vec::new(), false),
        (now, vec![another], false),
        (now, Vec::new(), true),
    ] {
        let (_client, thread) = open_again(folder.path(), cx);
        let entries = thread.update(cx, |thread, cx| {
            thread.update_state_for_test(
                |state| {
                    state.sent_times = vec![(0, sent_at)];
                    state.message_marks = marks;
                },
                cx,
            );
            thread.set_entries_for_test(vec![Entry::UserMessage("Deploy it".into())], cx);
            thread.entries().len()
        });
        assert_eq!(entries, if is_sent { 1 } else { 2 }, "sent at {sent_at:?}");
    }
}

/// A new thread's first message didn't get through, and the app was closed before the server
/// removed the thread, as it does an empty one left alone: it comes back as a draft. Once the
/// server took a message in the thread, only the user can have deleted it.
#[gpui::test]
fn a_removed_drafts_message_comes_back_as_a_draft(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().expect("temp dir");
    let taken = snapshot(None);
    let mut before = taken.clone();
    for thread in &mut before.threads {
        thread.is_draft = thread.id == ThreadId(2);
    }
    let mut after = before.clone();
    after.threads.retain(|thread| thread.id != ThreadId(2));
    let (view, cx) = open_in(before, 2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    client.update(cx, |client, _| {
        client.keep_unsent_messages_for_test(folder.path().to_path_buf())
    });
    thread.update(cx, |thread, cx| {
        thread.send(PromptPart::text("Deploy it"), cx)
    });
    cx.run_until_parked();

    let client = cx.update(|_, cx| {
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let projects = client.read(cx).projects().clone();
        projects.update(cx, |store, cx| store.set_snapshot(after.clone(), cx));
        client.update(cx, |client, _| {
            client.keep_unsent_messages_for_test(folder.path().to_path_buf());
            client.answer_for_test(|request| match request {
                Request::CreateThread { .. } => Some(Response::ThreadCreated(ThreadId(10))),
                Request::SetUnsentText { .. } => Some(Response::Ok),
                _ => None,
            });
        });
        client
    });
    // Once: the second time the machine has it.
    for _ in 0..2 {
        client.update(cx, |client, cx| client.make_removed_drafts_again(cx));
        cx.run_until_parked();
    }
    let requests = sent(&client, cx);
    let [
        Request::CreateThread { agent_id, .. },
        Request::SetUnsentText {
            thread_id,
            text: Some(text),
            ..
        },
    ] = requests.as_slice()
    else {
        panic!("expected a draft with the text: {requests:?}");
    };
    assert_eq!(
        (agent_id, *thread_id, text.as_str()),
        (&AgentId::new("mock"), ThreadId(10), "Deploy it")
    );

    thread.update(cx, |thread, cx| {
        thread.send(PromptPart::text("Then tag it"), cx)
    });
    cx.run_until_parked();
    for threads in [taken, after] {
        let projects = client.read_with(cx, |client, _| client.projects().clone());
        projects.update(cx, |store, cx| store.set_snapshot(threads, cx));
        client.update(cx, |client, cx| client.make_removed_drafts_again(cx));
        cx.run_until_parked();
    }
    assert_eq!(sent(&client, cx).len(), 2, "it stays deleted");
}

/// Edit gives the composer back a message that didn't get through, before what was typed
/// since, and it leaves the conversation: it doesn't wait there for good. An archived thread
/// has the message box to take it, as any other.
#[gpui::test]
fn a_message_not_sent_goes_back_in_the_composer(cx: &mut TestAppContext) {
    for is_archived in [false, true] {
        takes_back_a_message_not_sent(is_archived, cx);
    }
}

fn takes_back_a_message_not_sent(is_archived: bool, cx: &mut TestAppContext) {
    let (view, cx) = open(2, is_archived, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(before(), cx);
        thread.send(PromptPart::text("Deploy it"), cx);
    });
    cx.run_until_parked();
    view.update_in(cx, |view, window, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("And tag it", cx));
        view.edit_message(2, window, cx);
        assert_eq!(
            view.composer.read(cx).plain_text(),
            "Deploy it\n\nAnd tag it"
        );
    });
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.entries().to_vec()),
        before()
    );
}

/// Taken back, a message that didn't get through neither joins the sent one being edited nor
/// drops a picture still on its way to the composer.
#[gpui::test]
fn a_message_taken_back_leaves_the_composer_whole(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let send = |text: &str, cx: &mut VisualTestContext| {
        thread.update(cx, |thread, cx| {
            thread.set_entries_for_test(before(), cx);
            thread.send(PromptPart::text(text), cx);
        });
        cx.run_until_parked();
    };
    send("Deploy it", cx);
    view.update_in(cx, |view, window, cx| {
        view.edit_message(0, window, cx);
        assert!(view.editing.is_some());
        let edited = view.composer.read(cx).plain_text();
        view.edit_message(2, window, cx);
        assert_eq!(view.composer.read(cx).plain_text(), edited);
        view.cancel_edit(cx);
        assert_eq!(view.composer.read(cx).plain_text(), "Deploy it");
        view.composer
            .update(cx, |composer, cx| composer.set_text("", cx));
    });

    send("Tag it", cx);
    view.update_in(cx, |view, window, cx| {
        let preview = text_input::ChipPreview::Text("shot.png".into());
        let chip = view.insert_pending_chip(None, "Image", IconName::Image, preview, cx);
        view.uploads.insert(chip, Task::ready(()));
        view.edit_message(2, window, cx);
        assert!(view.composer.read(cx).plain_text().starts_with("Tag it"));
        assert!(view.has_pending_uploads(cx));
    });
}
