//! Cloud Relay's access from the browser's and app's side: a connection over the relay is let
//! in with the account's credential and renews it while the session lasts, and linking a
//! machine publishes no token anywhere.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use agentz_client::routes::{Route, RouteKind};
use agentz_protocol::network::{NetworkHello, NetworkRequest, RelayLinkGrant};
use agentz_protocol::spaces::SpacesSnapshot;
use agentz_protocol::{Request, Response};
use gpui::{Entity, TestAppContext};
use http_client::{AsyncBody, FakeHttpClient, StatusCode};

use super::renew;
use crate::machines::MachineId;
use crate::server_client::ServerClient;
use crate::user_account::{AccountApi, UserAccountStore, init_with_client};

const HOSTNAME: &str = "t-0123456789ab.1lc.uz";
const REUSED: &str = "t-reused.1lc.uz";

/// The account's Worker, as far as access goes: it signs a new credential for each ask from
/// the signed-in session, until the session ends.
struct Worker {
    asked: Arc<AtomicUsize>,
    ended: Arc<AtomicBool>,
    hostnames: Arc<Mutex<Vec<String>>>,
}

fn start(cx: &mut TestAppContext) -> (Worker, Entity<UserAccountStore>) {
    let worker = Worker {
        asked: Arc::default(),
        ended: Arc::default(),
        hostnames: Arc::default(),
    };
    let http = FakeHttpClient::create({
        let (asked, ended, hostnames) = (
            worker.asked.clone(),
            worker.ended.clone(),
            worker.hostnames.clone(),
        );
        move |request| {
            let (asked, ended, hostnames) = (asked.clone(), ended.clone(), hostnames.clone());
            async move {
                use futures::AsyncReadExt as _;
                let bearer = request
                    .headers()
                    .get("Authorization")
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or_default()
                    .to_string();
                let path = request.uri().path().to_string();
                let mut body = Vec::new();
                request.into_body().read_to_end(&mut body).await?;
                let (status, payload) = if path != "/api/relay/access" {
                    (StatusCode::NOT_FOUND, serde_json::json!({ "error": "no" }))
                } else if ended.load(Ordering::SeqCst) || bearer != "Bearer session-of-alex" {
                    (
                        StatusCode::UNAUTHORIZED,
                        serde_json::json!({ "error": "Session expired." }),
                    )
                } else {
                    let asked = asked.fetch_add(1, Ordering::SeqCst) + 1;
                    let json: serde_json::Value = serde_json::from_slice(&body)?;
                    hostnames
                        .lock()
                        .map_err(|_| anyhow::anyhow!("poisoned"))?
                        .push(json["hostname"].as_str().unwrap_or_default().to_string());
                    (
                        StatusCode::OK,
                        serde_json::json!({
                            "credential": format!("credential-{asked}"),
                            "machine_id": "machine",
                            "hostname": HOSTNAME,
                            "expires_at": chrono::Utc::now().timestamp() + 300,
                        }),
                    )
                };
                Ok(http_client::Response::builder()
                    .status(status)
                    .body(AsyncBody::from(serde_json::to_vec(&payload)?))?)
            }
        }
    });
    let account = cx.update(|cx| {
        crate::init_for_test(cx);
        init_with_client(AccountApi::with_base_url(http, "https://agent.1lc.uz"), cx);
        UserAccountStore::try_global(cx).expect("the account store")
    });
    (worker, account)
}

/// A connected machine that notes each renewal it's sent.
fn machine(renewals: &Arc<Mutex<Vec<String>>>, cx: &mut TestAppContext) -> Entity<ServerClient> {
    let renewals = renewals.clone();
    cx.update(|cx| {
        let client = ServerClient::new_for_test(
            MachineId::Remote(1),
            "devbox1".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.answer_for_test(move |request| match request {
                Request::Network(NetworkRequest::RenewAccess(credential)) => {
                    renewals.lock().ok()?.push(credential.clone());
                    Some(Response::Ok)
                }
                _ => None,
            });
        });
        client
    })
}

