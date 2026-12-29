//! Tests of a thread that moves between machines, in its view: the line where it changed
//! machines, the copy that stayed, how it arrived and why it couldn't go.

use agentz_protocol::thread_move::{BranchTaken, MoveNote, MoveRequest, MoveState, Release};

use super::*;
use crate::confirm_dialog::ConfirmRequest;
use crate::machines::thread_moves::test_support::{
    asked, change, machine, move_id, moved_from, moving, snapshot, thread,
};
use crate::machines::thread_moves::{Destination, NewMove};
use crate::server_client::MachineStatus;

pub(super) const DEVBOX: MachineId = MachineId::Remote(1);

/// What the view asked of the shell.
#[derive(Clone)]
pub(super) enum Asked {
    Opens(ThreadKey),
    Confirms(ConfirmRequest),
    Moves(Option<MachineId>),
}

pub(super) type Events = Rc<RefCell<Vec<Asked>>>;

/// This Mac with thread 5 as `here`, and devbox with thread 20 as `there`.
pub(super) fn machines(
    here: projects::Thread,
    there: Option<projects::Thread>,
    cx: &mut TestAppContext,
) -> (Entity<ServerClient>, Entity<ServerClient>) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let mac = machine(
            MachineId::Local,
            "mac",
            snapshot("/mac/shop", vec![here]),
            cx,
        );
        let devbox = machine(
            DEVBOX,
            "devbox",
            snapshot("/srv/shop", there.into_iter().collect()),
            cx,
        );
        crate::machines::init_for_test(vec![mac.clone(), devbox.clone()], cx);
        (mac, devbox)
    })
}

fn went() -> projects::Thread {
    moving(
        thread(5),
        1,
        "devbox",
        MoveState::Moved {
            thread_id: ThreadId(20),
        },
    )
}

pub(super) fn open_with_events<'a>(
    client: &Entity<ServerClient>,
    thread_id: u64,
    cx: &'a mut TestAppContext,
) -> (Entity<AgentView>, Events, &'a mut VisualTestContext) {
    let (view, cx) = open_on(client, thread_id, cx);
    let events = Events::default();
    cx.update(|_, cx| {
        let events = events.clone();
        cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            events.borrow_mut().extend(match event {
                AgentViewEvent::OpenThreadOn(key) => Some(Asked::Opens(*key)),
                AgentViewEvent::Confirm(request) => Some(Asked::Confirms(request.clone())),
                AgentViewEvent::MoveToMachine { to } => Some(Asked::Moves(*to)),
                _ => None,
            })
        })
        .detach();
    });
    let conversation = view.read_with(cx, |view, _| view.thread.clone());
    conversation.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Rename them".into()),
                Entry::AgentMessage("Done.".into()),
                Entry::UserMessage("Run the tests".into()),
                Entry::AgentMessage("They pass.".into()),
            ],
            cx,
        );
        thread.set_status_for_test(ConnectionStatus::Ready, cx);
    });
    cx.run_until_parked();
    (view, events, cx)
}

pub(super) fn set_offline(client: &Entity<ServerClient>, cx: &mut VisualTestContext) {
    client.update(cx, |client, cx| {
        client.set_status_for_test(MachineStatus::Reconnecting("no route".into()), cx)
    });
    cx.run_until_parked();
}

fn opened_threads(events: &Events) -> Vec<ThreadKey> {
    events
        .borrow()
        .iter()
        .filter_map(|event| match event {
            Asked::Opens(key) => Some(*key),
            _ => None,
        })
        .collect()
}

