//! The threads opened lately keep their views: going back to one shows its conversation at
//! once, without "Loading…" or asking the server for it again, and a draft made again with
//! another agent takes its place without showing "Loading…" either.

use std::cell::Cell;
use std::rc::Rc;

use agentz_protocol::agents::AgentId;
use agentz_protocol::terminal::TerminalKey;
use agentz_protocol::thread::{
    ConnectionStatus, Entry, SecretRequest, SecretStatus, ThreadState, ThreadView as Conversation,
};
use agentz_protocol::{ConnectionId, PromptPart, Request, Response};
use gpui::{TestAppContext, VisualTestContext};
use projects::{ProjectsSnapshot, ThreadId};

use super::draft_tests::{demo_snapshot, init_for_drafts, install_mock_agent};
use super::modal_tests::{demo_project, init_places};
use super::*;
use crate::server_client::ServerClient;
use crate::thread_entity::AgentThread;

fn local_thread(id: u64) -> ThreadKey {
    ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(id),
    }
}

fn thread_record(id: u64, is_draft: bool, session_id: Option<&str>) -> projects::Thread {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "project_id": 1,
        "title": format!("Thread {id}"),
        "agent_id": "mock",
        "is_draft": is_draft,
        "session_id": session_id,
    }))
    .expect("a thread")
}

fn conversation(id: u64) -> Conversation {
    Conversation {
        state: ThreadState {
            agent_name: "Mock".into(),
            status: ConnectionStatus::Ready,
            ..ThreadState::default()
        },
        entries: vec![
            Entry::UserMessage(format!("hello {id}")),
            Entry::AgentMessage(format!("Echo: hello {id}")),
        ],
    }
}

/// Answers each thread's subscription with its conversation, while `answering` holds,
/// counting them; afterwards they wait, as a slow server's would.
fn answer_subscriptions(
    client: &Entity<ServerClient>,
    answering: Rc<Cell<bool>>,
    subscriptions: Rc<Cell<usize>>,
    cx: &mut VisualTestContext,
) {
    client.update(cx, |client, _| {
        client.hold_unanswered_for_test();
        client.answer_for_test(move |request| match request {
            Request::SubscribeThread(ConnectionId::Thread(thread)) if answering.get() => {
                subscriptions.set(subscriptions.get() + 1);
                Some(Response::Thread(conversation(thread.0).window()))
            }
            Request::UnwatchThread(_) | Request::WatchThread(_) => Some(Response::Ok),
            Request::CreateThread { .. } => Some(Response::ThreadCreated(ThreadId(10))),
            _ => None,
        })
    });
}

fn shows_rows(cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    cx.debug_bounds("conversation-row-1").is_some() && cx.debug_bounds("thread-loading").is_none()
}

fn sent(cx: &mut VisualTestContext) -> Vec<Request> {
    cx.update(|_, cx| Machines::local(cx).read(cx).sent_for_test())
}

#[gpui::test]
fn going_back_to_a_thread_shows_its_conversation_at_once(cx: &mut TestAppContext) {
    let (store, _) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[]), cx)
    });
    cx.run_until_parked();
    let client = cx.update(|_, cx| Machines::local(cx));
    let answering = Rc::new(Cell::new(true));
    let subscriptions = Rc::new(Cell::new(0));
    answer_subscriptions(&client, answering.clone(), subscriptions.clone(), cx);

    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(5), window, cx)
    });
    assert!(shows_rows(cx));
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(7), window, cx)
    });
    assert!(shows_rows(cx));
    // Left, 5 is kept, and the server no longer counts it as open.
    shell.read_with(cx, |shell, cx| {
        assert_eq!(shell.is_kept(local_thread(5), cx), Some(true));
        assert_eq!(shell.is_kept(local_thread(7), cx), Some(false));
    });
    assert!(sent(cx).contains(&Request::UnwatchThread(ConnectionId::Thread(ThreadId(5)))));
    let subscribed = subscriptions.get();

    // The server would now take its time: going back doesn't wait for it.
    answering.set(false);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(5), window, cx)
    });
    assert!(shows_rows(cx));
    assert_eq!(subscriptions.get(), subscribed, "nothing was asked again");
    assert!(sent(cx).contains(&Request::WatchThread(ConnectionId::Thread(ThreadId(5)))));
    shell.read_with(cx, |shell, cx| {
        assert_eq!(shell.is_kept(local_thread(5), cx), Some(false));
        assert_eq!(shell.is_kept(local_thread(7), cx), Some(true));
    });
}

