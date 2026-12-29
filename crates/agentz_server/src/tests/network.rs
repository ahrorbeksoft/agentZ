//! Network access: the listener over TLS with the pinned fingerprint and over a WebSocket
//! with its Origin check, pairing by code, revoking and the 30 days a device may go unused.
//! The listener binds 127.0.0.1 here, never the machine's addresses.

use agentz_client::network::{Credential, NetworkConnection, connect, connect_route};
use agentz_protocol::network::{
    DEVICE_UNUSED_LIMIT_MS, Device, DeviceGrant, DeviceKind, DeviceRoute, NetworkHello,
    NetworkRequest, NetworkResponse, NetworkSettings, NetworkStatus, NetworkWelcome, PairingOffer,
};
use async_tungstenite::tungstenite::Message;
use async_tungstenite::tungstenite::client::IntoClientRequest as _;
use futures::{SinkExt as _, StreamExt as _};

use super::*;

async fn network(client: &mut TestClient, request: NetworkRequest) -> NetworkResponse {
    match client.ok(Request::Network(request)).await {
        Response::Network(response) => response,
        response => panic!("unexpected response: {response:?}"),
    }
}

/// Turns the switches on, the listener on 127.0.0.1, and returns its port.
pub(super) async fn listen(
    server: &TestServer,
    client: &mut TestClient,
    settings: NetworkSettings,
) -> u16 {
    server
        .handle
        .on_server(|server| server.network_for_test().listen_on_loopback_for_test())
        .await;
    match network(client, NetworkRequest::Set(settings)).await {
        NetworkResponse::Status(status) => status.port.expect("it listens"),
        response => panic!("unexpected response: {response:?}"),
    }
}

async fn status(client: &mut TestClient) -> NetworkStatus {
    match network(client, NetworkRequest::Status).await {
        NetworkResponse::Status(status) => status,
        response => panic!("unexpected response: {response:?}"),
    }
}

async fn create_pairing(client: &mut TestClient) -> PairingOffer {
    match network(
        client,
        NetworkRequest::CreatePairing {
            browsers: false,
            tailscale: false,
        },
    )
    .await
    {
        NetworkResponse::Pairing(offer) => offer,
        response => panic!("unexpected response: {response:?}"),
    }
}

pub(super) const THIS_NETWORK: NetworkSettings = NetworkSettings {
    this_network: true,
    tailscale: false,
    browsers: false,
    trust_tailscale: true,
    https_exit: false,
    connected_apps: true,
};
const BROWSERS: NetworkSettings = NetworkSettings {
    this_network: false,
    tailscale: false,
    browsers: true,
    trust_tailscale: true,
    https_exit: false,
    connected_apps: true,
};

pub(super) async fn connect_app(
    port: u16,
    fingerprint: Option<&str>,
    hello: NetworkHello,
) -> anyhow::Result<NetworkConnection> {
    let connected = connect(
        &tokio::runtime::Handle::current(),
        &format!("127.0.0.1:{port}"),
        fingerprint,
        hello,
        ClientKind::App,
        "0.0.0-test".into(),
    )
    .await?;
    Ok(connected)
}

pub(super) fn pair(code: &str) -> NetworkHello {
    NetworkHello::Pair {
        code: code.to_string(),
        name: "Studio".into(),
        kind: DeviceKind::App,
    }
}

/// The connection, with its events taken, as answers come only while they are; the task
/// ends once the connection closes.
fn take_events(
    connected: NetworkConnection,
) -> (agentz_client::Connection, tokio::task::JoinHandle<()>) {
    let NetworkConnection {
        connection,
        mut events,
        ..
    } = connected;
    let taken = tokio::spawn(async move { while events.next().await.is_some() {} });
    (connection, taken)
}

fn last_network_status(client: &TestClient) -> Option<&NetworkStatus> {
    client.events.iter().rev().find_map(|event| match event {
        Event::Network(status) => Some(status),
        _ => None,
    })
}

