//! Account access over Cloud Relay: a device of the linked account gets in with a credential
//! the Worker signed for this machine, renews it over its open connection, and is closed once
//! it expires; an expired, forged or other machine's credential is refused, and so is every
//! long-lived token and pairing that comes through the relay. Cloudflare's `cf-ray` header
//! marks what `cloudflared` hands over, as it does in front of the real one.

use agentz_protocol::network::ACCESS_RENEW_INTERVAL_SECS;
use async_tungstenite::WebSocketStream;
use async_tungstenite::tokio::TokioAdapter;

use super::relay::fake::{ACCOUNT_ID, FakeRelay};
use super::relay::{enable, linked, relay_server};
use super::*;

pub(super) type Socket = WebSocketStream<TokioAdapter<tokio::net::TcpStream>>;

const ORIGIN: &str = "https://agent.1lc.uz";

/// A WebSocket at `/connect` as `cloudflared` hands one over (with Cloudflare's mark), or
/// as anything else on this machine does.
pub(super) async fn socket(
    port: u16,
    through_relay: bool,
    tailscale_login: Option<&str>,
) -> Socket {
    let mut request = format!("ws://127.0.0.1:{port}/connect")
        .into_client_request()
        .expect("a request");
    let headers = request.headers_mut();
    headers.insert("Origin", ORIGIN.parse().expect("a header"));
    if through_relay {
        headers.insert("cf-ray", "8f0c1a2b3c4d5e6f-WAW".parse().expect("a header"));
    }
    if let Some(login) = tailscale_login {
        headers.insert("Tailscale-User-Login", login.parse().expect("a header"));
    }
    let stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connects");
    async_tungstenite::tokio::client_async(request, stream)
        .await
        .map(|(socket, _)| socket)
        .expect("upgraded")
}

/// Says `hello` and returns the answer.
pub(super) async fn hello(socket: &mut Socket, hello: &NetworkHello) -> NetworkWelcome {
    send_json(socket, hello).await;
    receive_json(socket).await
}

pub(super) fn refusal(welcome: NetworkWelcome) -> String {
    match welcome {
        NetworkWelcome::Refused(reason) => reason,
        welcome => panic!("let in: {welcome:?}"),
    }
}

/// The ordinary handshake after being let in.
async fn handshake(socket: &mut Socket) {
    send_json(
        socket,
        &ClientHello {
            protocol_version: PROTOCOL_VERSION,
            client_version: "0.0.0-test".into(),
            client_kind: ClientKind::App,
            bare: false,
            machine: None,
            compress: false,
            over_ssh: false,
        },
    )
    .await;
    let welcome: ServerWelcome = receive_json(socket).await;
    assert_eq!(welcome.error, None);
}

/// Sends `request` and waits for its answer, skipping events.
async fn ask(socket: &mut Socket, id: u64, request: Request) -> Result<Response, ErrorResponse> {
    send_json(socket, &ClientMessage::Request { id, request }).await;
    loop {
        match receive_json::<ServerMessage, _>(socket).await {
            ServerMessage::Response {
                id: answered,
                result,
            } if answered == id => return result,
            _ => {}
        }
    }
}

/// Whether the server closes the connection within `within`.
async fn closes(socket: &mut Socket, within: Duration) -> bool {
    tokio::time::timeout(within, async {
        loop {
            match socket.next().await {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(_)) => {}
            }
        }
    })
    .await
    .is_ok()
}

fn renew(credential: String) -> Request {
    Request::Network(NetworkRequest::RenewAccess(credential))
}

/// Links the server's relay to the fake's account, and returns the fake, the listener's
/// port and this machine's id.
pub(super) async fn linked_relay(client: &mut TestClient) -> (FakeRelay, u16, String) {
    let relay = FakeRelay::start().await;
    linked(client, enable(&relay, "alex", false)).await;
    let port = status(client).await.port.expect("it listens");
    (relay, port, client.welcome.machine.id.clone())
}