/// Past [`kept_threads::KEPT_THREADS`], the threads left longest ago close, which ends their
/// subscriptions.
#[gpui::test]
fn only_the_threads_opened_lately_are_kept(cx: &mut TestAppContext) {
    let (store, _) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    let ids: Vec<u64> = (20..32).collect();
    store.update(cx, |store, cx| {
        store.set_snapshot(
            ProjectsSnapshot {
                projects: vec![demo_project(1, "/tmp/demo")],
                threads: ids
                    .iter()
                    .map(|id| thread_record(*id, false, Some("session")))
                    .collect(),
                ..Default::default()
            },
            cx,
        )
    });
    cx.run_until_parked();
    let client = cx.update(|_, cx| Machines::local(cx));
    answer_subscriptions(&client, Rc::new(Cell::new(true)), Rc::default(), cx);
    for id in &ids {
        shell.update_in(cx, |shell, window, cx| {
            shell.open_thread(local_thread(*id), window, cx)
        });
    }
    cx.run_until_parked();
    shell.read_with(cx, |shell, _| {
        let mut open: Vec<u64> = shell.open_threads.keys().map(|key| key.thread.0).collect();
        open.sort();
        let newest = ids.len() - kept_threads::KEPT_THREADS - 1;
        assert_eq!(open, ids[newest..]);
    });
    // Closing the oldest kept views didn't open their threads again on the server first,
    // which would start agents it had stopped.
    assert!(
        !sent(cx)
            .iter()
            .any(|request| matches!(request, Request::WatchThread(_))),
        "{:?}",
        sent(cx)
    );
    // Going back to a kept one keeps the others in their order.
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(24), window, cx)
    });
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(20), window, cx)
    });
    shell.read_with(cx, |shell, _| {
        assert!(shell.open_threads.contains_key(&local_thread(24)));
        assert!(!shell.open_threads.contains_key(&local_thread(23)));
    });
}

/// A thread whose secret card holds something typed stays past [`kept_threads::KEPT_THREADS`],
/// as closing it would lose that.
#[gpui::test]
fn a_thread_with_a_secret_typed_is_kept(cx: &mut TestAppContext) {
    let (store, _) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    let ids: Vec<u64> = (20..32).collect();
    store.update(cx, |store, cx| {
        store.set_snapshot(
            ProjectsSnapshot {
                projects: vec![demo_project(1, "/tmp/demo")],
                threads: ids
                    .iter()
                    .map(|id| thread_record(*id, false, Some("session")))
                    .collect(),
                ..Default::default()
            },
            cx,
        )
    });
    cx.run_until_parked();
    let client = cx.update(|_, cx| Machines::local(cx));
    answer_subscriptions(&client, Rc::new(Cell::new(true)), Rc::default(), cx);
    // Both ask for a secret, and only 21's card is typed in.
    for id in [20, 21] {
        shell.update_in(cx, |shell, window, cx| {
            shell.open_thread(local_thread(id), window, cx)
        });
        cx.run_until_parked();
        let thread = cx.update(|_, cx| AgentThread::shared(&client, ThreadId(id), cx));
        thread.update(cx, |thread, cx| {
            thread.update_state_for_test(
                |state| {
                    state.secret_requests = vec![SecretRequest {
                        id,
                        tool_call_id: None,
                        label: "GitHub token".into(),
                        reason: "To push the release".into(),
                        url: None,
                        placeholder: None,
                        fields: Vec::new(),
                        status: SecretStatus::Pending,
                        asked_at: std::time::SystemTime::UNIX_EPOCH,
                        answered_at: None,
                        files: Vec::new(),
                        setting: None,
                    }]
                },
                cx,
            )
        });
        cx.run_until_parked();
    }
    let field = cx.debug_bounds("secret-field-21-0").expect("21's card");
    cx.simulate_click(field.center(), gpui::Modifiers::none());
    cx.simulate_input("ghp_secret");
    for id in 22..32 {
        shell.update_in(cx, |shell, window, cx| {
            shell.open_thread(local_thread(id), window, cx)
        });
    }
    cx.run_until_parked();
    shell.read_with(cx, |shell, _| {
        assert!(shell.open_threads.contains_key(&local_thread(21)));
        assert!(!shell.open_threads.contains_key(&local_thread(20)));
    });
}

