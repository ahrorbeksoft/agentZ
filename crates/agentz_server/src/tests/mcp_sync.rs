//! MCP sign-in sync between two machines (design/mcp-auth topics 10-12), against two
//! real `TestServer`s and [`fake`]'s loopback OAuth: the app's `Export`/`Store` push,
//! the copy as it's kept on the target (never refreshable, never re-shared), the
//! relay on a copy, the target's TLS pull of a fresh copy over the owner's listener —
//! where only the owner renews — and the ways a copy must be refused or die.

use std::time::{Duration, SystemTime};

use agentz_protocol::account_sync::SyncPull;
use agentz_protocol::mcp_sign_in::McpSignInState;
use agentz_protocol::mcp_sync::{McpCopy, McpSyncRequest};
use futures::channel::oneshot;

use super::account_sync::listen;
use super::mcp_auth::fake::{FakeOAuth, Registration};
use super::mcp_proxy::{
    connect, relay_url, relayed, remote, rpc, save, session_bearer, session_server_entry, sign_in,
    signed_in, start_server_with, wait_for_sign_in,
};
use super::*;

use crate::mcp_proxy::Access;
use crate::server::Input;

/// `Request::McpSync` on the client, answered or not.
async fn sync(client: &mut TestClient, request: McpSyncRequest) -> Response {
    client.ok(Request::McpSync(request)).await
}

/// `Export` of `name`'s sign-in for `target_id` — the copy, or the refusal.
async fn export(
    client: &mut TestClient,
    name: &str,
    url: &str,
    target_id: &str,
    rejected_revision: Option<SystemTime>,
) -> Result<McpCopy, Response> {
    match sync(
        client,
        McpSyncRequest::Export {
            server: name.into(),
            url: url.into(),
            target_id: target_id.into(),
            target_name: "proton".into(),
            rejected_revision,
        },
    )
    .await
    {
        Response::McpCopy(copy) => Ok(*copy),
        response => Err(response),
    }
}

/// `Store` of a copy — `Ok` when it landed, `Err` when it was refused.
async fn store(client: &mut TestClient, copy: McpCopy) -> Result<Response, ErrorResponse> {
    client
        .request(Request::McpSync(McpSyncRequest::Store(Box::new(copy))))
        .await
}

/// The copy landed.
async fn store_ok(client: &mut TestClient, copy: McpCopy) {
    match store(client, copy).await {
        Ok(Response::Ok) => {}
        other => panic!("the store was refused: {other:?}"),
    }
}

