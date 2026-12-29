//! A thread kept in the machine's local copy (`server_client/local_copy.rs`) is drawn at once
//! as it opens, before the server answers, and resumes from the server's copy it matches.

use std::sync::Arc;

use agentz_protocol::ConnectionId;
use agentz_protocol::thread::{ThreadState, ThreadUpdate, ThreadView, TurnOutline};

use crate::server_client::local_copy::{MachineCopy, ThreadCopy};

use super::*;

fn kept_entries() -> Vec<Entry> {
    vec![
        Entry::UserMessage("Fix the login".into()),
        Entry::AgentMessage("Fixed: the redirect kept the old token.".into()),
    ]
}

/// Opens thread 2 on a client holding a copy of it from before, connected or not yet.
fn open_kept(
    online: bool,
    answer: impl Fn(&Request) -> Option<Response> + 'static,
    cx: &mut TestAppContext,
) -> (
    Entity<AgentView>,
    Entity<ServerClient>,
    &mut VisualTestContext,
) {
    let copy = MachineCopy {
        machine_id: Some("machine".into()),
        threads: vec![Arc::new(ThreadCopy {
            connection: ConnectionId::Thread(ThreadId(2)),
            copy: 30,
            revision: 4,
            view: ThreadView {
                state: Default::default(),
                entries: kept_entries(),
            },
            first_loaded: 0,
            elided: Vec::new(),
            outline: Vec::new(),
        })],
        ..MachineCopy::default()
    };
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, cx| {
            // Not online, a request fails as unconnected, as it does while the app starts.
            if online {
                client.set_online_for_test(cx);
                client.hold_unanswered_for_test();
            }
            client.answer_for_test(answer);
            client.set_local_copy_for_test(copy, cx);
        });
        let projects = client.read(cx).projects().clone();
        projects.update(cx, |store, cx| {
            store.set_snapshot(snapshot(Some("Fix the login")), cx)
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (view, cx) = cx.add_window_view(|_, cx| {
        let thread = AgentThread::shared(&client, ThreadId(2), cx);
        AgentView::new(
            ThreadId(2),
            thread,
            "New thread".into(),
            Some(AgentId::new("mock")),
            cx,
        )
    });
    (view, client, cx)
}

/// Before the server answers, the conversation shows as it was kept, and the thread asks to
/// resume from the copy it holds rather than for a window.
#[gpui::test]
fn a_kept_thread_is_drawn_before_the_server_answers(cx: &mut TestAppContext) {
    let (view, client, cx) = open_kept(true, |_| None, cx);
    cx.run_until_parked();
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.entries().to_vec()),
        kept_entries()
    );
    assert!(cx.debug_bounds("user-bubble-0").is_some(), "drawn");
    let sent = sent(&client, cx);
    assert!(
        sent.contains(&Request::ResumeThread {
            connection: ConnectionId::Thread(ThreadId(2)),
            copy: 30,
            revision: 4,
        }),
        "{sent:?}"
    );
    assert!(
        !sent
            .iter()
            .any(|request| matches!(request, Request::SubscribeThread(_)))
    );
}

/// The server kept the copy: the updates since, which came before its answer, go onto it,
/// and the thread resumes from the copy's new id and revision next time.
#[gpui::test]
fn a_kept_thread_takes_what_changed_since(cx: &mut TestAppContext) {
    let (view, client, cx) = open_kept(
        true,
        |request| match request {
            Request::ResumeThread { .. } => Some(Response::ThreadResumed { copy: 31 }),
            _ => None,
        },
        cx,
    );
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut entries = kept_entries();
    entries.push(Entry::UserMessage("And the logout".into()));
    // Sent before the answer, so it waits for it.
    let previous = ThreadView {
        state: Default::default(),
        entries: kept_entries(),
    };
    let now = ThreadView {
        state: Default::default(),
        entries: entries.clone(),
    };
    let update = ThreadUpdate {
        revision: 5,
        ..now.changes_since(&previous).expect("a change")
    };
    thread.update(cx, |thread, cx| thread.apply_update(update, cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.entries(), entries.as_slice());
        assert_eq!(thread.resume_point(), Some((31, 5)));
    });
    // Kept as it is now.
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(3));
    cx.run_until_parked();
    let kept = client.read_with(cx, |client, _| {
        client.local_thread_copy(ConnectionId::Thread(ThreadId(2)))
    });
    let kept = kept.expect("kept");
    assert_eq!((kept.copy, kept.revision), (31, 5));
    assert_eq!(kept.view.entries, entries);
}