/// Another agent picked for a draft makes it again in its place: the new draft shows the new
/// thread screen with the composer's text at once, not "Loading…" while its agent starts,
/// though its agent already has a session.
#[gpui::test]
fn a_draft_made_again_with_another_agent_shows_no_loading(cx: &mut TestAppContext) {
    let (store, _) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(
            ProjectsSnapshot {
                projects: vec![demo_project(1, "/tmp/demo")],
                threads: vec![
                    thread_record(8, true, None),
                    thread_record(10, true, Some("session")),
                ],
                ..Default::default()
            },
            cx,
        )
    });
    cx.run_until_parked();
    let client = cx.update(|_, cx| Machines::local(cx));
    let answering = Rc::new(Cell::new(true));
    answer_subscriptions(&client, answering.clone(), Rc::default(), cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(8), window, cx)
    });
    cx.run_until_parked();
    // The new draft's agent never answers here.
    answering.set(false);
    let view = |shell: &Entity<Shell>, id: u64, cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| {
            match shell.open_threads.get(&local_thread(id)) {
                Some(OpenThread {
                    view: ThreadView::Agent(view),
                    ..
                }) => view.clone(),
                _ => panic!("thread {id} is open"),
            }
        })
    };
    let draft = view(&shell, 8, cx);
    cx.simulate_input("fix the header");
    assert!(cx.debug_bounds("new-thread").is_some());

    draft.update(cx, |view, cx| {
        view.change_new_thread_agent_for_test(AgentId::new("other"), cx)
    });
    cx.run_until_parked();
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.active_thread),
        Some(local_thread(10))
    );
    assert!(cx.debug_bounds("new-thread").is_some());
    assert!(cx.debug_bounds("thread-loading").is_none());
    let replacement = view(&shell, 10, cx);
    let text = replacement.read_with(cx, |view, cx| view.composer_text_for_test(cx));
    assert_eq!(text, "fix the header");
}

/// A draft made again after the user went to another thread doesn't bring them back: the new
/// one waits hidden in its place, with what was typed, saved.
#[gpui::test]
fn a_draft_made_again_behind_another_thread_stays_there(cx: &mut TestAppContext) {
    let (store, _) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(
            ProjectsSnapshot {
                projects: vec![demo_project(1, "/tmp/demo")],
                threads: vec![
                    thread_record(5, false, Some("session")),
                    thread_record(8, true, None),
                    thread_record(10, true, None),
                ],
                ..Default::default()
            },
            cx,
        )
    });
    cx.run_until_parked();
    let client = cx.update(|_, cx| Machines::local(cx));
    answer_subscriptions(&client, Rc::new(Cell::new(true)), Rc::default(), cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(8), window, cx)
    });
    cx.run_until_parked();
    cx.simulate_input("fix the header");
    let draft = shell
        .read_with(cx, |shell, _| shell.agent_view(local_thread(8)))
        .expect("the draft's view");

    draft.update(cx, |view, cx| {
        view.change_new_thread_agent_for_test(AgentId::new("other"), cx)
    });
    // Before the server has answered.
    assert!(!sent(cx).contains(&Request::DeleteThread(ThreadId(8))));
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(5), window, cx)
    });
    cx.run_until_parked();

    assert!(sent(cx).contains(&Request::DeleteThread(ThreadId(8))));
    shell.read_with(cx, |shell, cx| {
        assert_eq!(shell.active_thread, Some(local_thread(5)));
        assert_eq!(shell.is_kept(local_thread(10), cx), Some(true));
        let view = shell.agent_view(local_thread(10)).expect("the new draft");
        assert_eq!(view.read(cx).composer_text_for_test(cx), "fix the header");
    });
    assert!(sent(cx).iter().any(|request| matches!(
        request,
        Request::SetUnsentText { thread_id: ThreadId(10), text: Some(text), .. }
            if text == "fix the header"
    )));
}

/// A draft the user deletes stays deleted, though what was typed last wasn't saved yet.
#[gpui::test]
fn a_deleted_draft_is_not_made_again(cx: &mut TestAppContext) {
    let (store, _) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(
            ProjectsSnapshot {
                projects: vec![demo_project(1, "/tmp/demo")],
                threads: vec![thread_record(8, true, None), thread_record(10, true, None)],
                ..Default::default()
            },
            cx,
        )
    });
    cx.run_until_parked();
    let client = cx.update(|_, cx| Machines::local(cx));
    answer_subscriptions(&client, Rc::new(Cell::new(true)), Rc::default(), cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(8), window, cx)
    });
    cx.run_until_parked();
    cx.simulate_input("fix the header");
    store.update(cx, |store, cx| store.delete_thread(ThreadId(8), cx));
    cx.run_until_parked();
    assert!(sent(cx).contains(&Request::DeleteThread(ThreadId(8))));
    // The new draft the shell shows in its place is an empty one.
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    shell.read_with(cx, |shell, _| {
        assert!(shell.agent_view(local_thread(8)).is_none(), "its view goes")
    });
    assert!(!sent(cx).iter().any(|request| matches!(
        request,
        Request::SetUnsentText { thread_id, text: Some(_), .. } if *thread_id != ThreadId(8)
    )));
}

