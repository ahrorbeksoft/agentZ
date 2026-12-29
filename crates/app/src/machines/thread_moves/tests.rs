//! Tests of which of a moved thread's copies the lists show, and of moves left open.

use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::accounts::AccountChoice;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread_move::{MoveCheck, MoveRequest, MoveState};
use gpui::{App, Entity, TestAppContext, VisualTestContext};
use projects::ThreadId;

use super::test_support::{
    MOVED, answer_moves, asked, change, install, machine, move_id, moved_from, moving, snapshot,
    thread,
};
use super::{Destination, NewMove};
use crate::machines::{MachineId, Machines, MachinesEvent, ThreadKey};
use crate::server_client::{MachineStatus, ServerClient};

const DEVBOX: MachineId = MachineId::Remote(1);
const VPS: MachineId = MachineId::Remote(2);

fn key(machine: MachineId, thread: u64) -> ThreadKey {
    ThreadKey {
        machine,
        thread: ThreadId(thread),
    }
}

fn gone(number: u8, to: &str, as_thread: u64) -> projects::Thread {
    moving(
        thread(5),
        number,
        to,
        MoveState::Moved {
            thread_id: ThreadId(as_thread),
        },
    )
}

/// The threads the list has and those Archived has.
fn listed(cx: &App) -> (Vec<ThreadKey>, Vec<ThreadKey>) {
    let machines = Machines::global(cx).read(cx);
    let keys = |threads: Vec<(MachineId, projects::Thread)>| {
        threads
            .into_iter()
            .map(|(machine, thread)| ThreadKey {
                machine,
                thread: thread.id,
            })
            .collect()
    };
    (
        keys(machines.active_threads(cx)),
        keys(machines.archived_threads(cx)),
    )
}

/// A thread that moved is one card, wherever its new machine is, and the copy left behind is
/// listed only when it's all there is.
#[gpui::test]
fn a_moved_thread_is_one_card(cx: &mut TestAppContext) {
    let (mac, devbox) = cx.update(|cx| {
        crate::init_for_test(cx);
        let mac = machine(
            MachineId::Local,
            "mac",
            snapshot("/mac/shop", vec![gone(1, "devbox", 20)]),
            cx,
        );
        let devbox = machine(
            DEVBOX,
            "devbox",
            snapshot("/srv/shop", vec![moved_from(thread(20), 1, "mac", 5)]),
            cx,
        );
        crate::machines::init_for_test(vec![mac.clone(), devbox.clone()], cx);
        (mac, devbox)
    });
    let cx = cx.add_empty_window();
    let list = |cx: &mut VisualTestContext| cx.update(|_, cx| listed(cx));
    let there = key(DEVBOX, 20);
    let here = key(MachineId::Local, 5);
    assert_eq!(list(cx), (vec![there], vec![]));

    // Offline, the app still lists that machine's threads.
    let offline = |client: &Entity<ServerClient>, cx: &mut VisualTestContext| {
        client.update(cx, |client, cx| {
            client.set_status_for_test(MachineStatus::Reconnecting("no route".into()), cx)
        });
        cx.run_until_parked();
    };
    offline(&devbox, cx);
    assert_eq!(list(cx), (vec![there], vec![]));

    // There already, and its old machine hasn't heard so: the one that opens is the one there.
    let confirming = MoveState::Confirming {
        changed: Vec::new(),
    };
    change(&mac, vec![moving(thread(5), 1, "devbox", confirming)], cx);
    assert_eq!(list(cx), (vec![there], vec![]));
    change(&mac, vec![gone(1, "devbox", 20)], cx);

    // Archived there, it's archived, and only once.
    devbox.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
    let mut archived = moved_from(thread(20), 1, "mac", 5);
    archived.archived_at = Some(std::time::SystemTime::UNIX_EPOCH);
    change(&devbox, vec![archived], cx);
    assert_eq!(list(cx), (vec![], vec![there]));

    // Deleted there, the copy is what's left, to read or delete.
    change(&devbox, vec![], cx);
    assert_eq!(list(cx), (vec![], vec![here]));

    // Not connected, it may still be there.
    offline(&devbox, cx);
    assert_eq!(list(cx), (vec![here], vec![]));

    // It went on to a third machine, and the second is a copy too.
    let vps = cx.update(|_, cx| {
        machine(
            VPS,
            "vps",
            snapshot(
                "/vps/shop",
                vec![moved_from(
                    moved_from(thread(30), 1, "mac", 5),
                    2,
                    "devbox",
                    20,
                )],
            ),
            cx,
        )
    });
    cx.update(|_, cx| {
        Machines::global(cx).update(cx, |machines, cx| {
            machines.set_clients_for_test(vec![mac.clone(), devbox.clone(), vps], cx)
        })
    });
    devbox.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
    let mut second = gone(2, "vps", 30);
    second.id = ThreadId(20);
    change(&devbox, vec![moved_from(second, 1, "mac", 5)], cx);
    assert_eq!(list(cx), (vec![key(VPS, 30)], vec![]));

    // An app that doesn't have that machine shows the copy as a thread.
    cx.update(|_, cx| {
        Machines::global(cx).update(cx, |machines, cx| {
            machines.set_clients_for_test(vec![mac], cx)
        })
    });
    assert_eq!(list(cx), (vec![here], vec![]));
}