/// The grants file on a machine, as JSON.
fn sign_ins(server: &TestServer) -> serde_json::Value {
    let path = server.data_dir.path().join("mcp-sign-ins.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("the sign-ins file"))
        .expect("the sign-ins file parses")
}

#[cfg(unix)]
fn mode(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(path)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o777
}

/// The copy's grant on the target, from its file.
fn stored_copy_grant(server: &TestServer) -> serde_json::Value {
    let grants = sign_ins(server);
    grants
        .as_array()
        .and_then(|grants| grants.first().cloned())
        .expect("a grant on disk")
}

/// `mcp_access` on the actor, as the relay asks it — the answer arrives through the
/// oneshot.
fn mcp_access(
    server: &TestServer,
    name: &str,
    url: &str,
    rejected: Option<String>,
) -> oneshot::Receiver<Access> {
    let (reply, answer) = oneshot::channel();
    let name = name.to_string();
    let url = url.to_string();
    server
        .handle
        .inputs
        .unbounded_send(Input::Run(Box::new(move |server| {
            server.mcp_access(name, url, Duration::ZERO, rejected, reply);
        })))
        .expect("the actor's inbox");
    answer
}

/// A source signed in to `name` at the fake, listening for pulls; a target with the
/// same server configured and not signed in.
async fn pair() -> (TestServer, TestServer, FakeOAuth, TestClient, TestClient) {
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let source = start_server_with(true);
    let mut on_source = connect(&source).await;
    signed_in(&mut on_source, &fake, "linear").await;
    listen(&source, &mut on_source).await;
    let target = start_server_with(true);
    let mut on_target = connect(&target).await;
    save(&mut on_target, remote("linear", &fake.mcp_url, &[])).await;
    wait_for_sign_in(&mut on_target, "linear", McpSignInState::NeedsSignIn).await;
    (source, target, fake, on_source, on_target)
}

/// A pushed copy lands on the target as a signed-in grant it can't renew itself, its
/// pulls are bound to the target alone, and its relays carry the owner's token — the
/// only copy of the whole sign-in there.
#[tokio::test(flavor = "multi_thread")]
async fn a_pushed_copy_signs_the_target_in_and_serves_its_relays() {
    let (source, target, fake, mut on_source, mut on_target) = pair().await;
    let target_id = on_target.welcome.machine.id.clone();

    let copy = export(&mut on_source, "linear", &fake.mcp_url, &target_id, None)
        .await
        .unwrap_or_else(|response| panic!("the export was refused: {response:?}"));
    assert_eq!(copy.server, "linear");
    assert_eq!(copy.url, fake.mcp_url);
    assert_eq!(copy.machine_id, on_source.welcome.machine.id);
    assert_eq!(copy.target_id, target_id);
    assert_eq!(copy.access_token, fake.access_token().expect("a token"));
    let pull = copy.pull.clone().expect("how the target pulls again");
    assert!(!pull.addresses.is_empty());
    assert!(!pull.token.is_empty());
    // The export carries nothing a renewal could use: no refresh token, no client
    // secret, no endpoint — `McpCopy` has no fields for them at all.

    store_ok(&mut on_target, copy.clone()).await;
    wait_for_sign_in(&mut on_target, "linear", McpSignInState::SignedIn).await;
    let status = sign_in(&on_target, "linear").expect("the row");
    assert_eq!(
        status.via_id.as_deref(),
        Some(on_source.welcome.machine.id.as_str())
    );
    assert!(
        status.via.is_some(),
        "the row names the machine it's through"
    );

    // The owner's row shows the target uses its sign-in — by name, and by id for the
    // app to clean it up.
    wait_for_sign_in(&mut on_source, "linear", McpSignInState::SignedIn).await;
    on_source
        .wait_until(|client| {
            sign_in(client, "linear").is_some_and(|status| {
                status.used_by_ids.contains(&target_id) && !status.used_by.is_empty()
            })
        })
        .await;

    // On disk: the copy's grant says where it came from and carries nothing it could
    // renew or revoke itself with — no refresh token, no client secret, no real
    // endpoints — under the same 0600 the owner's grants keep.
    let grant = stored_copy_grant(&target);
    assert_eq!(
        grant["source"]["machine_id"].as_str(),
        Some(on_source.welcome.machine.id.as_str())
    );
    assert_eq!(
        grant["source"]["pull"]["token"].as_str(),
        Some(pull.token.as_str())
    );
    assert!(grant["tokens"]["refresh_token"].is_null());
    assert!(grant["registration"]["client_secret"].is_null());
    assert!(grant["revocation_endpoint"].is_null());
    assert_eq!(
        grant["token_endpoint"].as_str(),
        Some("urn:agentz-mcp-copy")
    );
    assert!(grant["targets"].as_object().is_some_and(|t| t.is_empty()));
    #[cfg(unix)]
    assert_eq!(
        mode(&target.data_dir.path().join("mcp-sign-ins.json")),
        0o600
    );

    // And the owner's file now keeps the target's pull token beside the grant.
    let owner_grants = sign_ins(&source);
    let owner_targets = owner_grants[0]["targets"]
        .as_object()
        .expect("the owner lists its targets");
    assert!(owner_targets.contains_key(&target_id));
    assert_eq!(
        owner_targets[&target_id]["token"].as_str(),
        Some(pull.token.as_str()),
        "the file binds the pull token the copy was given"
    );

    // A relayed call on the target carries the copy's access token upstream — the
    // owner's grant, never a copy's invention.
    let (entry, _thread) = session_server_entry(&mut on_target, &target, "linear").await;
    let bearer = session_bearer(&entry);
    let url = relay_url(&target, "linear");
    let answer = relayed(&url, &bearer, &rpc(1, "initialize"))
        .await
        .expect("relayed");
    assert_eq!(answer.status, 200, "relayed: {answer:?}");
    assert_eq!(fake.last_mcp_token(), Some(copy.access_token));
}

/// The copy's pull over the owner's real listener: a refused token has the owner
/// renew first — only the owner ever calls refresh — and hand back a fresh copy; an
/// unknown or wrong-scoped pull token gets `SyncStopped`.
#[tokio::test(flavor = "multi_thread")]
async fn the_target_pulls_and_only_the_owner_rotates() {
    let (_source, _target, fake, mut on_source, mut on_target) = pair().await;
    let target_id = on_target.welcome.machine.id.clone();
    let copy = export(&mut on_source, "linear", &fake.mcp_url, &target_id, None)
        .await
        .unwrap_or_else(|response| panic!("the export was refused: {response:?}"));
    store_ok(&mut on_target, copy.clone()).await;
    let pull = copy.pull.clone().expect("how the target pulls");
    let first_token = copy.access_token.clone();
    let first_revision = copy.renewed_at.unwrap_or(copy.signed_in_at);

    // A plain pull gets the current copy.
    let pulled = agentz_client::network::pull_synced_login(
        &pull.addresses[0],
        &on_source.welcome.machine.id,
        &pull.fingerprint,
        &pull.token,
        SyncPull::McpSignIn {
            server: "linear".into(),
            url: fake.mcp_url.clone(),
            rejected_revision: None,
        },
    )
    .await
    .expect("the source answers");
    let agentz_client::network::PulledLogin::McpSignIn(fresh) = pulled else {
        panic!("the pull answered out of kind: {pulled:?}");
    };
    assert_eq!(fresh.access_token, first_token);
    assert_eq!(fresh.target_id, target_id);

    // The upstream refusing the copy's token: a pull naming the revision it was at
    // has the owner renew first — the fake sees exactly one refresh, the owner's.
    fake.fail_mcp(1);
    let pulled = agentz_client::network::pull_synced_login(
        &pull.addresses[0],
        &on_source.welcome.machine.id,
        &pull.fingerprint,
        &pull.token,
        SyncPull::McpSignIn {
            server: "linear".into(),
            url: fake.mcp_url.clone(),
            rejected_revision: Some(first_revision),
        },
    )
    .await
    .expect("the source answers");
    let agentz_client::network::PulledLogin::McpSignIn(fresh) = pulled else {
        panic!("the pull answered out of kind: {pulled:?}");
    };
    assert_eq!(fake.refresh_calls(), 1, "the owner renewed once");
    assert_ne!(fresh.access_token, first_token, "a rotated token came back");

    // Wrong token, and the right token against another server or address: the sync
    // is stopped, never answered with the grant.
    for (token, server, url) in [
        (
            "not-any-targets".to_string(),
            "linear".to_string(),
            fake.mcp_url.clone(),
        ),
        (
            pull.token.clone(),
            "linear".to_string(),
            "http://127.0.0.1:1/mcp".into(),
        ),
        (
            pull.token.clone(),
            "other".to_string(),
            fake.mcp_url.clone(),
        ),
    ] {
        let refused = agentz_client::network::pull_synced_login(
            &pull.addresses[0],
            &on_source.welcome.machine.id,
            &pull.fingerprint,
            &token,
            SyncPull::McpSignIn {
                server,
                url,
                rejected_revision: None,
            },
        )
        .await
        .expect("the source answers");
        assert!(
            matches!(refused, agentz_client::network::PulledLogin::Stopped),
            "the pull was stopped, got {refused:?}"
        );
    }
}

/// A copy's access through the target's own `mcp_access`: a refused token pulls a
/// fresh copy from the owner and answers with it — one pull for the hops that asked
/// while it ran — and a `SyncStopped` pull or `SourceStopped` request ends the copy.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_copy_pulls_through_the_access_path_and_stops_on_source_stop() {
    let (_source, target, fake, mut on_source, mut on_target) = pair().await;
    let target_id = on_target.welcome.machine.id.clone();
    let copy = export(&mut on_source, "linear", &fake.mcp_url, &target_id, None)
        .await
        .unwrap_or_else(|response| panic!("the export was refused: {response:?}"));
    store_ok(&mut on_target, copy.clone()).await;
    wait_for_sign_in(&mut on_target, "linear", McpSignInState::SignedIn).await;

    // Refusing the copy's token through mcp_access: a pull runs, the owner renews,
    // and the hops waiting all get the fresh token — the coalesced single flight.
    let first = mcp_access(
        &target,
        "linear",
        &fake.mcp_url,
        Some(copy.access_token.clone()),
    );
    let second = mcp_access(
        &target,
        "linear",
        &fake.mcp_url,
        Some(copy.access_token.clone()),
    );
    let (first, second) = futures::join!(first, second);
    let first = first.expect("answered");
    let second = second.expect("answered");
    let Access::Token(first) = first else {
        panic!("the pull answered with a token: {first:?}");
    };
    let Access::Token(second) = second else {
        panic!("the waiter's pull answered with a token: {second:?}");
    };
    assert_eq!(first, second, "one pull, one token");
    assert_ne!(first, copy.access_token, "the owner's rotated token");
    assert_eq!(fake.refresh_calls(), 1, "one renewal on the owner");
    wait_for_sign_in(&mut on_target, "linear", McpSignInState::SignedIn).await;

    // The grant on the owner ends: the next pull answers SyncStopped, and the copy
    // on the target goes — its row asks for a sign-in of the target's own.
    on_source
        .ok(Request::McpSignIn(
            agentz_protocol::mcp_sign_in::McpSignInRequest::LogOut {
                server: "linear".into(),
            },
        ))
        .await;
    let answer = mcp_access(&target, "linear", &fake.mcp_url, Some(first.clone())).await;
    assert!(
        matches!(answer, Ok(Access::Gone)),
        "the refused copy pulled SyncStopped and ended: {answer:?}"
    );
    wait_for_sign_in(&mut on_target, "linear", McpSignInState::NeedsSignIn).await;
    assert!(
        !target.data_dir.path().join("mcp-sign-ins.json").exists()
            || sign_ins(&target).as_array().is_some_and(|g| g.is_empty()),
        "the copy's grant is gone"
    );

    // SourceStopped the app's way does the same on a live copy.
    let (_source, _target, fake, mut on_source, mut on_target) = pair().await;
    let target_id = on_target.welcome.machine.id.clone();
    let copy = export(&mut on_source, "linear", &fake.mcp_url, &target_id, None)
        .await
        .unwrap_or_else(|response| panic!("the export was refused: {response:?}"));
    store_ok(&mut on_target, copy).await;
    wait_for_sign_in(&mut on_target, "linear", McpSignInState::SignedIn).await;
    match sync(
        &mut on_target,
        McpSyncRequest::SourceStopped {
            server: "linear".into(),
            url: fake.mcp_url.clone(),
            machine_id: on_source.welcome.machine.id.clone(),
        },
    )
    .await
    {
        Response::Ok => {}
        response => panic!("the notice failed: {response:?}"),
    }
    wait_for_sign_in(&mut on_target, "linear", McpSignInState::NeedsSignIn).await;

    // And RemoveTarget on the owner drops the pull credential: the target's next
    // pull is told to stop.
    let copy = export(&mut on_source, "linear", &fake.mcp_url, &target_id, None)
        .await
        .unwrap_or_else(|response| panic!("the second export was refused: {response:?}"));
    store_ok(&mut on_target, copy.clone()).await;
    let pull = copy.pull.clone().expect("how the target pulls");
    match sync(
        &mut on_source,
        McpSyncRequest::RemoveTarget {
            server: "linear".into(),
            url: fake.mcp_url.clone(),
            target_id: target_id.clone(),
        },
    )
    .await
    {
        Response::Ok => {}
        response => panic!("the removal failed: {response:?}"),
    }
    let stopped = agentz_client::network::pull_synced_login(
        &pull.addresses[0],
        &on_source.welcome.machine.id,
        &pull.fingerprint,
        &pull.token,
        SyncPull::McpSignIn {
            server: "linear".into(),
            url: fake.mcp_url.clone(),
            rejected_revision: None,
        },
    )
    .await
    .expect("the source answers");
    assert!(
        matches!(stopped, agentz_client::network::PulledLogin::Stopped),
        "the dead target's pull was stopped: {stopped:?}"
    );
}