/// Draft 8, whose machine goes away with `leave` and comes back without it, having made 10 in
/// its place.
fn lose_draft<'a>(
    leave: impl FnOnce(&Entity<AgentView>, &Entity<ServerClient>, &mut VisualTestContext),
    cx: &'a mut TestAppContext,
) -> (Entity<Shell>, &'a mut VisualTestContext) {
    use crate::server_client::MachineStatus;

    let (store, _) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    let show = |threads: Vec<projects::Thread>, cx: &mut VisualTestContext| {
        store.update(cx, |store, cx| {
            store.set_snapshot(
                ProjectsSnapshot {
                    projects: vec![demo_project(1, "/tmp/demo")],
                    threads,
                    ..Default::default()
                },
                cx,
            )
        });
        cx.run_until_parked();
    };
    show(vec![thread_record(8, true, None)], cx);
    let client = cx.update(|_, cx| Machines::local(cx));
    answer_subscriptions(&client, Rc::new(Cell::new(false)), Rc::default(), cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(8), window, cx)
    });
    cx.run_until_parked();
    let draft = shell
        .read_with(cx, |shell, _| shell.agent_view(local_thread(8)))
        .expect("the draft's view");
    leave(&draft, &client, cx);
    cx.run_until_parked();
    drop(draft);

    client.update(cx, |client, cx| {
        client.set_status_for_test(MachineStatus::Online, cx)
    });
    cx.run_until_parked();
    // 8 is gone; 10 is what the server makes, which its snapshot says before it answers.
    show(vec![thread_record(10, true, None)], cx);
    (shell, cx)
}

/// A draft its server removed while the machine was away, typed in meanwhile, is made again
/// there with the text, in its place.
#[gpui::test]
fn a_draft_removed_while_typed_in_offline_is_made_again(cx: &mut TestAppContext) {
    use crate::server_client::MachineStatus;

    let (shell, cx) = lose_draft(
        |draft, client, cx| {
            client.update(cx, |client, cx| {
                client.set_status_for_test(MachineStatus::Reconnecting("timed out".into()), cx)
            });
            cx.run_until_parked();
            draft.update(cx, |view, cx| view.type_for_test("fix the header", cx));
        },
        cx,
    );
    shell.read_with(cx, |shell, cx| {
        assert_eq!(shell.active_thread, Some(local_thread(10)));
        let view = shell.agent_view(local_thread(10)).expect("the new draft");
        assert_eq!(view.read(cx).composer_text_for_test(cx), "fix the header");
        assert!(shell.agent_view(local_thread(8)).is_none());
    });
}

/// A draft's first message went with the connection, and its server removed the draft, which
/// it had as empty: the message goes from the one made again in its place, once.
#[gpui::test]
fn a_message_goes_from_the_draft_made_again(cx: &mut TestAppContext) {
    let (shell, cx) = lose_draft(
        |draft, client, cx| {
            // Not known to be gone yet: what's sent fails.
            client.update(cx, |client, _| client.fail_unanswered_for_test());
            draft.update(cx, |view, cx| {
                view.type_for_test("fix the header", cx);
                view.send_message(cx);
            });
        },
        cx,
    );
    let sent_in: Vec<ThreadId> = sent(cx)
        .into_iter()
        .filter_map(|request| match request {
            Request::Prompt {
                connection: ConnectionId::Thread(thread),
                prompt,
                ..
            } if prompt == PromptPart::text("fix the header") => Some(thread),
            _ => None,
        })
        .collect();
    assert_eq!(sent_in, [ThreadId(8), ThreadId(10)]);
    shell.read_with(cx, |shell, cx| {
        assert_eq!(shell.active_thread, Some(local_thread(10)));
        let view = shell.agent_view(local_thread(10)).expect("the new draft");
        assert_eq!(view.read(cx).composer_text_for_test(cx), "");
        assert!(shell.agent_view(local_thread(8)).is_none());
    });
}