/// The line stands after what was said on the other machine, and its name there opens the copy
/// that stayed, while there's one to open. Offline, its own machine's bar offers it too.
#[gpui::test]
fn the_moved_line_leads_to_the_copy(cx: &mut TestAppContext) {
    let (mac, devbox) = machines(went(), Some(moved_from(thread(20), 1, "mac", 5)), cx);
    let (view, events, cx) = open_with_events(&devbox, 20, cx);
    let rows = view.read_with(cx, |view, _| view.rows.clone());
    let line = rows
        .iter()
        .position(|row| *row == Row::Moved(0))
        .expect("the line");
    let next_message = rows
        .iter()
        .position(|row| *row == Row::Entry(2))
        .expect("the message after it");
    assert_eq!(line + 1, next_message, "{rows:?}");
    assert!(cx.debug_bounds("moved-divider-0").is_some());

    let copy = ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(5),
    };
    click("moved-from-0", cx);
    assert_eq!(opened_threads(&events), [copy]);

    set_offline(&devbox, cx);
    click("offline-bar-open-copy", cx);
    assert_eq!(opened_threads(&events), [copy, copy]);

    // Taken up again there, it's no copy of this.
    change(&mac, vec![thread(5)], cx);
    assert!(cx.debug_bounds("offline-bar-open-copy").is_none());
    devbox.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
    cx.run_until_parked();
    click("moved-from-0", cx);
    assert_eq!(opened_threads(&events).len(), 2);
}