/// Store refuses every copy that isn't for this machine, for this server at this
/// address, or newer than what's here — and never the machine's own sign-in, a copy
/// back onto its owner, or a share over a static `Authorization`.
#[tokio::test(flavor = "multi_thread")]
async fn a_store_refuses_the_mismatched_and_the_overwriting() {
    let (_source, _target, fake, mut on_source, mut on_target) = pair().await;
    let target_id = on_target.welcome.machine.id.clone();
    let copy = export(&mut on_source, "linear", &fake.mcp_url, &target_id, None)
        .await
        .unwrap_or_else(|response| panic!("the export was refused: {response:?}"));

    // For another machine; from this machine itself; a name or address that isn't
    // the configured server.
    for (name, change) in [
        (
            "another machine's copy",
            McpCopy {
                target_id: "not-this-machine".into(),
                ..copy.clone()
            },
        ),
        (
            "its own sign-in back",
            McpCopy {
                machine_id: target_id.clone(),
                ..copy.clone()
            },
        ),
        (
            "the wrong server",
            McpCopy {
                server: "other".into(),
                ..copy.clone()
            },
        ),
        (
            "the wrong address",
            McpCopy {
                url: format!("{}?moved=1", fake.mcp_url),
                ..copy.clone()
            },
        ),
    ] {
        assert!(
            store(&mut on_target, change).await.is_err(),
            "{name} was refused"
        );
    }
    // A good one still lands.
    store_ok(&mut on_target, copy.clone()).await;

    // An older copy from the same owner doesn't roll it back; a copy from a second
    // owner doesn't switch it.
    let older = McpCopy {
        signed_in_at: copy.signed_in_at - Duration::from_secs(60),
        renewed_at: None,
        ..copy.clone()
    };
    assert!(store(&mut on_target, older).await.is_err());
    let rivals = McpCopy {
        machine_id: "another-owner".into(),
        ..copy.clone()
    };
    assert!(store(&mut on_target, rivals).await.is_err());

    // A static Authorization can't be shared, and a copy never overwrites the
    // machine's own sign-in or lands on its owner.
    let mut with_header = remote("statics", &fake.mcp_url, &[]);
    if let agentz_protocol::mcp_servers::McpTransport::Remote { headers, .. } =
        &mut with_header.transport
    {
        headers.push(("Authorization".into(), "Bearer fixed".into()));
    }
    save(&mut on_target, with_header).await;
    let for_static = McpCopy {
        server: "statics".into(),
        ..copy.clone()
    };
    assert!(store(&mut on_target, for_static).await.is_err());

    // The owner rejects a copy of its own sign-in stored back to it.
    let source_id = on_source.welcome.machine.id.clone();
    assert!(
        store(&mut on_source, {
            McpCopy {
                target_id: source_id.clone(),
                ..copy.clone()
            }
        })
        .await
        .is_err(),
        "the owner's own grant was kept"
    );

    // And once the target signs in itself — its own grant — the copy can't come back.
    let signed_target = start_server_with(true);
    let mut on_signed = connect(&signed_target).await;
    signed_in(&mut on_signed, &fake, "linear").await;
    let for_signed = McpCopy {
        target_id: on_signed.welcome.machine.id.clone(),
        ..copy.clone()
    };
    assert!(
        store(&mut on_signed, for_signed).await.is_err(),
        "a local sign-in can't be overwritten"
    );
    // Log Out on a copy is refused — the copy stays.
    let logout = on_target
        .request(Request::McpSignIn(
            agentz_protocol::mcp_sign_in::McpSignInRequest::LogOut {
                server: "linear".into(),
            },
        ))
        .await;
    assert!(logout.is_err(), "a copy can't be logged out of");
    assert!(
        sign_in(&on_target, "linear")
            .is_some_and(|status| status.state == McpSignInState::SignedIn),
        "the copy is still there"
    );
}

