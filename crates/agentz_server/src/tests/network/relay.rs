//! Cloud Relay: linking again for the same account answers as it did (two apps at once
//! included), turning it off keeps apps from turning it on by themselves, an automatic
//! enable leaves another account's link alone, a failed link is shown, and the machine keeps
//! its tunnel up with a relay credential of its own, never the session that linked it, which
//! a link made before relay credentials swaps once. A loopback fake stands for
//! `agent.1lc.uz`'s relay API and a script for `cloudflared` ([`fake`]). Devices getting in
//! with the account's access are `account_access.rs`'s.

use agentz_protocol::network::{RelayLinkGrant, RelayPreparation, RelayState};
use std::sync::atomic::Ordering;

use super::*;

pub(super) mod fake;

use fake::{FakeRelay, HOSTNAME, fake_cloudflared};

/// A server listening on 127.0.0.1 that runs the fake `cloudflared`, with a client.
pub(super) async fn relay_server() -> Option<(TestServer, TestClient, tempfile::TempDir)> {
    let server = TestServer::start()?;
    relay_server_from(server).await
}

/// `server`, listening for browsers and running the fake `cloudflared`, with a client.
async fn relay_server_from(
    server: TestServer,
) -> Option<(TestServer, TestClient, tempfile::TempDir)> {
    let mut client = server.connect().await;
    listen(&server, &mut client, BROWSERS).await;
    let scripts = tempfile::tempdir().expect("a folder for the fake");
    let cloudflared = fake_cloudflared(scripts.path());
    server
        .handle
        .on_server(move |server| {
            server
                .network_for_test()
                .use_cloudflared_for_test(cloudflared)
        })
        .await;
    Some((server, client, scripts))
}

/// An app signed in to `account` turning the relay on, by itself with `automatic`.
pub(super) struct Enable {
    base_url: String,
    account: String,
    automatic: bool,
}

pub(super) fn enable(relay: &FakeRelay, account: &str, automatic: bool) -> Enable {
    Enable {
        base_url: relay.url.clone(),
        account: account.into(),
        automatic,
    }
}

impl Enable {
    fn prepare(&self) -> NetworkRequest {
        NetworkRequest::PrepareRelay {
            base_url: self.base_url.clone(),
            account_username: self.account.clone(),
            automatic: self.automatic,
        }
    }

    /// Goes on as the app does: asks the account for the tunnel with its own session, and
    /// brings the machine what it answers.
    async fn go_on(
        &self,
        client: &mut TestClient,
        prepared: Result<Response, ErrorResponse>,
    ) -> Result<RelayLinkGrant, String> {
        let (link, name, port, apps) = match prepared.map_err(|error| error.message)? {
            Response::Network(NetworkResponse::RelayPrepared(prepared)) => match prepared {
                RelayPreparation::Linked(grant) => return Ok(grant),
                RelayPreparation::NeedsTunnel {
                    link,
                    name,
                    port,
                    apps,
                } => (link, name, port, apps),
            },
            response => panic!("unexpected response: {response:?}"),
        };
        let machine_id = client.welcome.machine.id.clone();
        let session = format!("session-of-{}", self.account);
        let tunnel = crate::network::tunnel_for_an_app(
            &self.base_url,
            &session,
            &machine_id,
            &name,
            port,
            apps,
        )
        .await;
        let request = Request::Network(NetworkRequest::LinkRelay { link, tunnel });
        match client.request(request).await {
            Ok(Response::Network(NetworkResponse::RelayLinked(grant))) => Ok(grant),
            Ok(response) => panic!("unexpected response: {response:?}"),
            Err(error) => Err(error.message),
        }
    }
}

async fn link(client: &mut TestClient, enable: Enable) -> Result<RelayLinkGrant, String> {
    let prepared = client.request(Request::Network(enable.prepare())).await;
    enable.go_on(client, prepared).await
}

pub(super) async fn linked(client: &mut TestClient, enable: Enable) -> RelayLinkGrant {
    link(client, enable).await.expect("linked")
}

async fn refused(client: &mut TestClient, enable: Enable) -> String {
    link(client, enable).await.expect_err("refused")
}

fn relay_json(server: &TestServer) -> serde_json::Value {
    serde_json::from_slice(
        &std::fs::read(server.data_dir.path().join("network/relay.json")).expect("relay.json"),
    )
    .expect("it parses")
}

