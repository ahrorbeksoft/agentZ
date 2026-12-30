//! When a thread asks for the user's attention, and changes refused while its machine is
//! offline.

use gpui::{Entity, TestAppContext};
use std::cell::RefCell;
use std::rc::Rc;

use super::*;

/// A server with one project, the app's copy of it, and the attention its threads asked for.
pub(super) struct Demo {
    pub(super) server: projects::ProjectStore,
    pub(super) project: ProjectId,
    pub(super) client: Entity<ServerClient>,
    pub(super) store: Entity<ProjectStore>,
    attention: Rc<RefCell<Vec<(ThreadId, ThreadStatus)>>>,
}

impl Demo {
    pub(super) fn new(cx: &mut TestAppContext) -> Self {
        let client = cx.update(|cx| {
            crate::init_for_test(cx);
            let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
            client.update(cx, |client, cx| client.set_online_for_test(cx));
            client
        });
        let store = client.read_with(cx, |client, _| client.projects().clone());
        let attention = Rc::new(RefCell::new(Vec::new()));
        cx.update(|cx| {
            let attention = attention.clone();
            cx.subscribe(&store, move |_, event: &ProjectStoreEvent, _| {
                if let ProjectStoreEvent::NeedsAttention(id, status) = event {
                    attention.borrow_mut().push((*id, *status));
                }
            })
            .detach();
        });
        let mut server = projects::ProjectStore::load(None).expect("loads");
        let project = server.add_project("/tmp/demo".into());
        Self {
            server,
            project,
            client,
            store,
            attention,
        }
    }

    /// The app takes in the server's threads as they are now: how it shows `thread` then.
    pub(super) fn show(&self, thread: ThreadId, cx: &mut TestAppContext) -> Option<ThreadStatus> {
        self.store.update(cx, |store, cx| {
            store.set_snapshot(self.server.snapshot(), cx);
            store.thread_status(thread)
        })
    }

    pub(super) fn attention(&self) -> Vec<(ThreadId, ThreadStatus)> {
        self.attention.borrow().clone()
    }

    pub(super) fn forget_attention(&self) {
        self.attention.borrow_mut().clear();
    }
}

fn parent_and_child(demo: &mut Demo) -> (ThreadId, ThreadId) {
    let parent = demo
        .server
        .add_thread(demo.project, "Parent", None)
        .expect("thread");
    let child = demo
        .server
        .add_subthread(
            projects::Task {
                parent,
                prompt: "Look into it".into(),
                client_request_id: None,
                outcome: None,
                delivered: false,
                agent_session: None,
                runs_on: None,
                workflow: None,
                parent_machine: None,
                stoppable: false,
                can_delegate: false,
                changes: None,
            },
            None,
        )
        .expect("subthread");
    (parent, child)
}

#[gpui::test]
fn a_thread_waiting_for_input_asks_for_attention(cx: &mut TestAppContext) {
    let mut demo = Demo::new(cx);
    let thread = demo
        .server
        .add_thread(demo.project, "Thread", None)
        .expect("thread");
    assert_eq!(demo.show(thread, cx), None);

    demo.server.set_thread_awaiting_input(thread, true);
    assert_eq!(demo.show(thread, cx), Some(ThreadStatus::AwaitingInput));

    // A permission request is more pressing than a question.
    demo.server.set_thread_blocked(thread, true);
    assert_eq!(demo.show(thread, cx), Some(ThreadStatus::PendingApproval));

    demo.server.set_thread_blocked(thread, false);
    demo.server.set_thread_awaiting_input(thread, false);
    assert_eq!(demo.show(thread, cx), None);
    assert_eq!(
        demo.attention(),
        vec![
            (thread, ThreadStatus::AwaitingInput),
            (thread, ThreadStatus::PendingApproval),
        ]
    );
}

