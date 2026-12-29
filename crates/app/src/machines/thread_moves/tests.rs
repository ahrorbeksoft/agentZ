//! Tests of which of a moved thread's copies the lists show, and of moves left open.

use agentz_protocol::thread_move::{MoveCheck, MoveRequest, MoveState};
use gpui::{App, Entity, TestAppContext, VisualTestContext};
use projects::ThreadId;

use super::test_support::{
    MOVED, answer_moves, asked, change, install, machine, move_id, moved_from, moving, snapshot,
    thread,
};
use crate::machines::{MachineId, Machines, ThreadKey};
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