/// A copy with nowhere to pull (the owner listens nowhere) marks its row
/// `renewal_requested` and holds the hops asking for it — the app's `Store` unblocks
/// them with the fresh token.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_with_no_pull_asks_the_app_and_a_store_unblocks_it() {
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let source = start_server_with(true);
    let mut on_source = connect(&source).await;
    signed_in(&mut on_source, &fake, "linear").await;
    // No `listen` — the source can't be pulled from.
    let target = start_server_with(true);
    let mut on_target = connect(&target).await;
    save(&mut on_target, remote("linear", &fake.mcp_url, &[])).await;
    wait_for_sign_in(&mut on_target, "linear", McpSignInState::NeedsSignIn).await;
    let target_id = on_target.welcome.machine.id.clone();

    let copy = export(&mut on_source, "linear", &fake.mcp_url, &target_id, None)
        .await
        .unwrap_or_else(|response| panic!("the export was refused: {response:?}"));
    store_ok(&mut on_target, copy.clone()).await;

    // A refused token with no pull to make: the row asks the app, and the hop waits.
    let waiting = mcp_access(
        &target,
        "linear",
        &fake.mcp_url,
        Some(copy.access_token.clone()),
    );
    on_target
        .wait_until(|client| {
            sign_in(client, "linear").is_some_and(|status| status.renewal_requested)
        })
        .await;

    // The app's Store of a fresh copy answers the held hop with the new token, and
    // the row no longer asks.
    let mut fresh = copy.clone();
    fresh.access_token = "pushed-token".into();
    fresh.renewed_at = Some(SystemTime::now());
    store_ok(&mut on_target, fresh).await;
    match waiting.await.expect("answered") {
        Access::Token(token) => assert_eq!(token, "pushed-token"),
        access => panic!("the held hop got the pushed token: {access:?}"),
    }
    on_target
        .wait_until(|client| {
            sign_in(client, "linear").is_some_and(|status| !status.renewal_requested)
        })
        .await;
}