fn relay_route(hostname: &str) -> Route {
    Route::new(
        RouteKind::Relay,
        format!("wss://{hostname}/connect"),
        hostname.to_string(),
    )
}

async fn renew_now(client: &Entity<ServerClient>, cx: &mut TestAppContext) -> anyhow::Result<()> {
    let this = client.downgrade();
    let route = relay_route(HOSTNAME);
    cx.spawn(async move |mut cx| renew(&this, &route, &mut cx).await)
        .await
}

#[gpui::test]
async fn a_relay_connection_renews_its_access_while_the_session_lasts(cx: &mut TestAppContext) {
    let (worker, account) = start(cx);
    let renewals = Arc::new(Mutex::new(Vec::new()));
    let client = machine(&renewals, cx);

    // Signed out, there's no access to renew, and nothing is sent.
    assert!(renew_now(&client, cx).await.is_err());
    assert!(renewals.lock().expect("renewals").is_empty());

    account.update(cx, |account, cx| account.sign_in_for_test("alex", cx));
    renew_now(&client, cx).await.expect("renewing");
    renew_now(&client, cx).await.expect("renewing again");
    // Each renewal is a new credential, so it reaches further than the last.
    assert_eq!(
        *renewals.lock().expect("renewals"),
        ["credential-1", "credential-2"]
    );
    assert_eq!(
        *worker.hostnames.lock().expect("hostnames"),
        [HOSTNAME, HOSTNAME],
        "asked for by the relay's hostname"
    );

    // Once the session is ended elsewhere, the account signs nothing more, and the connection
    // is left to close as its last credential expires.
    worker.ended.store(true, Ordering::SeqCst);
    assert!(renew_now(&client, cx).await.is_err());
    assert_eq!(renewals.lock().expect("renewals").len(), 2);
}

#[gpui::test]
async fn a_new_connection_reuses_a_fresh_credential(cx: &mut TestAppContext) {
    let (worker, account) = start(cx);
    account.update(cx, |account, cx| account.sign_in_for_test("alex", cx));
    let renewals = Arc::new(Mutex::new(Vec::new()));
    let client = machine(&renewals, cx);
    let plan = cx.update(|cx| {
        let mut plan = client.read(cx).connection_plan();
        plan.routes = vec![relay_route(REUSED)];
        plan.with_relay_access(cx)
    });
    // Its own machine: credentials are kept for the whole app, the other tests' among them.
    let route = relay_route(REUSED);
    let hello = plan.websocket_hello(&route, None).await.expect("a hello");
    assert!(matches!(hello, NetworkHello::AccountAccess(_)));
    // Checking the route again (every half a minute) doesn't ask the account each time.
    let again = plan.websocket_hello(&route, None).await.expect("a hello");
    assert_eq!(hello, again);
    assert_eq!(worker.asked.load(Ordering::SeqCst), 1);

    // No token of the device's goes over the relay, even one it holds.
    let with_token = plan
        .websocket_hello(&route, Some("device-token".into()))
        .await
        .expect("a hello");
    assert!(matches!(with_token, NetworkHello::AccountAccess(_)));
}

#[gpui::test]
fn linking_a_machine_publishes_its_route_and_no_token(cx: &mut TestAppContext) {
    let (_, account) = start(cx);
    account.update(cx, |account, cx| {
        account.sign_in_for_test("alex", cx);
        account.publish_relay_machine(
            RelayLinkGrant {
                machine_id: "machine".into(),
                name: "devbox1".into(),
                hostname: HOSTNAME.into(),
            },
            cx,
        );
    });
    cx.run_until_parked();
    account.read_with(cx, |account, _| {
        let vault = account.last_remote_vault_for_test().expect("a vault");
        let machines = vault.machines.as_ref().expect("machines");
        let profile = machines
            .profiles
            .iter()
            .find(|profile| profile.machine_id.as_deref() == Some("machine"))
            .expect("the machine's profile");
        assert_eq!(profile.addresses, [HOSTNAME]);
        assert!(
            machines.desktop_tokens.is_empty(),
            "no device token goes up with a relay"
        );
    });
}