/// Drawn from the copy before the connection opens, the thread's subscription fails as
/// unconnected. That isn't the agent failing: the thread waits, and resumes once connected,
/// with no "couldn't start" over it.
#[gpui::test]
fn a_kept_thread_waits_for_the_connection(cx: &mut TestAppContext) {
    let (view, client, cx) = open_kept(false, |_| None, cx);
    cx.run_until_parked();
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let failed = |thread: &Entity<AgentThread>, cx: &mut VisualTestContext| {
        thread.read_with(cx, |thread, _| {
            matches!(thread.state.status, ConnectionStatus::Failed(_))
        })
    };
    assert!(!failed(&thread, cx), "failed before connecting");
    assert_eq!(
        thread.read_with(cx, |thread, _| thread.entries().to_vec()),
        kept_entries()
    );

    client.update(cx, |client, cx| {
        client.set_online_for_test(cx);
        client.answer_for_test(|request| match request {
            Request::ResumeThread { .. } => Some(Response::ThreadResumed { copy: 31 }),
            _ => None,
        });
    });
    thread.update(cx, |thread, cx| thread.reconnected(cx));
    cx.run_until_parked();
    assert!(!failed(&thread, cx), "failed once connected");
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.entries(), kept_entries().as_slice());
        assert_eq!(thread.resume_point(), Some((31, 4)));
    });
}

/// A failure only this app saw shows over the thread, but the copy it keeps, and the thread
/// once it resumes, have the server's status: the server sends a status only when its own
/// changes, so a failure kept in the copy stayed over the thread for good.
#[gpui::test]
fn a_failure_seen_here_is_not_kept(cx: &mut TestAppContext) {
    let (view, client, cx) = open_kept(
        true,
        |request| match request {
            Request::ResumeThread { .. } => Some(Response::Ok),
            _ => None,
        },
        cx,
    );
    cx.run_until_parked();
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    assert!(thread.read_with(cx, |thread, _| matches!(
        thread.state.status,
        ConnectionStatus::Failed(_)
    )));
    let kept = thread
        .read_with(cx, |thread, _| thread.local_copy())
        .expect("kept");
    assert_eq!(kept.view.state.status, ThreadState::default().status);

    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::ResumeThread { .. } => Some(Response::ThreadResumed { copy: 31 }),
            _ => None,
        })
    });
    thread.update(cx, |thread, cx| thread.reconnected(cx));
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.state.status, ThreadState::default().status);
    });
}

/// What the earlier turns say is asked for apart, with the server's copy as it was, and is kept
/// too: opened again, the thread doesn't ask for it once more.
#[gpui::test]
fn a_kept_thread_keeps_what_its_earlier_turns_say(cx: &mut TestAppContext) {
    let (view, client, cx) = open_kept(
        true,
        |request| match request {
            Request::ResumeThread { .. } => Some(Response::ThreadResumed { copy: 31 }),
            Request::ThreadOutline { .. } => Some(Response::ThreadOutline(vec![TurnOutline {
                entry: 0,
                message: "Fix the login".into(),
                reply: None,
            }])),
            _ => None,
        },
        cx,
    );
    cx.run_until_parked();
    let without_text = TurnOutline {
        entry: 0,
        message: String::new(),
        reply: None,
    };
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let kept = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_secs(5));
        cx.run_until_parked();
        client.read_with(cx, |client, _| {
            let copy = client.local_thread_copy(ConnectionId::Thread(ThreadId(2)));
            copy.expect("a copy").outline.clone()
        })
    };
    assert!(kept(cx).is_empty(), "as it was resumed");
    thread.update(cx, |thread, _| {
        thread.hold_from_for_test(1, vec![without_text], Vec::new());
    });
    thread.update(cx, |thread, cx| thread.load_outline(cx));
    assert_eq!(kept(cx)[0].message, "Fix the login");
}