/// A credential the Worker signed lets a device of the account in over the relay, as a
/// device of its session, and a newer one of the same session renews it over the connection.
#[tokio::test(flavor = "multi_thread")]
async fn the_accounts_devices_get_in_over_the_relay_and_renew_their_access() {
    let Some((_server, mut client, _scripts)) = relay_server().await else {
        return;
    };
    let (relay, port, machine) = linked_relay(&mut client).await;
    let signer = &relay.signer;

    let mut device = socket(port, true, None).await;
    let credential = signer.sign(ACCOUNT_ID, "session-1", &machine, 300);
    match hello(&mut device, &NetworkHello::AccountAccess(credential)).await {
        NetworkWelcome::Accepted { device, token } => {
            assert_eq!(device.0, "account-session-session-1");
            assert_eq!(token, None, "no long-lived token for it");
        }
        welcome => panic!("unexpected welcome: {welcome:?}"),
    }
    handshake(&mut device).await;
    assert!(matches!(
        ask(&mut device, 1, Request::ServerStatus).await,
        Ok(Response::ServerStatus(_))
    ));

    let newer = signer.sign(
        ACCOUNT_ID,
        "session-1",
        &machine,
        300 + ACCESS_RENEW_INTERVAL_SECS as i64,
    );
    assert!(matches!(
        ask(&mut device, 2, renew(newer)).await,
        Ok(Response::Ok)
    ));

    // Not another session's, another machine's, or one the Worker didn't sign.
    let others = signer.sign(ACCOUNT_ID, "session-2", &machine, 300);
    let error = ask(&mut device, 3, renew(others))
        .await
        .expect_err("refused");
    assert!(
        error.message.contains("another sign-in"),
        "{}",
        error.message
    );
    let elsewhere = signer.sign(ACCOUNT_ID, "session-1", "another-machine", 300);
    let error = ask(&mut device, 4, renew(elsewhere))
        .await
        .expect_err("refused");
    assert!(
        error.message.contains("another machine"),
        "{}",
        error.message
    );
    let forged = crate::network::TestSigner::new().sign(ACCOUNT_ID, "session-1", &machine, 300);
    assert!(ask(&mut device, 5, renew(forged)).await.is_err());

    // A connection a device token let in has no access to renew.
    let error = client
        .request(renew(signer.sign(ACCOUNT_ID, "session-1", &machine, 300)))
        .await
        .expect_err("refused");
    assert!(error.message.contains("wasn't let in"), "{}", error.message);
}