/// Another agent picked while dictating into a draft: the dictation goes on in the draft made
/// in its place, which gets the last words and sends once they're in.
#[gpui::test]
fn a_dictation_goes_on_in_the_draft_made_again(cx: &mut TestAppContext) {
    use crate::dictation::session::{DictationPhase, DictationSession};
    use crate::dictation::{self, models};

    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cx.executor().allow_parking();
    let (store, _) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(
            ProjectsSnapshot {
                projects: vec![demo_project(1, "/tmp/demo")],
                threads: vec![
                    thread_record(8, true, None),
                    thread_record(10, true, Some("session")),
                ],
                ..Default::default()
            },
            cx,
        )
    });
    cx.run_until_parked();
    let client = cx.update(|_, cx| Machines::local(cx));
    answer_subscriptions(&client, Rc::new(Cell::new(true)), Rc::default(), cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(8), window, cx)
    });
    cx.run_until_parked();
    cx.simulate_input("Please ");

    let directory = tempfile::tempdir().expect("temporary directory");
    let helper = directory.path().join("hearing");
    std::fs::write(
        &helper,
        r#"#!/bin/sh
echo '{"event":"languages","languages":["en-US"]}'
echo '{"event":"recording"}'
echo '{"event":"audio","samples":"AAAAPwAAgL8="}'
read command
echo '{"event":"stopped"}'
"#,
    )
    .expect("writing the fake helper");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755))
            .expect("making it executable");
    }
    cx.update(|_, cx| {
        dictation::set_support_for_test(dictation::Support::Available, Some(helper), cx);
        models::set_recognizer_for_test(std::sync::Arc::new(models::FakeRecognizer), cx);
    });
    let view = |id: u64, cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| {
            match shell.open_threads.get(&local_thread(id)) {
                Some(OpenThread {
                    view: ThreadView::Agent(view),
                    ..
                }) => view.clone(),
                _ => panic!("thread {id} is open"),
            }
        })
    };
    let until = |cx: &mut VisualTestContext, what: &str, done: &dyn Fn(&App) -> bool| {
        for _ in 0..500 {
            cx.run_until_parked();
            if cx.update(|_, cx| done(cx)) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("never {what}");
    };
    let draft = view(8, cx);
    draft.update(cx, |view, cx| assert!(view.start_dictation(cx)));
    until(cx, "showed its guess", &|cx| {
        draft.read(cx).composer_text_for_test(cx) == "Please hello"
    });

    draft.update(cx, |view, cx| {
        view.change_new_thread_agent_for_test(AgentId::new("other"), cx)
    });
    until(cx, "went on in the new draft", &|cx| {
        DictationSession::global(cx)
            .read(cx)
            .is_target(local_thread(10))
    });
    let replacement = view(10, cx);
    // It isn't out of sight, so nothing floats over the window for it.
    assert!(cx.debug_bounds("dictation-pill").is_none());
    cx.update(|_, cx| {
        assert_eq!(
            DictationSession::global(cx).read(cx).phase(),
            &DictationPhase::Listening
        );
        assert!(DictationSession::send_after_dictation(local_thread(10), cx));
    });
    until(cx, "finished", &|cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Idle
    });
    cx.run_until_parked();
    let left = replacement.read_with(cx, |view, cx| view.composer_text_for_test(cx));
    assert_eq!(left, "", "it was sent");
    let sent = client.read_with(cx, |client, _| client.sent_for_test());
    assert!(
        sent.iter().any(|request| matches!(
            request,
            Request::Prompt { connection: ConnectionId::Thread(ThreadId(10)), prompt, .. }
                if *prompt == agentz_protocol::PromptPart::text("Please Hello um world.")
        )),
        "{sent:?}"
    );
}

/// A terminal thread left for another streams no frames until it's opened again.
#[gpui::test]
fn a_terminal_thread_not_shown_stops_streaming(cx: &mut TestAppContext) {
    init_places(cx);
    let client = cx.update(|cx| Machines::local(cx));
    client.update(cx, |client, cx| {
        let terminal = |id: u64| {
            serde_json::from_value(serde_json::json!({
                "id": id,
                "project_id": 1,
                "title": "demo shell",
                "terminal": {},
            }))
            .expect("a terminal thread")
        };
        client.projects().clone().update(cx, |store, cx| {
            let mut snapshot = store.snapshot();
            snapshot.threads.extend([terminal(6), terminal(7)]);
            store.set_snapshot(snapshot, cx)
        });
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    let mut streaming_with_open = |thread: u64| {
        shell.update_in(cx, |shell, window, cx| {
            shell.open_thread(local_thread(thread), window, cx)
        });
        cx.run_until_parked();
        [6, 7].map(|thread| {
            client
                .read_with(cx, |client, _| {
                    client.terminal(&TerminalKey::Thread(ThreadId(thread)))
                })
                .is_some_and(|terminal| {
                    terminal.read_with(cx, |terminal, _| terminal.is_streaming())
                })
        })
    };
    assert_eq!(streaming_with_open(6), [true, false]);
    assert_eq!(streaming_with_open(7), [false, true]);
    assert_eq!(streaming_with_open(6), [true, false]);
}