/// The refused copy's renewal happens *inside* the relay hop that was refused: the
/// pull runs, the owner rotates once, and the same request is retried to a 200 —
/// landing the copy must not tear down the stream that asked for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_copy_renews_inside_the_hop_that_asked() {
    let (_source, target, fake, mut on_source, mut on_target) = pair().await;
    let target_id = on_target.welcome.machine.id.clone();
    let copy = export(&mut on_source, "linear", &fake.mcp_url, &target_id, None)
        .await
        .unwrap_or_else(|response| panic!("the export was refused: {response:?}"));
    store_ok(&mut on_target, copy.clone()).await;
    wait_for_sign_in(&mut on_target, "linear", McpSignInState::SignedIn).await;
    let (entry, _thread) = session_server_entry(&mut on_target, &target, "linear").await;
    let bearer = session_bearer(&entry);
    let url = relay_url(&target, "linear");

    // One upstream refusal: the hop's renewal pull lands the rotated copy and the
    // request answers — no dead hop, exactly one owner refresh.
    fake.fail_mcp(1);
    let answer = relayed(&url, &bearer, &rpc(1, "initialize"))
        .await
        .expect("relayed");
    assert_eq!(
        answer.status, 200,
        "the refused hop was renewed and answered: {answer:?}"
    );
    assert_eq!(fake.refresh_calls(), 1, "the owner renewed once");
    let rotated = fake.last_mcp_token().expect("the retry's token");
    assert_ne!(
        rotated, copy.access_token,
        "the retry carried the rotated token"
    );
    wait_for_sign_in(&mut on_target, "linear", McpSignInState::SignedIn).await;
    assert_eq!(
        sign_in(&on_target, "linear").and_then(|status| status.via_id),
        Some(on_source.welcome.machine.id.clone()),
        "still the owner's copy"
    );
}