/// A machine that's still connecting as the app starts may have the thread: its copy here
/// doesn't flash by.
#[gpui::test]
fn a_copy_waits_for_a_machine_thats_connecting(cx: &mut TestAppContext) {
    let devbox = cx.update(|cx| {
        crate::init_for_test(cx);
        let mac = machine(
            MachineId::Local,
            "mac",
            snapshot("/mac/shop", vec![gone(1, "devbox", 20)]),
            cx,
        );
        let devbox = ServerClient::new_for_test(DEVBOX, "devbox".into(), cx);
        devbox.update(cx, |client, _| {
            client.set_machine_id(Some("devbox-id".into()))
        });
        crate::machines::init_for_test(vec![mac, devbox.clone()], cx);
        devbox
    });
    let here = key(MachineId::Local, 5);
    cx.update(|cx| {
        assert_eq!(listed(cx), (vec![], vec![]));
        devbox.update(cx, |client, cx| {
            client.set_status_for_test(MachineStatus::Reconnecting("no route".into()), cx)
        });
        assert_eq!(listed(cx), (vec![here], vec![]));
    });
}

/// A thread that waits for the other machine's answer is asked about by any app that has both,
/// once, and only while both are connected.
#[gpui::test]
fn an_open_move_is_settled_once_both_machines_are_here(cx: &mut TestAppContext) {
    let (mac, devbox) = cx.update(|cx| {
        crate::init_for_test(cx);
        let waiting = moving(
            thread(5),
            1,
            "devbox",
            MoveState::Confirming {
                changed: vec!["src/a.rs".into()],
            },
        );
        let mac = machine(
            MachineId::Local,
            "mac",
            snapshot("/mac/shop", vec![waiting]),
            cx,
        );
        let devbox = machine(DEVBOX, "devbox", snapshot("/srv/shop", vec![]), cx);
        install(&devbox, "mock", "Mock", cx);
        devbox.update(cx, |client, cx| {
            client.set_status_for_test(MachineStatus::Reconnecting("no route".into()), cx)
        });
        crate::machines::init_for_test(vec![mac.clone(), devbox.clone()], cx);
        (mac, devbox)
    });
    let cx = cx.add_empty_window();
    for client in [&mac, &devbox] {
        answer_moves(client, MoveCheck::default(), |_| false, cx);
    }
    mac.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(asked(&devbox, cx).is_empty());

    devbox.update(cx, |client, cx| client.set_session_loaded_for_test(cx));
    cx.run_until_parked();
    assert_eq!(
        asked(&devbox, cx)[0],
        MoveRequest::Import {
            id: move_id(1),
            changed: vec!["src/a.rs".into()]
        }
    );
    assert_eq!(
        asked(&mac, cx)[0],
        MoveRequest::Finish {
            id: move_id(1),
            thread_id: MOVED
        }
    );
}

fn storefront_to_devbox(destination: Destination) -> NewMove {
    NewMove {
        key: key(MachineId::Local, 5),
        to: DEVBOX,
        destination,
        agent_id: AgentId::new("mock"),
        account: AccountChoice::Default,
        same_login: false,
        card: None,
    }
}

fn clone_there() -> Destination {
    Destination::Clone {
        url: "git@github.com:sam/storefront.git".into(),
        name: "storefront".into(),
        path: "~/projects/storefront".into(),
    }
}