/// An agent's card asks once: the end of the turn that raised it isn't told as well, nor is one
/// after which the thread moves.
#[gpui::test]
fn a_turn_that_ends_on_a_card_is_told_once(cx: &mut TestAppContext) {
    let mut demo = Demo::new(cx);
    let thread = demo
        .server
        .add_thread(demo.project, "Thread", None)
        .expect("thread");
    demo.show(thread, cx);
    demo.server.set_thread_working(thread, true);
    demo.show(thread, cx);
    demo.server.set_thread_blocked(thread, true);
    demo.show(thread, cx);
    demo.server.set_thread_working(thread, false);
    demo.show(thread, cx);
    assert_eq!(
        demo.attention(),
        vec![(thread, ThreadStatus::PendingApproval)]
    );

    // Accepted while it works on.
    demo.forget_attention();
    demo.server.set_thread_blocked(thread, false);
    demo.server.set_thread_working(thread, true);
    demo.server.set_moving_to(
        thread,
        Some(projects::ThreadMove {
            id: projects::MoveId("0".repeat(32)),
            machine: projects::MovedMachine {
                id: "devbox".into(),
                label: "devbox".into(),
                host: "devbox".into(),
            },
            state: projects::MoveState::Accepted,
            left: None,
            asked: None,
        }),
    );
    demo.show(thread, cx);
    demo.server.set_thread_working(thread, false);
    demo.show(thread, cx);
    assert_eq!(demo.attention(), vec![]);
}

/// A turn that left work in the background shows the thread waiting, and asks for
/// attention only once that work is over.
#[gpui::test]
fn a_waiting_thread_asks_for_attention_once_done(cx: &mut TestAppContext) {
    let mut demo = Demo::new(cx);
    let thread = demo
        .server
        .add_thread(demo.project, "Thread", None)
        .expect("thread");
    assert_eq!(demo.show(thread, cx), None);

    demo.server.set_thread_working(thread, true);
    assert_eq!(demo.show(thread, cx), Some(ThreadStatus::Working));
    demo.server.set_thread_waiting(thread, true);
    demo.server.set_thread_working(thread, false);
    // Its work goes on after the turn, so it isn't complete: it shows as Waiting, as in
    // t3code, with only the soft sound for it.
    assert_eq!(demo.show(thread, cx), Some(ThreadStatus::Waiting));
    assert_eq!(demo.attention(), vec![(thread, ThreadStatus::Waiting)]);

    demo.server.set_thread_waiting(thread, false);
    assert_eq!(demo.show(thread, cx), Some(ThreadStatus::Completed));
    assert_eq!(
        demo.attention(),
        vec![
            (thread, ThreadStatus::Waiting),
            (thread, ThreadStatus::Completed)
        ]
    );
}

/// The answer to a message that left its thread snoozed asks for no attention, as the thread
/// stays away; a question after it does.
#[gpui::test]
fn a_thread_left_snoozed_asks_for_attention_only_when_it_needs_the_user(cx: &mut TestAppContext) {
    let mut demo = Demo::new(cx);
    let thread = demo
        .server
        .add_thread(demo.project, "Thread", None)
        .expect("thread");
    demo.server
        .snooze_thread(thread, projects::indefinitely())
        .expect("snooze");
    demo.server.keep_snoozed(thread);
    demo.show(thread, cx);

    demo.server.set_thread_working(thread, true);
    demo.show(thread, cx);
    demo.server.set_thread_working(thread, false);
    assert_eq!(demo.show(thread, cx), Some(ThreadStatus::Completed));
    assert!(demo.attention().is_empty());

    demo.server.set_thread_awaiting_input(thread, true);
    demo.show(thread, cx);
    assert_eq!(demo.attention(), [(thread, ThreadStatus::AwaitingInput)]);
}

/// A subthread never asks for attention: its request shows on its parent, silently, and
/// its end is the parent's to hear.
#[gpui::test]
fn subthreads_ask_for_no_attention(cx: &mut TestAppContext) {
    let mut demo = Demo::new(cx);
    let (parent, child) = parent_and_child(&mut demo);
    assert_eq!(demo.show(parent, cx), None);

    demo.server.set_thread_working(child, true);
    assert_eq!(demo.show(parent, cx), Some(ThreadStatus::Working));
    demo.server.set_thread_blocked(child, true);
    assert_eq!(demo.show(parent, cx), Some(ThreadStatus::PendingApproval));
    demo.server.set_thread_awaiting_input(child, true);
    demo.show(parent, cx);
    demo.server.set_thread_blocked(child, false);
    assert_eq!(demo.show(parent, cx), Some(ThreadStatus::AwaitingInput));
    demo.server.set_thread_awaiting_input(child, false);
    demo.server.set_thread_working(child, false);
    demo.show(parent, cx);
    assert!(demo.attention().is_empty());
}

