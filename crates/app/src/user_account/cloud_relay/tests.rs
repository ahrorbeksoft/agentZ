//! Cloud Relay turned on by itself: a connected machine whose relay is off gets one enable
//! once the app is signed in, and once a connection; one turned off by the user, or already
//! on, gets none; a failed enable is tried again later.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use agentz_protocol::network::{DeviceId, RelayStatus};
use agentz_protocol::spaces::SpacesSnapshot;
use agentz_protocol::{Request, Response};
use gpui::TestAppContext;
use http_client::FakeHttpClient;

use super::*;
use crate::user_account::{AccountApi, init_with_client};

type Requests = Rc<RefCell<Vec<NetworkRequest>>>;

fn relay_status(relay: RelayStatus) -> NetworkStatus {
    NetworkStatus {
        relay,
        ..NetworkStatus::default()
    }
}

fn grant() -> RelayLinkGrant {
    RelayLinkGrant {
        machine_id: "machine".into(),
        name: "devbox1".into(),
        hostname: "t-0123456789ab.1lc.uz".into(),
        device: DeviceId("relay".into()),
        token: "token".into(),
    }
}

/// A connected machine whose relay is as `relay` says, answering enables with a grant
/// unless `fails_first` of them fail first.
fn machine(
    id: MachineId,
    relay: RelayStatus,
    fails_first: usize,
    requests: &Requests,
    cx: &mut App,
) -> Entity<ServerClient> {
    let client = ServerClient::new_for_test(id, "machine".into(), SpacesSnapshot::default(), cx);
    let requests = requests.clone();
    let failures = Cell::new(fails_first);
    client.update(cx, |client, cx| {
        client.set_online_for_test(cx);
        client.answer_for_test(move |request| {
            let Request::Network(request) = request else {
                return None;
            };
            requests.borrow_mut().push(request.clone());
            match request {
                NetworkRequest::Status => Some(Response::Network(NetworkResponse::Status(
                    relay_status(relay.clone()),
                ))),
                NetworkRequest::EnableRelay { .. } if failures.get() > 0 => {
                    failures.set(failures.get() - 1);
                    // Unanswered, it fails as unconnected.
                    None
                }
                NetworkRequest::EnableRelay { .. } => {
                    Some(Response::Network(NetworkResponse::RelayLinked(grant())))
                }
                _ => Some(Response::Ok),
            }
        });
    });
    client
}

fn enables(requests: &Requests) -> Vec<NetworkRequest> {
    requests
        .borrow()
        .iter()
        .filter(|request| matches!(request, NetworkRequest::EnableRelay { .. }))
        .cloned()
        .collect()
}

fn start(clients: Vec<Entity<ServerClient>>, cx: &mut TestAppContext) -> Entity<UserAccountStore> {
    cx.update(|cx| {
        crate::machines::init_for_test(clients, cx);
        init_with_client(AccountApi::new(FakeHttpClient::with_404_response()), cx);
        init(cx);
        UserAccountStore::try_global(cx).expect("the account store")
    })
}

#[gpui::test]
fn signed_in_machines_with_the_relay_off_get_it_turned_on(cx: &mut TestAppContext) {
    let (off, turned_off, on): (Requests, Requests, Requests) = Default::default();
    let clients = cx.update(|cx| {
        crate::init_for_test(cx);
        vec![
            machine(MachineId::Local, RelayStatus::default(), 0, &off, cx),
            machine(
                MachineId::Remote(1),
                RelayStatus {
                    turned_off_by_user: true,
                    ..RelayStatus::default()
                },
                0,
                &turned_off,
                cx,
            ),
            machine(
                MachineId::Remote(2),
                RelayStatus {
                    enabled: true,
                    state: RelayState::Connected,
                    account: Some("alex".into()),
                    hostname: Some("t-0123456789ab.1lc.uz".into()),
                    ..RelayStatus::default()
                },
                0,
                &on,
                cx,
            ),
        ]
    });
    let account = start(clients.clone(), cx);
    cx.run_until_parked();
    // Signed out, nothing is asked.
    assert!(off.borrow().is_empty());

    account.update(cx, |account, cx| account.sign_in_for_test("alex", cx));
    cx.run_until_parked();
    match enables(&off).as_slice() {
        [
            NetworkRequest::EnableRelay {
                account_username,
                session_token,
                automatic: true,
                ..
            },
        ] => {
            assert_eq!(account_username, "alex");
            assert_eq!(session_token, "session-of-alex");
        }
        sent => panic!("one automatic enable, not {sent:?}"),
    }
    assert!(enables(&turned_off).is_empty(), "turned off stays off");
    assert!(enables(&on).is_empty(), "one that's on keeps its token");
    assert_eq!(turned_off.borrow().as_slice(), [NetworkRequest::Status]);

    // Once a connection: the machine changing again sends no other enable.
    for client in &clients {
        client.update(cx, |_, cx| cx.notify());
    }
    cx.run_until_parked();
    assert_eq!(enables(&off).len(), 1);

    // Signed in again (as after signing out), it's looked at again.
    account.update(cx, |account, cx| account.sign_out(cx));
    cx.run_until_parked();
    account.update(cx, |account, cx| account.sign_in_for_test("alex", cx));
    cx.run_until_parked();
    assert_eq!(enables(&off).len(), 2);
    assert!(enables(&turned_off).is_empty());
}

#[gpui::test]
fn a_failed_enable_is_tried_again_later(cx: &mut TestAppContext) {
    let requests = Requests::default();
    let clients = cx.update(|cx| {
        crate::init_for_test(cx);
        vec![machine(
            MachineId::Local,
            RelayStatus::default(),
            2,
            &requests,
            cx,
        )]
    });
    let account = start(clients, cx);
    account.update(cx, |account, cx| account.sign_in_for_test("alex", cx));
    cx.run_until_parked();
    assert_eq!(enables(&requests).len(), 1);

    cx.executor().advance_clock(FIRST_RETRY_DELAY);
    cx.run_until_parked();
    assert_eq!(enables(&requests).len(), 2);

    // The wait doubles; the third try works, and it stops there.
    cx.executor().advance_clock(FIRST_RETRY_DELAY);
    cx.run_until_parked();
    assert_eq!(enables(&requests).len(), 2);
    cx.executor().advance_clock(FIRST_RETRY_DELAY);
    cx.run_until_parked();
    assert_eq!(enables(&requests).len(), 3);
    cx.executor().advance_clock(MAX_RETRY_DELAY);
    cx.run_until_parked();
    assert_eq!(enables(&requests).len(), 3);
}