/// `pair` prints the code before its wait reaches the server, so a device can use the code
/// first; the wait then answers with that device, not an expired code.
#[tokio::test(flavor = "multi_thread")]
async fn a_wait_after_the_device_paired_answers_with_it() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let port = listen(&server, &mut client, THIS_NETWORK).await;
    let offer = create_pairing(&mut client).await;
    let paired = connect_app(port, None, pair(&offer.code))
        .await
        .expect("the code lets it in");
    let waiter = send(&mut client, NetworkRequest::WaitForPairing(offer.id)).await;
    match response(&mut client, waiter).await {
        Ok(Response::Network(NetworkResponse::Paired(device))) => {
            assert_eq!(device.id, paired.device);
        }
        response => panic!("unexpected response: {response:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn apps_pair_by_code_once_over_tls_and_pin_the_certificate() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let port = listen(&server, &mut client, THIS_NETWORK).await;
    assert_eq!(
        client
            .ok(Request::Network(NetworkRequest::Watch(true)))
            .await,
        Response::Ok
    );
    assert!(last_network_status(&client).is_some());
    let fingerprint = status(&mut client).await.fingerprint;
    assert_eq!(fingerprint.len(), 64);

    let offer = create_pairing(&mut client).await;
    assert_eq!(offer.code.len(), 6);
    assert!(offer.link.starts_with("https://agent.1lc.uz/pair#"));
    assert!(offer.link.ends_with(&format!(":{port}/{}", offer.secret)));

    // Pair a Device waits for the device, as `agentz-server pair` does.
    let waiter = send(&mut client, NetworkRequest::WaitForPairing(offer.id)).await;
    let paired = connect_app(port, None, pair(&offer.spaced_code()))
        .await
        .expect("the code lets it in");
    let token = paired.token.clone().expect("a token for the new device");
    let paired_device = paired.device.clone();
    assert_eq!(paired.fingerprint, fingerprint);
    let (paired, _events) = take_events(paired);
    // The ordinary protocol runs over it, as a client on another computer: a login it starts
    // hands its page to the clients (`server/login_pages.rs`). The one on the socket is
    // this computer's.
    let Ok(Response::ServerStatus(server_status)) = paired.request(Request::ServerStatus).await
    else {
        panic!("expected the server's status");
    };
    let remote: Vec<bool> = server_status
        .clients
        .iter()
        .map(|client| client.remote)
        .collect();
    assert_eq!(
        remote.iter().filter(|remote| **remote).count(),
        1,
        "{remote:?}"
    );
    assert!(remote.contains(&false), "{remote:?}");
    match response(&mut client, waiter).await {
        Ok(Response::Network(NetworkResponse::Paired(device))) => {
            assert_eq!(device.name, "Studio");
            assert_eq!(device.id, paired_device);
        }
        response => panic!("unexpected response: {response:?}"),
    }
    client
        .wait_until(|client| {
            last_network_status(client).is_some_and(|status| {
                status.devices.iter().any(|device| {
                    device.connected && device.route == Some(DeviceRoute::ThisMachine)
                })
            })
        })
        .await;

    // The code works once.
    let again = connect_app(port, None, pair(&offer.code)).await;
    assert!(
        again
            .err()
            .is_some_and(|error| format!("{error:#}").contains("wrong or has expired"))
    );

    // The token lets it in again, with the certificate pinned.
    let again = connect_app(port, Some(&fingerprint), NetworkHello::Token(token.clone()))
        .await
        .expect("the token lets it in");
    assert_eq!(again.token, None);
    let (again, _events) = take_events(again);
    assert!(again.request(Request::ServerStatus).await.is_ok());

    // Another certificate isn't trusted.
    let other = "0".repeat(64);
    let error = connect_app(port, Some(&other), NetworkHello::Token(token))
        .await
        .err()
        .expect("refused");
    assert!(
        format!("{error:#}").contains("certificate changed"),
        "{error:#}"
    );

    let error = connect_app(port, None, NetworkHello::Token("made up".into()))
        .await
        .err()
        .expect("refused");
    assert!(format!("{error:#}").contains("isn't paired"), "{error:#}");
}

#[tokio::test(flavor = "multi_thread")]
async fn revoking_a_device_closes_its_connections() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let port = listen(&server, &mut client, THIS_NETWORK).await;
    let offer = create_pairing(&mut client).await;
    let paired = connect_app(port, None, pair(&offer.code))
        .await
        .expect("paired");
    let (device, token) = (paired.device.clone(), paired.token.clone().expect("token"));
    let (connection, events) = take_events(paired);
    assert!(connection.request(Request::ServerStatus).await.is_ok());

    assert_eq!(
        client
            .ok(Request::Network(NetworkRequest::Revoke(device)))
            .await,
        Response::Ok
    );
    tokio::time::timeout(TIMEOUT, events)
        .await
        .expect("its connection closes")
        .expect("events");
    assert!(status(&mut client).await.devices.is_empty());
    assert!(
        connect_app(port, None, NetworkHello::Token(token))
            .await
            .is_err()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn devices_unused_for_30_days_pair_again() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let port = listen(&server, &mut client, THIS_NETWORK).await;
    let offer = create_pairing(&mut client).await;
    let paired = connect_app(port, None, pair(&offer.code))
        .await
        .expect("paired");
    let (device, token) = (paired.device.clone(), paired.token.clone().expect("token"));
    paired.connection.close();
    drop(paired);
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let shown: Option<Device> = server
            .handle
            .on_server({
                let device = device.clone();
                move |server| server.network_for_test().device_for_test(&device)
            })
            .await;
        if shown.is_some_and(|shown| !shown.connected) {
            break;
        }
        assert!(Instant::now() < deadline, "the device stays connected");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let long_ago = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("time")
        .as_millis() as u64
        - DEVICE_UNUSED_LIMIT_MS
        - 60_000;
    server
        .handle
        .on_server(move |server| {
            server
                .network_for_test()
                .set_last_seen_for_test(&device, long_ago)
        })
        .await;
    let error = connect_app(port, None, NetworkHello::Token(token))
        .await
        .err()
        .expect("refused");
    assert!(format!("{error:#}").contains("30 days"), "{error:#}");
    assert!(status(&mut client).await.devices.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn apps_over_ssh_get_a_token_for_their_network_route() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let port = listen(&server, &mut client, THIS_NETWORK).await;
    let fingerprint = status(&mut client).await.fingerprint;
    let issue = |current: Option<String>| NetworkRequest::IssueDeviceToken {
        name: "MacBook Pro".into(),
        current,
    };
    let grant = match network(&mut client, issue(None)).await {
        NetworkResponse::Granted(grant) => grant,
        response => panic!("unexpected response: {response:?}"),
    };
    assert_eq!(grant.fingerprint, fingerprint);
    let token = grant.token.clone().expect("a token");
    // The one it holds still works, so it keeps it.
    assert_eq!(
        network(&mut client, issue(Some(token.clone()))).await,
        NetworkResponse::Granted(DeviceGrant {
            token: None,
            ..grant.clone()
        })
    );
    let connected = connect_app(port, Some(&fingerprint), NetworkHello::Token(token))
        .await
        .expect("its token lets it in");
    assert_eq!(connected.device, grant.device);
    let (connection, _events) = take_events(connected);
    assert!(connection.request(Request::ServerStatus).await.is_ok());
}

type Socket = async_tungstenite::WebSocketStream<
    async_tungstenite::tokio::TokioAdapter<tokio::net::TcpStream>,
>;

async fn websocket(
    port: u16,
    origin: Option<&str>,
    path: &str,
    headers: &[(&'static str, &str)],
) -> Result<Socket, async_tungstenite::tungstenite::Error> {
    let mut request = format!("ws://127.0.0.1:{port}{path}")
        .into_client_request()
        .expect("a request");
    if let Some(origin) = origin {
        request
            .headers_mut()
            .insert("Origin", origin.parse().expect("a header"));
    }
    for (name, value) in headers {
        request
            .headers_mut()
            .insert(*name, value.parse().expect("a header"));
    }
    let stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connects");
    async_tungstenite::tokio::client_async(request, stream)
        .await
        .map(|(socket, _)| socket)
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

/// A device token for a new device, issued over the server's socket.
async fn issue_token(client: &mut TestClient) -> String {
    let request = NetworkRequest::IssueDeviceToken {
        name: "MacBook Pro".into(),
        current: None,
    };
    match network(client, request).await {
        NetworkResponse::Granted(grant) => grant.token.expect("a token"),
        response => panic!("unexpected response: {response:?}"),
    }
}

/// Connects as the app does to the server a route found, sending `first_requests` along.
async fn connect_by_route(
    address: &str,
    machine_id: &str,
    fingerprint: &str,
    credential: Credential,
    first_requests: Vec<Request>,
) -> anyhow::Result<NetworkConnection> {
    connect_route(
        &tokio::runtime::Handle::current(),
        address,
        machine_id,
        fingerprint,
        credential,
        ClientKind::App,
        "0.0.0-test".into(),
        first_requests,
    )
    .await
}

fn refused_with(
    result: Result<impl Sized, async_tungstenite::tungstenite::Error>,
    status: u16,
) -> bool {
    matches!(
        result,
        Err(async_tungstenite::tungstenite::Error::Http(response)) if response.status() == status
    )
}

async fn send_json<S>(socket: &mut S, message: &impl serde::Serialize)
where
    S: futures::Sink<Message> + Unpin,
    S::Error: std::fmt::Debug,
{
    let text = serde_json::to_string(message).expect("encodes");
    socket.send(Message::text(text)).await.expect("sends");
}

async fn receive_json<T: serde::de::DeserializeOwned, S>(socket: &mut S) -> T
where
    S: futures::Stream<Item = Result<Message, async_tungstenite::tungstenite::Error>> + Unpin,
{
    loop {
        let message = tokio::time::timeout(TIMEOUT, socket.next())
            .await
            .expect("a message in time")
            .expect("a message")
            .expect("a message");
        match message {
            Message::Text(text) => return serde_json::from_str(&text).expect("decodes"),
            Message::Binary(bytes) => return serde_json::from_slice(&bytes).expect("decodes"),
            _ => {}
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn browsers_connect_over_a_websocket_from_agent_1lc_uz_only() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let port = listen(&server, &mut client, BROWSERS).await;
    let origin = Some("https://agent.1lc.uz");

    assert!(refused_with(
        websocket(port, None, "/connect", &[]).await,
        403
    ));
    assert!(refused_with(
        websocket(port, Some("https://example.com"), "/connect", &[]).await,
        403
    ));
    // Any other path is a page's, which takes the pages' token.
    assert!(refused_with(
        websocket(port, origin, "/other", &[]).await,
        403
    ));

    let offer = create_pairing(&mut client).await;
    assert!(offer.address.starts_with("127.0.0.1:"));
    let mut socket = websocket(
        port,
        origin,
        "/connect",
        &[("Tailscale-User-Login", "dana@example.com")],
    )
    .await
    .expect("let in");
    // The link's secret works as the code does.
    send_json(
        &mut socket,
        &NetworkHello::Pair {
            code: offer.secret.clone(),
            name: "Safari on iPhone".into(),
            kind: DeviceKind::Browser,
        },
    )
    .await;
    let device = match receive_json(&mut socket).await {
        NetworkWelcome::Accepted {
            device,
            token: Some(_),
        } => device,
        welcome => panic!("unexpected welcome: {welcome:?}"),
    };
    // Then the same messages as the socket's, one in each WebSocket message.
    handshake(&mut socket).await;
    send_json(
        &mut socket,
        &ClientMessage::Request {
            id: 1,
            request: Request::ServerStatus,
        },
    )
    .await;
    let answer: ServerMessage = loop {
        let message: ServerMessage = receive_json(&mut socket).await;
        if matches!(message, ServerMessage::Response { .. }) {
            break message;
        }
    };
    assert!(matches!(
        answer,
        ServerMessage::Response {
            id: 1,
            result: Ok(Response::ServerStatus(_))
        }
    ));
    let listed = status(&mut client).await;
    let listed = listed
        .devices
        .iter()
        .find(|listed| listed.id == device)
        .expect("listed");
    assert_eq!(listed.kind, DeviceKind::Browser);
    assert_eq!(listed.route, Some(DeviceRoute::Tailscale));
    assert!(listed.connected);

    // With Browsers off, a page can't connect even with its token.
    let port_after = listen(&server, &mut client, THIS_NETWORK).await;
    assert!(refused_with(
        websocket(port_after, origin, "/connect", &[]).await,
        403
    ));
}

/// Sends a request without waiting for its answer.
async fn send(client: &mut TestClient, request: NetworkRequest) -> u64 {
    let id = client.next_id;
    client.next_id += 1;
    write_message(
        &mut client.writer,
        &ClientMessage::Request {
            id,
            request: Request::Network(request),
        },
    )
    .await
    .expect("request");
    id
}

async fn response(client: &mut TestClient, id: u64) -> Result<Response, ErrorResponse> {
    tokio::time::timeout(TIMEOUT, async {
        loop {
            match client.next_message().await {
                ServerMessage::Response {
                    id: response_id,
                    result,
                } if response_id == id => return result,
                ServerMessage::Event(event) => client.apply(event),
                message => panic!("unexpected message: {message:?}"),
            }
        }
    })
    .await
    .expect("timed out waiting for a response")
}

mod account_access;
mod app_calls;
mod one_flight;
mod pages;
mod relay;
mod routes;
mod tailscale;

/// A server that stopped keeps its clients, on its socket and over the network, connected until
/// whoever listens for them lets go: one cut off sooner connects again to the server that's
/// going. What was asked last is answered all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_servers_clients_stay_until_let_go() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let port = listen(&server, &mut client, THIS_NETWORK).await;
    let offer = create_pairing(&mut client).await;
    let paired = connect_app(port, None, pair(&offer.code))
        .await
        .expect("the code lets it in");
    let (device, mut events) = take_events(paired);

    let held = server.handle.hold_clients().expect("held");
    let stopped = device.request(Request::Shutdown).await;
    assert_eq!(stopped.expect("answered"), Response::Ok);
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!events.is_finished());
    let mut rest = Vec::new();
    let local = tokio::io::AsyncReadExt::read_to_end(&mut client.reader, &mut rest);
    let mut local = std::pin::pin!(local);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut local)
            .await
            .is_err(),
        "the socket's client was cut off"
    );

    drop(held);
    tokio::time::timeout(TIMEOUT, async {
        local.await.expect("reads to the end");
        (&mut events).await.expect("the device's events end");
    })
    .await
    .expect("both are let go");
}