/// A thread waiting for its workflow says so while the workflow's agents work, as its
/// conversation does, and still counts as at work: it can't move to another machine then.
#[gpui::test]
fn a_thread_waits_for_its_working_subthreads(cx: &mut TestAppContext) {
    let mut demo = Demo::new(cx);
    let (parent, child) = parent_and_child(&mut demo);
    demo.server.set_thread_working(parent, true);
    demo.server.set_thread_working(child, true);
    demo.server.set_thread_waiting(parent, true);
    assert_eq!(demo.show(parent, cx), Some(ThreadStatus::Working));

    demo.server.set_thread_working(parent, false);
    assert_eq!(demo.show(parent, cx), Some(ThreadStatus::Waiting));
    let is_at_work = |cx: &mut TestAppContext| {
        demo.store
            .read_with(cx, |store, _| store.is_at_work(parent))
    };
    assert!(is_at_work(cx));
    demo.server.set_thread_blocked(child, true);
    assert_eq!(demo.show(parent, cx), Some(ThreadStatus::PendingApproval));
    demo.server.set_thread_blocked(child, false);

    demo.server.set_thread_working(child, false);
    assert_eq!(demo.show(parent, cx), Some(ThreadStatus::Waiting));
    assert!(!is_at_work(cx));
}

/// Nothing changes in the app's copy, or is sent, while the thread's machine isn't connected:
/// it looked done, and came undone as the machine came back.
#[gpui::test]
fn an_offline_machines_threads_stay_as_they_are(cx: &mut TestAppContext) {
    let mut demo = Demo::new(cx);
    let thread = demo
        .server
        .add_thread(demo.project, "Thread", None)
        .expect("thread");
    demo.show(thread, cx);
    let refused = Rc::new(RefCell::new(0));
    cx.update(|cx| {
        let refused = refused.clone();
        cx.subscribe(&demo.store, move |_, event: &ProjectStoreEvent, _| {
            if let ProjectStoreEvent::Refused = event {
                *refused.borrow_mut() += 1;
            }
        })
        .detach();
    });
    demo.client.update(cx, |client, cx| {
        client.set_status_for_test(
            crate::server_client::MachineStatus::Reconnecting("no route".into()),
            cx,
        )
    });
    let sent = demo
        .client
        .read_with(cx, |client, _| client.sent_for_test().len());
    let later = crate::clock::now() + std::time::Duration::from_secs(60);
    let changes: [&dyn Fn(&mut ProjectStore, &mut Context<ProjectStore>); 6] = [
        &|store, cx| store.archive_thread(thread, cx),
        &|store, cx| store.pin_thread(thread, None, cx),
        &|store, cx| store.set_custom_title(thread, "Renamed".into(), cx),
        &|store, cx| assert!(store.snooze_thread(thread, later, cx).is_err()),
        &|store, cx| store.reorder_threads(ThreadSection::Active, vec![(thread, "m".into())], cx),
        &|store, cx| store.delete_thread(thread, cx),
    ];
    for change in changes {
        demo.store.update(cx, |store, cx| change(store, cx));
    }
    assert_eq!(*refused.borrow(), changes.len());
    demo.store.read_with(cx, |store, _| {
        assert_eq!(store.thread(thread), demo.server.thread(thread));
    });
    demo.client.read_with(cx, |client, _| {
        assert_eq!(client.sent_for_test().len(), sent);
    });
}

/// While a change is unanswered the app's copy may hold one that never arrived, so a session
/// resumed then has the projects whole, whichever comes first: the new connection or the word
/// that the change failed.
#[gpui::test]
fn a_session_resumed_with_a_change_unanswered_brings_the_projects_whole(cx: &mut TestAppContext) {
    let mut demo = Demo::new(cx);
    let thread = demo
        .server
        .add_thread(demo.project, "Thread", None)
        .expect("thread");
    demo.show(thread, cx);
    let resumes = |cx: &mut TestAppContext| {
        demo.client
            .read_with(cx, |client, _| client.resumes_projects_for_test())
    };
    let archive = |cx: &mut TestAppContext| {
        demo.store.update(cx, |store, cx| {
            store.archive_thread(thread, cx);
            store.unarchive_thread(thread, cx);
        })
    };
    demo.client.update(cx, |client, _| {
        client.note_projects_revision_for_test();
        client.answer_for_test(|_| Some(Response::Ok));
    });
    archive(cx);
    assert!(!resumes(cx), "not answered yet");
    cx.run_until_parked();
    assert!(resumes(cx));

    demo.client
        .update(cx, |client, _| client.answer_for_test(|_| None));
    archive(cx);
    cx.run_until_parked();
    assert!(!resumes(cx), "it failed");
}