/// Expired, forged, another machine's or another account's credentials are refused, and so
/// is anything long-lived over the relay: a paired device's token, a pairing code, or a
/// Tailscale login header, which anyone on the internet can send through `cloudflared`.
#[tokio::test(flavor = "multi_thread")]
async fn the_relay_refuses_anything_but_the_accounts_signed_access() {
    let Some((_server, mut client, _scripts)) = relay_server().await else {
        return;
    };
    let (relay, port, machine) = linked_relay(&mut client).await;
    let signer = &relay.signer;

    for (credential, expected) in [
        (signer.sign(ACCOUNT_ID, "s", &machine, -5), "expired"),
        (
            crate::network::TestSigner::new().sign(ACCOUNT_ID, "s", &machine, 300),
            "isn't your account's",
        ),
        (
            signer.sign(ACCOUNT_ID, "s", "another-machine", 300),
            "another machine",
        ),
        (
            signer.sign("user-sam", "s", &machine, 300),
            "another agentZ account",
        ),
        ("a-device-token".to_string(), "isn't an access credential"),
    ] {
        let mut device = socket(port, true, None).await;
        let reason = refusal(hello(&mut device, &NetworkHello::AccountAccess(credential)).await);
        assert!(reason.contains(expected), "{reason}");
    }

    // A browser paired over Tailscale has a long-lived token, which works there...
    let offer = match network(
        &mut client,
        NetworkRequest::CreatePairing {
            browsers: true,
            tailscale: false,
        },
    )
    .await
    {
        NetworkResponse::Pairing(offer) => offer,
        response => panic!("unexpected response: {response:?}"),
    };
    assert!(
        !offer.address.contains(".1lc.uz"),
        "browsers aren't paired over the relay: {}",
        offer.address
    );
    let mut paired = socket(port, false, None).await;
    let token = match hello(
        &mut paired,
        &NetworkHello::Pair {
            code: offer.code.clone(),
            name: "Safari".into(),
            kind: DeviceKind::Browser,
        },
    )
    .await
    {
        NetworkWelcome::Accepted {
            token: Some(token), ..
        } => token,
        welcome => panic!("unexpected welcome: {welcome:?}"),
    };
    let mut again = socket(port, false, None).await;
    assert!(matches!(
        hello(&mut again, &NetworkHello::Token(token.clone())).await,
        NetworkWelcome::Accepted { .. }
    ));
    // ...and not over the relay, where a copied one would be anyone's.
    let mut over_relay = socket(port, true, None).await;
    let reason = refusal(hello(&mut over_relay, &NetworkHello::Token(token)).await);
    assert!(reason.contains("Over Cloud Relay"), "{reason}");

    let offer = match network(
        &mut client,
        NetworkRequest::CreatePairing {
            browsers: false,
            tailscale: false,
        },
    )
    .await
    {
        NetworkResponse::Pairing(offer) => offer,
        response => panic!("unexpected response: {response:?}"),
    };
    let mut pairing = socket(port, true, None).await;
    let reason = refusal(
        hello(
            &mut pairing,
            &NetworkHello::Pair {
                code: offer.code,
                name: "Somebody".into(),
                kind: DeviceKind::Browser,
            },
        )
        .await,
    );
    assert!(reason.contains("Over Cloud Relay"), "{reason}");

    let mut forged_login = socket(port, true, Some("dana@example.com")).await;
    let reason = refusal(
        hello(
            &mut forged_login,
            &NetworkHello::Tailnet {
                name: "Somebody".into(),
                kind: DeviceKind::Browser,
            },
        )
        .await,
    );
    assert!(reason.contains("Over Cloud Relay"), "{reason}");
    assert!(
        status(&mut client)
            .await
            .devices
            .iter()
            .all(|device| device.name == "Safari"),
        "only the browser paired off the relay"
    );
}

/// A connection closes once its credential expires, unless a newer one came over it; turning
/// Cloud Relay off closes every connection the account's devices have.
#[tokio::test(flavor = "multi_thread")]
async fn access_expires_unless_renewed_and_ends_with_the_relay() {
    let Some((_server, mut client, _scripts)) = relay_server().await else {
        return;
    };
    let (relay, port, machine) = linked_relay(&mut client).await;
    let signer = &relay.signer;

    let mut lapsing = socket(port, true, None).await;
    let short = signer.sign(ACCOUNT_ID, "lapsing", &machine, 2);
    assert!(matches!(
        hello(&mut lapsing, &NetworkHello::AccountAccess(short)).await,
        NetworkWelcome::Accepted { .. }
    ));
    handshake(&mut lapsing).await;

    let mut renewed = socket(port, true, None).await;
    let short = signer.sign(ACCOUNT_ID, "renewed", &machine, 2);
    assert!(matches!(
        hello(&mut renewed, &NetworkHello::AccountAccess(short)).await,
        NetworkWelcome::Accepted { .. }
    ));
    handshake(&mut renewed).await;
    let longer = signer.sign(ACCOUNT_ID, "renewed", &machine, 60);
    assert!(matches!(
        ask(&mut renewed, 1, renew(longer)).await,
        Ok(Response::Ok)
    ));

    assert!(
        closes(&mut lapsing, Duration::from_secs(5)).await,
        "closed once it expired"
    );
    // Past the first credential's expiry, the renewed one still answers.
    assert!(matches!(ask(&mut renewed, 2, Request::Ping).await, Ok(_)));

    client
        .ok(Request::Network(NetworkRequest::DisableRelay))
        .await;
    assert!(
        closes(&mut renewed, Duration::from_secs(5)).await,
        "closed with the relay"
    );
    let mut after = socket(port, true, None).await;
    let fresh = signer.sign(ACCOUNT_ID, "renewed", &machine, 60);
    let reason = refusal(hello(&mut after, &NetworkHello::AccountAccess(fresh)).await);
    assert!(reason.contains("isn't on"), "{reason}");
}