/// While its project is cloned the thread's machine knows nothing of the move: the thread can be
/// put away, and then it doesn't go. Nor can an agent's card start another one.
#[gpui::test]
fn a_thread_put_away_while_its_project_is_cloned_stays(cx: &mut TestAppContext) {
    let (mac, devbox) = cx.update(|cx| {
        crate::init_for_test(cx);
        let mac = machine(
            MachineId::Local,
            "mac",
            snapshot("/mac/shop", vec![thread(5)]),
            cx,
        );
        let devbox = machine(DEVBOX, "devbox", snapshot("/srv/shop", vec![]), cx);
        crate::machines::init_for_test(vec![mac.clone(), devbox.clone()], cx);
        (mac, devbox)
    });
    let cx = cx.add_empty_window();
    answer_moves(&mac, MoveCheck::default(), |_| false, cx);
    // The clone goes on.
    devbox.update(cx, |client, _| client.hold_unanswered_for_test());
    let machines = cx.update(|_, cx| Machines::global(cx));
    let here = key(MachineId::Local, 5);
    machines.update(cx, |machines, cx| {
        machines.move_thread(storefront_to_devbox(clone_there()), cx)
    });
    cx.run_until_parked();
    let is_running =
        |cx: &VisualTestContext| machines.read_with(cx, |it, _| it.running_move(here).is_some());
    assert!(is_running(cx));

    let accepted = machines.update(cx, |machines, cx| {
        machines.accept_move(storefront_to_devbox(clone_there()), 7, cx)
    });
    let accepted = cx.foreground_executor().block_test(accepted);
    assert!(accepted.is_err());
    let asks = asked(&mac, cx);
    assert!(
        !asks
            .iter()
            .any(|request| matches!(request, MoveRequest::Accept { .. })),
        "{asks:?}"
    );

    let mut archived = thread(5);
    archived.archived_at = Some(std::time::SystemTime::UNIX_EPOCH);
    change(&mac, vec![archived], cx);
    assert!(!is_running(cx));
    let failed = machines.read_with(cx, |machines, _| machines.failed_move(here).cloned());
    assert_eq!(failed, None);
}

/// The answer to this app's own move that was lost still opens the thread there once it's known;
/// that of another app's doesn't.
#[gpui::test]
fn a_move_settled_later_opens_the_thread_there(cx: &mut TestAppContext) {
    let (mac, devbox) = cx.update(|cx| {
        crate::init_for_test(cx);
        let mac = machine(
            MachineId::Local,
            "mac",
            snapshot("/mac/shop", vec![thread(5)]),
            cx,
        );
        let devbox = machine(DEVBOX, "devbox", snapshot("/srv/shop", vec![]), cx);
        crate::machines::init_for_test(vec![mac.clone(), devbox.clone()], cx);
        (mac, devbox)
    });
    let cx = cx.add_empty_window();
    let machines = cx.update(|_, cx| Machines::global(cx));
    let opened = Rc::new(RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&machines, move |_, event, _| {
            if let MachinesEvent::ThreadMoved { to, .. } = event {
                opened.borrow_mut().push(*to);
            }
        })
        .detach();
    });
    answer_moves(&mac, MoveCheck::default(), |_| false, cx);
    let is_lost = |request: &MoveRequest| matches!(request, MoveRequest::Import { .. });
    answer_moves(&devbox, MoveCheck::default(), is_lost, cx);
    devbox.update(cx, |client, _| client.fail_unanswered_for_test());
    machines.update(cx, |machines, cx| {
        machines.move_thread(
            storefront_to_devbox(Destination::Project(projects::ProjectId(1))),
            cx,
        )
    });
    cx.run_until_parked();
    let id = asked(&mac, cx)
        .into_iter()
        .find_map(|request| match request {
            MoveRequest::Pack { id, .. } => Some(id),
            _ => None,
        })
        .expect("it's packed");
    let mut waiting = moving(
        thread(5),
        1,
        "devbox",
        MoveState::Confirming {
            changed: Vec::new(),
        },
    );
    if let Some(moving) = &mut waiting.moving_to {
        moving.id = id.clone();
    }
    change(&mac, vec![waiting], cx);
    assert!(opened.borrow().is_empty());

    answer_moves(&devbox, MoveCheck::default(), |_| false, cx);
    cx.executor().advance_clock(super::ASK_AGAIN);
    let mut came = moved_from(thread(MOVED.0), 1, "mac", 5);
    came.moves[0].id = id;
    change(&devbox, vec![came], cx);
    assert_eq!(*opened.borrow(), [key(DEVBOX, MOVED.0)]);
}