/// Waits until the status says what `done` looks for.
async fn status_until(
    client: &mut TestClient,
    done: impl Fn(&NetworkStatus) -> bool,
) -> NetworkStatus {
    tokio::time::timeout(TIMEOUT, async {
        loop {
            let shown = status(client).await;
            if done(&shown) {
                return shown;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the status in time")
}

/// Each link replaces the machine's relay credential, so an enable where the relay is
/// already on for the same account answers as it did, and two apps enabling it at once (the
/// Mac app and a browser) are taken one at a time. No device token is made for it.
#[tokio::test(flavor = "multi_thread")]
async fn enabling_again_for_the_same_account_keeps_the_link() {
    let Some((server, mut client, _scripts)) = relay_server().await else {
        return;
    };
    let relay = FakeRelay::start().await;
    let mut browser = server.connect().await;

    let by_app = enable(&relay, "alex", true);
    let from_app = send(&mut client, by_app.prepare()).await;
    let prepared = response(&mut client, from_app).await;
    // The browser's waits for the app's link, and is answered with it.
    let by_browser = enable(&relay, "alex", true);
    let from_browser = send(&mut browser, by_browser.prepare()).await;
    let from_browser = async {
        let prepared = response(&mut browser, from_browser).await;
        by_browser.go_on(&mut browser, prepared).await
    };
    let (from_app, from_browser) = tokio::join!(by_app.go_on(&mut client, prepared), from_browser);
    let grants = [
        from_app.expect("linked"),
        from_browser.expect("linked already"),
    ];
    assert_eq!(grants[0], grants[1]);
    assert_eq!(grants[0].hostname, HOSTNAME);
    assert_eq!(grants[0].machine_id, client.welcome.machine.id);
    assert_eq!(relay.ensures(), 1, "linked once");

    // Later, by the switch as much as by an app, it's the same grant still.
    assert_eq!(
        linked(&mut client, enable(&relay, "alex", false)).await,
        grants[0]
    );
    assert_eq!(relay.ensures(), 1);
    let shown = status(&mut client).await;
    assert!(shown.relay.enabled);
    assert_ne!(shown.relay.state, RelayState::Off);
    assert_eq!(shown.relay.account.as_deref(), Some("alex"));
    assert!(
        shown.devices.is_empty(),
        "no device token for the relay: {:?}",
        shown.devices
    );

    // An app signed in to another account leaves it alone; the switch links it anew.
    let message = refused(&mut client, enable(&relay, "sam", true)).await;
    assert!(message.contains("@alex"), "{message}");
    linked(&mut client, enable(&relay, "sam", false)).await;
    assert_eq!(relay.links(), 2);
    let shown = status(&mut client).await;
    assert_eq!(shown.relay.account.as_deref(), Some("sam"));
}

/// The session an app links with isn't the machine's to know: it keeps only the relay
/// credential the link gave, and beats, and provisions its tunnel again once it was
/// reclaimed, with it.
#[tokio::test(flavor = "multi_thread")]
async fn the_machine_keeps_its_tunnel_up_with_its_own_credential() {
    let Some((server, mut client, _scripts)) = relay_server().await else {
        return;
    };
    let relay = FakeRelay::start().await;
    linked(&mut client, enable(&relay, "alex", false)).await;
    let relay_token = relay.relay_token().expect("a relay credential");

    let kept = relay_json(&server);
    assert_eq!(kept["relay_token"], relay_token.as_str());
    assert_eq!(kept["account_id"], fake::ACCOUNT_ID);
    assert_eq!(kept["access_key"], relay.signer.public_key().as_str());
    let text = kept.to_string();
    assert!(!text.contains("session-of-alex"), "no session kept: {text}");
    assert!(kept.get("session_token").is_none(), "{text}");

    // What was prepared once links once.
    let again = NetworkRequest::LinkRelay {
        link: 1,
        tunnel: Err("late".into()),
    };
    let late = client.request(Request::Network(again)).await;
    let late = late.expect_err("linked already").message;
    assert!(late.contains("took too long"), "{late}");
    assert!(status(&mut client).await.relay.enabled);

    for beat in relay.heartbeats(2).await {
        assert_eq!(beat.credential, relay_token, "{}", beat.line);
    }

    // Reclaimed while away: it provisions again with its credential, not a session.
    relay.heartbeat_status.store(410, Ordering::SeqCst);
    let ensures = relay.ensures();
    tokio::time::timeout(TIMEOUT, async {
        while relay.ensures() == ensures {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("provisioned again");
    relay.heartbeat_status.store(0, Ordering::SeqCst);
    let ensure = relay
        .seen()
        .into_iter()
        .rfind(|seen| seen.line.contains("/ensure"))
        .expect("an ensure");
    assert_eq!(ensure.credential, relay_token);
    assert_eq!(relay.links(), 1, "never linked again");
    for seen in relay.seen().iter().skip(1) {
        assert!(
            seen.credential.starts_with("azrelay_"),
            "after linking, only its own credential: {seen:?}"
        );
    }
}

/// The Worker no longer knowing its credential (unlinked elsewhere) leaves it unlinked, so a
/// signed-in app links it again by itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_removed_link_is_unlinked_for_apps_to_link_again() {
    let Some((_server, mut client, _scripts)) = relay_server().await else {
        return;
    };
    let relay = FakeRelay::start().await;
    linked(&mut client, enable(&relay, "alex", true)).await;
    relay.heartbeat_status.store(401, Ordering::SeqCst);
    let shown = status_until(&mut client, |shown| !shown.relay.enabled).await;
    assert_eq!(shown.relay.state, RelayState::Off);
    assert!(!shown.relay.turned_off_by_user);
    assert!(
        shown
            .relay
            .error
            .as_deref()
            .is_some_and(|error| error.contains("removed")),
        "{:?}",
        shown.relay
    );

    relay.heartbeat_status.store(0, Ordering::SeqCst);
    linked(&mut client, enable(&relay, "alex", true)).await;
    assert_eq!(relay.links(), 2);
}

/// A machine linked before relay credentials kept the linking session and made a device
/// token every device of the account held. Its server swaps the session for a credential of
/// its own as it starts, without anyone linking it again, and revokes that token.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_made_before_relay_credentials_upgrades_by_itself() {
    let relay = FakeRelay::start().await;
    let data_dir = tempfile::tempdir().expect("a data directory");
    let network_dir = data_dir.path().join("network");
    std::fs::create_dir_all(&network_dir).expect("network folder");
    let legacy_token = "legacy-relay-device-token";
    let legacy_device = serde_json::json!([{
        "id": "0123456789abcdef",
        "name": "Cloud Relay (@alex)",
        "kind": "App",
        "token_hash": crate::network::hex(&<sha2::Sha256 as sha2::Digest>::digest(legacy_token.as_bytes())),
        "paired_at": 1,
        "last_seen": crate::network::now_for_test(),
    }]);
    std::fs::write(network_dir.join("devices.json"), legacy_device.to_string())
        .expect("devices.json");
    let legacy = serde_json::json!({
        "enabled": true,
        "base_url": relay.url,
        "session_token": "session-of-alex",
        "account_username": "alex",
        "hostname": HOSTNAME,
        "device_id": "0123456789abcdef",
        "device_token": legacy_token,
        "turned_off_by_user": false,
    });
    std::fs::write(network_dir.join("relay.json"), legacy.to_string()).expect("relay.json");

    let Some(server) = TestServer::start_with(data_dir, tempfile::tempdir().expect("project"))
    else {
        return;
    };
    let Some((server, mut client, _scripts)) = relay_server_from(server).await else {
        return;
    };
    let shown = status_until(&mut client, |shown| {
        shown.relay.state == RelayState::Connected && shown.devices.is_empty()
    })
    .await;
    assert!(shown.relay.enabled);
    assert_eq!(shown.relay.hostname.as_deref(), Some(HOSTNAME));

    let relay_token = relay.relay_token().expect("swapped for a credential");
    let kept = relay_json(&server);
    assert_eq!(kept["relay_token"], relay_token.as_str());
    let text = kept.to_string();
    assert!(!text.contains("session-of-alex"), "{text}");
    assert!(!text.contains(legacy_token), "{text}");
    let seen = relay.seen();
    assert_eq!(
        seen[0].credential, "session-of-alex",
        "the session, used once"
    );
    for beat in relay.heartbeats(1).await {
        assert_eq!(beat.credential, relay_token);
    }

    // Its old device token no longer lets anyone in.
    let port = status(&mut client).await.port.expect("it listens");
    let error = connect_app(port, None, NetworkHello::Token(legacy_token.into()))
        .await
        .err()
        .expect("revoked");
    assert!(format!("{error:#}").contains("isn't paired"), "{error:#}");
}

/// Turned off in Settings › Sharing, it stays off for apps, kept in `relay.json`, until
/// the switch turns it on again.
#[tokio::test(flavor = "multi_thread")]
async fn turned_off_by_the_user_it_stays_off() {
    let Some((server, mut client, _scripts)) = relay_server().await else {
        return;
    };
    let relay = FakeRelay::start().await;
    linked(&mut client, enable(&relay, "alex", true)).await;
    assert!(!status(&mut client).await.relay.turned_off_by_user);
    let relay_token = relay.relay_token().expect("a relay credential");

    client
        .ok(Request::Network(NetworkRequest::DisableRelay))
        .await;
    let off = status(&mut client).await.relay;
    assert!(!off.enabled);
    assert_eq!(off.state, RelayState::Off);
    assert!(off.turned_off_by_user);
    assert_eq!(off.account, None);
    let kept = relay_json(&server);
    assert_eq!(kept["turned_off_by_user"], true);
    assert!(kept["relay_token"].is_null(), "{kept}");
    // Unlinked with its own credential, which revokes it.
    let unlink = relay
        .seen()
        .into_iter()
        .find(|seen| seen.line.starts_with("DELETE "))
        .expect("unlinked");
    assert_eq!(unlink.credential, relay_token);

    let message = refused(&mut client, enable(&relay, "alex", true)).await;
    assert!(message.contains("turned off"), "{message}");
    assert_eq!(relay.ensures(), 1);

    linked(&mut client, enable(&relay, "alex", false)).await;
    let on = status(&mut client).await.relay;
    assert!(on.enabled);
    assert!(!on.turned_off_by_user);
}

/// A link that fails says why in the status, where the switch shows it, while the relay
/// stays off; the next one clears it.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_enable_is_shown_in_the_status() {
    let Some((_server, mut client, _scripts)) = relay_server().await else {
        return;
    };
    let relay = FakeRelay::start().await;
    relay.failing.store(true, Ordering::SeqCst);
    let message = refused(&mut client, enable(&relay, "alex", true)).await;
    assert!(message.contains("Relay is busy."), "{message}");
    let failed = status(&mut client).await.relay;
    assert_eq!(failed.state, RelayState::Off);
    assert!(!failed.enabled);
    assert!(
        failed
            .error
            .as_deref()
            .is_some_and(|error| error.contains("Relay is busy.")),
        "{failed:?}"
    );

    relay.failing.store(false, Ordering::SeqCst);
    linked(&mut client, enable(&relay, "alex", true)).await;
    assert_eq!(status(&mut client).await.relay.error, None);
}

/// `cloudflared` logs each connection it loses, far more than a pipe holds over a long
/// outage: its log must never keep it from going on.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_log_never_stops_cloudflared() {
    let Some((server, mut client, scripts)) = relay_server().await else {
        return;
    };
    let relay = FakeRelay::start().await;
    let went_on = scripts.path().join("went-on");
    let talkative = fake::cloudflared_running(
        scripts.path(),
        "talkative",
        &format!(
            "head -c 300000 /dev/zero >&2\ntouch '{}'\nexec sleep 600",
            went_on.display()
        ),
    );
    server
        .handle
        .on_server(move |server| {
            server
                .network_for_test()
                .use_cloudflared_for_test(talkative)
        })
        .await;
    linked(&mut client, enable(&relay, "alex", false)).await;
    let deadline = Instant::now() + TIMEOUT;
    while !went_on.exists() {
        assert!(Instant::now() < deadline, "stuck writing its log");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Connected means that `cloudflared` has a connection, not that it runs; one with none for a
/// while is started again, asking for its tunnel anew in case that's gone.
#[tokio::test(flavor = "multi_thread")]
async fn it_shows_connected_only_while_cloudflared_is() {
    let Some((server, mut client, scripts)) = relay_server().await else {
        return;
    };
    let relay = FakeRelay::start().await;
    let answering = fake::cloudflared_answering_ready(scripts.path());
    server
        .handle
        .on_server(move |server| {
            server
                .network_for_test()
                .use_cloudflared_for_test(answering)
        })
        .await;
    linked(&mut client, enable(&relay, "alex", false)).await;
    let waiting = status_until(&mut client, |shown| shown.relay.error.is_some()).await;
    assert_eq!(waiting.relay.state, RelayState::Connecting);
    status_until(&mut client, |_| relay.ensures() >= 2).await;

    let connected = scripts.path().join("connected");
    std::fs::write(&connected, "").expect("connects");
    let shown = status_until(&mut client, |shown| {
        shown.relay.state == RelayState::Connected
    })
    .await;
    assert_eq!(shown.relay.error, None);

    std::fs::remove_file(&connected).expect("the connection ends");
    let shown = status_until(&mut client, |shown| {
        shown.relay.state == RelayState::Connecting
    })
    .await;
    assert!(shown.relay.error.is_some());
}
