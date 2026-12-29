//! Cloud Relay turned on by itself: a connected machine whose relay is off gets one enable
//! once the app is signed in, and once a connection; one turned off by the user, or already
//! on, gets none; a failed enable is tried again later.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use agentz_protocol::network::RelayStatus;
use agentz_protocol::{Request, Response};
use futures::AsyncReadExt as _;
use gpui::TestAppContext;
use http_client::{AsyncBody, FakeHttpClient, Response as HttpResponse};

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
    }
}

/// A connected machine whose relay is as `relay` says, ready to be linked unless
/// `fails_first` attempts fail first.
fn machine(
    id: MachineId,
    relay: RelayStatus,
    fails_first: usize,
    requests: &Requests,
    cx: &mut App,
) -> Entity<ServerClient> {
    let client = ServerClient::new_for_test(id, "machine".into(), cx);
    let requests = requests.clone();
    let failures = Cell::new(fails_first);
    client.update(cx, |client, cx| {
        client.set_online_for_test(cx);
        client.set_machine_id(Some("machine".into()));
        client.answer_for_test(move |request| {
            let Request::Network(request) = request else {
                return None;
            };
            requests.borrow_mut().push(request.clone());
            match request {
                NetworkRequest::Status => Some(Response::Network(NetworkResponse::Status(
                    relay_status(relay.clone()),
                ))),
                NetworkRequest::PrepareRelay { .. } if failures.get() > 0 => {
                    failures.set(failures.get() - 1);
                    // Unanswered, it fails as unconnected.
                    None
                }
                NetworkRequest::PrepareRelay { .. } => Some(Response::Network(
                    NetworkResponse::RelayPrepared(RelayPreparation::NeedsTunnel {
                        link: 1,
                        name: "devbox1".into(),
                        port: 7400,
                        apps: 3,
                    }),
                )),
                NetworkRequest::LinkRelay { tunnel: Ok(_), .. } => {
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
        .filter(|request| matches!(request, NetworkRequest::PrepareRelay { .. }))
        .cloned()
        .collect()
}

/// The account's Worker, giving a machine's tunnel to who asks with a session and says what the
/// machine takes of connected apps.
fn account_answering_tunnels() -> std::sync::Arc<dyn http_client::HttpClient> {
    FakeHttpClient::create(|request| async move {
        let has_session = request
            .headers()
            .get("Authorization")
            .is_some_and(|credential| credential == "Bearer session-of-alex");
        let is_ensure = request.uri().path().ends_with("/tunnels/ensure");
        let mut asked = Vec::new();
        request.into_body().read_to_end(&mut asked).await?;
        let says_apps = serde_json::from_slice::<serde_json::Value>(&asked)
            .is_ok_and(|asked| asked["apps"] == 3);
        let (status, body) = if has_session && is_ensure && says_apps {
            let tunnel = serde_json::json!({
                "hostname": grant().hostname,
                "tunnel_token": "tunnel",
                "relay_token": "azrelay_1",
                "account_id": "user-alex",
                "access_key": "key",
            });
            (200, tunnel.to_string())
        } else {
            (404, String::new())
        };
        Ok(HttpResponse::builder()
            .status(status)
            .body(AsyncBody::from(body))?)
    })
}

fn start(clients: Vec<Entity<ServerClient>>, cx: &mut TestAppContext) -> Entity<UserAccountStore> {
    cx.update(|cx| {
        crate::machines::init_for_test(clients, cx);
        init_with_client(AccountApi::new(account_answering_tunnels()), cx);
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
            NetworkRequest::PrepareRelay {
                account_username,
                automatic: true,
                ..
            },
        ] => assert_eq!(account_username, "alex"),
        sent => panic!("one automatic enable, not {sent:?}"),
    }
    // The app asked the account for the tunnel: the machine gets that, never the session,
    // which opens every machine of the account.
    let sent = serde_json::to_string(&*off.borrow()).expect("encodes");
    assert!(sent.contains("azrelay_1"), "{sent}");
    assert!(!sent.contains("session-of-alex"), "{sent}");
    assert!(enables(&turned_off).is_empty(), "turned off stays off");
    assert!(enables(&on).is_empty(), "one that's on keeps its link");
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