/// The copy that stayed only reads: it leads to the thread, or with that machine out of reach
/// goes on here once the user confirmed that there may then be two.
#[gpui::test]
fn the_copy_that_stayed_leads_on(cx: &mut TestAppContext) {
    let (mac, devbox) = machines(went(), Some(moved_from(thread(20), 1, "mac", 5)), cx);
    let (_view, events, cx) = open_with_events(&mac, 5, cx);
    assert!(cx.debug_bounds("This thread moved to devbox.").is_some());
    assert!(cx.debug_bounds("composer-notices").is_none());
    click("move-open-there", cx);
    let there = ThreadKey {
        machine: DEVBOX,
        thread: ThreadId(20),
    };
    assert_eq!(opened_threads(&events), [there]);

    set_offline(&devbox, cx);
    assert!(
        cx.debug_bounds("This thread moved to devbox, which is offline.")
            .is_some()
    );
    click("move-go-on-here", cx);
    assert!(asked(&mac, cx).is_empty(), "it asks first");
    let request = events
        .borrow()
        .iter()
        .find_map(|event| match event {
            Asked::Confirms(request) => Some(request.clone()),
            _ => None,
        })
        .expect("a question");
    assert_eq!(request.title, "Go on here?");
    cx.update(|window, cx| (request.on_confirm)(window, cx));
    let release = |why| MoveRequest::Release {
        id: move_id(1),
        why,
    };
    assert_eq!(asked(&mac, cx), [release(Release::GoesOnHere)]);

    // An app without that machine knows it by its host name.
    cx.update(|_, cx| {
        Machines::global(cx).update(cx, |machines, cx| {
            machines.set_clients_for_test(vec![mac.clone()], cx)
        })
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("This thread moved to devbox.local.")
            .is_some()
    );
    assert!(cx.debug_bounds("move-go-on-here").is_some());
}

/// A thread another app moves says so, and one that waits for a machine that's gone can be
/// kept here.
#[gpui::test]
fn another_apps_move_shows(cx: &mut TestAppContext) {
    let (mac, devbox) = machines(moving(thread(5), 1, "devbox", MoveState::Sending), None, cx);
    let (_view, events, cx) = open_with_events(&mac, 5, cx);
    assert!(cx.debug_bounds("Moving to devbox…").is_some());
    assert!(cx.debug_bounds("move-cancel").is_none());

    set_offline(&devbox, cx);
    let waiting = MoveState::Confirming {
        changed: Vec::new(),
    };
    change(&mac, vec![moving(thread(5), 1, "devbox", waiting)], cx);
    assert!(cx.debug_bounds("Waiting to hear from devbox.").is_some());
    click("move-keep-here", cx);
    assert!(events.borrow().iter().any(|event| matches!(
        event,
        Asked::Confirms(request) if request.title == "Keep it here?"
    )));
}

/// Why a move failed stands over the composer with a way to try again, until the user closes
/// it.
#[gpui::test]
fn a_failed_move_says_why(cx: &mut TestAppContext) {
    let failed = MoveState::Failed {
        reason: "its disk is full".into(),
    };
    let (mac, _devbox) = machines(moving(thread(5), 1, "devbox", failed), None, cx);
    let (view, events, cx) = open_with_events(&mac, 5, cx);
    assert!(cx.debug_bounds("move-bar").is_none());
    assert!(cx.debug_bounds("move-failed").is_some());
    let words = view.read_with(cx, |view, cx| view.failed_move_words(cx));
    assert_eq!(
        words,
        Some((
            "Couldn't move to devbox".into(),
            "Its disk is full. Everything is still here.".into(),
            Some(DEVBOX)
        ))
    );
    click("move-try-again", cx);
    assert!(
        events
            .borrow()
            .iter()
            .any(|event| matches!(event, Asked::Moves(Some(DEVBOX))))
    );
    click("move-failed-dismiss", cx);
    assert_eq!(
        asked(&mac, cx),
        [MoveRequest::Release {
            id: move_id(1),
            why: Release::Dismissed
        }]
    );
}

/// The newest failure shows, also one that ended before the thread's machine heard of it, which
/// still has the one before.
#[gpui::test]
fn the_newest_failure_shows(cx: &mut TestAppContext) {
    let failed = MoveState::Failed {
        reason: "Its disk is full".into(),
    };
    let (mac, _devbox) = machines(moving(thread(5), 1, "vps", failed), None, cx);
    let (view, _events, cx) = open_with_events(&mac, 5, cx);
    cx.update(|_, cx| {
        Machines::global(cx).update(cx, |machines, cx| {
            machines.move_thread(
                NewMove {
                    key: ThreadKey {
                        machine: MachineId::Local,
                        thread: ThreadId(5),
                    },
                    to: DEVBOX,
                    destination: Destination::Chat,
                    agent_id: AgentId::new("mock"),
                    account: AccountChoice::Default,
                    same_login: false,
                    card: None,
                },
                cx,
            )
        })
    });
    cx.run_until_parked();
    let words = view.read_with(cx, |view, cx| view.failed_move_words(cx));
    assert_eq!(
        words,
        Some((
            "Couldn't move to devbox".into(),
            "Not connected to mac. Everything is still here.".into(),
            Some(DEVBOX)
        ))
    );
}

/// What isn't as the user may expect is said once the thread is there, until they close it.
#[gpui::test]
fn how_it_arrived_is_said_until_its_closed(cx: &mut TestAppContext) {
    let mut there = moved_from(thread(20), 1, "mac", 5);
    there.moves[0].notes = vec![MoveNote::OwnBranch {
        branch: "agentz/cart".into(),
        had: Some("main".into()),
        why: BranchTaken::DefaultBranch,
    }];
    let (_mac, devbox) = machines(went(), Some(there), cx);
    let (_view, _events, cx) = open_with_events(&devbox, 20, cx);
    assert!(cx.debug_bounds("moved-notice").is_some());
    click("moved-notice-dismiss", cx);
    assert_eq!(
        asked(&devbox, cx),
        [MoveRequest::Release {
            id: move_id(1),
            why: Release::Dismissed
        }]
    );
    change(&devbox, vec![moved_from(thread(20), 1, "mac", 5)], cx);
    assert!(cx.debug_bounds("moved-notice").is_none());
}

/// What's typed in another app's composer while the thread goes isn't lost: it's added to what
/// isn't sent yet on the other machine, once.
#[gpui::test]
fn words_typed_meanwhile_go_after_it(cx: &mut TestAppContext) {
    let (mac, devbox) = machines(thread(5), None, cx);
    let (view, _events, cx) = open_with_events(&mac, 5, cx);
    let mut sending = thread(5);
    sending.unsent_text = Some("Then deploy".into());
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("Wait for me", cx))
    });
    change(
        &mac,
        vec![moving(sending, 1, "devbox", MoveState::Sending)],
        cx,
    );
    let mut there = moved_from(thread(20), 1, "mac", 5);
    there.unsent_text = Some("Then deploy".into());
    change(&devbox, vec![there], cx);
    change(&mac, vec![went()], cx);
    let texts = |cx: &VisualTestContext| {
        devbox.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter_map(|request| match request {
                    Request::SetUnsentText {
                        thread_id, text, ..
                    } => Some((thread_id, text)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
    };
    let expected = [(ThreadId(20), Some("Then deploy\n\nWait for me".to_string()))];
    assert_eq!(texts(cx), expected);
    change(&mac, vec![went()], cx);
    assert_eq!(texts(cx), expected);
}

/// The thread was packed in the middle of what's typed, and the other machine's list has it only
/// later: the whole takes the place of what went, rather than following it.
#[gpui::test]
fn words_that_go_on_from_what_went_take_its_place(cx: &mut TestAppContext) {
    let (mac, devbox) = machines(thread(5), None, cx);
    let (view, _events, cx) = open_with_events(&mac, 5, cx);
    let mut sending = thread(5);
    sending.unsent_text = Some("Then dep".into());
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("Then deploy it", cx))
    });
    change(
        &mac,
        vec![moving(sending, 1, "devbox", MoveState::Sending)],
        cx,
    );
    change(&mac, vec![went()], cx);
    let texts = |cx: &VisualTestContext| {
        devbox.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter_map(|request| match request {
                    Request::SetUnsentText { text, .. } => text,
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
    };
    assert!(texts(cx).is_empty());
    let mut there = moved_from(thread(20), 1, "mac", 5);
    there.unsent_text = Some("Then dep".into());
    change(&devbox, vec![there], cx);
    assert_eq!(texts(cx), ["Then deploy it"]);
}

/// Words that come after the thread was opened there show, or the next key would replace them.
/// What the user typed there meanwhile stays.
#[gpui::test]
fn words_that_come_later_show_in_the_open_thread(cx: &mut TestAppContext) {
    let mut there = moved_from(thread(20), 1, "mac", 5);
    there.unsent_text = Some("Then dep".into());
    let (_mac, devbox) = machines(went(), Some(there.clone()), cx);
    let (view, _events, cx) = open_with_events(&devbox, 20, cx);
    let typed = |cx: &VisualTestContext| {
        view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string())
    };
    there.unsent_text = Some("Then deploy it".into());
    change(&devbox, vec![there.clone()], cx);
    assert_eq!(typed(cx), "Then deploy it");

    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("Something else", cx))
    });
    there.unsent_text = Some("Then deploy it now".into());
    change(&devbox, vec![there], cx);
    assert_eq!(typed(cx), "Something else");
}

/// The copy that stayed takes nothing, so what would change it isn't offered: its queue only
/// shows, and its replies aren't forked.
#[gpui::test]
fn a_copy_offers_no_changes(cx: &mut TestAppContext) {
    let (mac, _devbox) = machines(thread(5), Some(moved_from(thread(20), 1, "mac", 5)), cx);
    let (view, _events, cx) = open_with_events(&mac, 5, cx);
    let conversation = view.read_with(cx, |view, _| view.thread.clone());
    conversation.update(cx, |thread, cx| {
        thread.set_queued_messages_for_test(
            vec![agentz_protocol::thread::QueuedMessage {
                id: 1,
                prompt: PromptPart::text("Then deploy"),
                message_id: None,
            }],
            false,
            cx,
        )
    });
    cx.run_until_parked();
    let offers = |cx: &mut VisualTestContext| {
        (
            cx.debug_bounds("ICON-Trash").is_some(),
            view.read_with(cx, |view, cx| view.can_fork(cx)),
        )
    };
    assert_eq!(offers(cx), (true, true));
    change(&mac, vec![went()], cx);
    assert_eq!(offers(cx), (false, false));
}
