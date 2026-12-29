//! Native WebSocket client for Cloud Relay routes (`wss://t-<id>.1lc.uz/connect`).
//!
//! Unlike LAN/Tailscale connections (which pin the server's self-signed TLS certificate), a
//! Cloud Relay route terminates TLS at Cloudflare's edge with a standard WebPKI certificate
//! verified against the OS root store (`http_client_tls::tls_config()`), then runs the exact
//! same WebSocket protocol as browsers (`agentz_server/src/network/websocket.rs`): the server
//! says who it is as the socket opens, and the device's hello, the protocol's and the first
//! requests follow in one flight, compressed after the welcome. The bare protocol, which
//! reaches servers of any version, asks who it is and waits for each answer, as before.

use std::sync::Arc;
use std::time::Duration;

use agentz_protocol::network::{NetworkHello, NetworkWelcome, ServerIdentity, WEB_APP_ORIGIN};
use agentz_protocol::{ClientKind, MAX_FRAME_SIZE, Request};
use anyhow::{Context as _, Result, anyhow, bail};
use async_tungstenite::WebSocketStream;
use async_tungstenite::tokio::TokioAdapter;
use async_tungstenite::tungstenite::Message;
use async_tungstenite::tungstenite::client::IntoClientRequest as _;
use async_tungstenite::tungstenite::http::HeaderValue;
use async_tungstenite::tungstenite::protocol::WebSocketConfig;
use futures::StreamExt as _;
use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

use crate::network::NetworkConnection;
use crate::{Connection, Handshake, Started, tcp, web_address};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// How much a side can have in flight between the WebSocket and the protocol.
pub const BRIDGE_BUFFER: usize = 1 << 16;

type WsStream<S> = WebSocketStream<TokioAdapter<S>>;

/// Connects to a machine over its Cloud Relay WebSocket hostname, a `tailscale serve` name (or
/// `ws://127.0.0.1:<port>` in tests): the server says who it is as the socket opens, and once it's `machine_id`, the
/// device's `hello` (the account's access over Cloud Relay, a device token elsewhere), the
/// protocol's hello and `first_requests` go in one flight. `hello` is worked out while the
/// socket opens (the account's access is fetched from the Worker meanwhile).
pub async fn connect_relay(
    runtime: &tokio::runtime::Handle,
    address: &str,
    machine_id: &str,
    hello: impl Future<Output = Result<NetworkHello>>,
    client_kind: ClientKind,
    client_version: String,
    first_requests: Vec<Request>,
) -> Result<NetworkConnection> {
    let url = web_address::identity_first_url(address)?;
    let reach = async {
        let (mut socket, host) = open(&url).await?;
        match recv_welcome(&mut socket).await? {
            NetworkWelcome::Server(identity) if identity.machine_id == machine_id => {}
            NetworkWelcome::Server(identity) => {
                bail!("{host} is another machine's server ({})", identity.name)
            }
            NetworkWelcome::Refused(reason) => bail!("{reason}"),
            _ => bail!("the server didn't say who it is"),
        }
        anyhow::Ok(socket)
    };
    let (socket, hello) = futures::future::try_join(reach, hello).await?;
    let stream = bridge(runtime, socket);
    let Started {
        connection,
        events,
        first_responses,
        device,
    } = Connection::start(
        runtime,
        stream,
        Handshake {
            device: Some(hello),
            compress: true,
            first_requests,
            ..Handshake::new(client_kind, client_version, crate::REMOTE_WELCOME_TIMEOUT)
        },
    )
    .await?;
    let (device, token) = device.context("the server didn't let the device in")?;
    Ok(NetworkConnection {
        connection,
        events,
        device,
        token,
        fingerprint: String::new(),
        first_responses,
    })
}

/// Bare-protocol version of [`connect_relay`] for server updates over Cloud Relay: it asks
/// who the server is and waits for each answer, which a server of any version gives.
pub async fn connect_bare_relay(
    runtime: &tokio::runtime::Handle,
    address: &str,
    machine_id: &str,
    hello: NetworkHello,
    client_kind: ClientKind,
    client_version: String,
) -> Result<crate::bare::BareConnection> {
    let url = web_address::connect_url(address)?;
    let (mut socket, host) = open(&url).await?;
    let identity = ws_identify(&mut socket).await?;
    if identity.machine_id != machine_id {
        bail!("{host} is another machine's server ({})", identity.name);
    }
    send_json(&mut socket, &hello).await?;
    match recv_welcome(&mut socket).await? {
        NetworkWelcome::Accepted { .. } => {}
        NetworkWelcome::Refused(reason) => bail!("{reason}"),
        _ => bail!("the server didn't answer our login"),
    }
    let stream = bridge(runtime, socket);
    crate::bare::BareConnection::new(
        stream,
        client_kind,
        client_version,
        crate::REMOTE_WELCOME_TIMEOUT,
    )
    .await
}

/// A WebSocket that's either plain (tests, loopback) or over TLS.
type Socket = WebSocketStream<TokioAdapter<Box<dyn crate::ByteStream>>>;

/// Opens the WebSocket at `url`: over TLS checked against the system's roots for `wss`.
async fn open(url: &str) -> Result<(Socket, String)> {
    let (scheme, rest) = url
        .split_once("://")
        .with_context(|| format!("invalid relay URL {url}"))?;
    let authority = rest.split(['/', '?']).next().unwrap_or("");
    let (host, port) = split_host_port(authority, if scheme == "wss" { 443 } else { 80 })?;

    let tcp = tokio::time::timeout(CONNECT_TIMEOUT, tcp::connect((host.as_str(), port)))
        .await
        .map_err(|_| anyhow!("connecting to {host} timed out"))?
        .with_context(|| format!("connecting to {host}:{port}"))?;
    tcp.set_nodelay(true).ok();

    let mut request = url
        .into_client_request()
        .context("building relay request")?;
    request
        .headers_mut()
        .insert("Origin", HeaderValue::from_static(WEB_APP_ORIGIN));
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME_SIZE))
        .max_frame_size(Some(MAX_FRAME_SIZE));

    let stream: Box<dyn crate::ByteStream> = if scheme == "wss" {
        let server_name =
            ServerName::try_from(host.clone()).with_context(|| format!("invalid host {host}"))?;
        let connector = tokio_rustls::TlsConnector::from(Arc::new(http_client_tls::tls_config()));
        let tls = tokio::time::timeout(CONNECT_TIMEOUT, connector.connect(server_name, tcp))
            .await
            .map_err(|_| anyhow!("TLS handshake with {host} timed out"))?
            .with_context(|| format!("TLS handshake with {host}"))?;
        Box::new(tls)
    } else {
        Box::new(tcp)
    };
    let (socket, _) = tokio::time::timeout(
        CONNECT_TIMEOUT,
        async_tungstenite::tokio::client_async_with_config(request, stream, Some(config)),
    )
    .await
    .map_err(|_| anyhow!("WebSocket handshake with {host} timed out"))?
    .with_context(|| format!("WebSocket handshake with {host}"))?;
    Ok((socket, host))
}

/// Carries the protocol's frames over the WebSocket, one binary message each, on the
/// runtime; the returned stream is the protocol's end.
fn bridge(runtime: &tokio::runtime::Handle, socket: Socket) -> tokio::io::DuplexStream {
    let (protocol_end, bridge_end) = tokio::io::duplex(BRIDGE_BUFFER);
    runtime.spawn(async move {
        if let Err(error) = carry_frames(socket, bridge_end).await {
            log::debug!("relay WebSocket bridge ended: {error:#}");
        }
    });
    protocol_end
}

/// Turns the protocol's frames, read from `bridge_end`, into the WebSocket's messages, one
/// each with no length, and back, until either side ends. The server's side runs it too.
pub async fn carry_frames<S>(socket: WsStream<S>, bridge_end: tokio::io::DuplexStream) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (mut from_protocol, mut to_protocol) = tokio::io::split(bridge_end);
    let (mut sink, mut messages) = socket.split();
    let incoming = async {
        while let Some(body) = next_body(&mut messages).await? {
            let length = u32::try_from(body.len()).context("a message's length")?;
            to_protocol.write_all(&length.to_le_bytes()).await?;
            to_protocol.write_all(&body).await?;
        }
        anyhow::Ok(())
    };
    let outgoing = async {
        loop {
            let mut length = [0; 4];
            if from_protocol.read_exact(&mut length).await.is_err() {
                break;
            }
            let length = u32::from_le_bytes(length) as usize;
            anyhow::ensure!(length <= MAX_FRAME_SIZE, "a frame over the limit");
            let mut body = vec![0; length];
            from_protocol.read_exact(&mut body).await?;
            sink.send(Message::binary(body)).await?;
        }
        if let Err(error) = sink.close(None).await {
            log::debug!("closing the WebSocket: {error}");
        }
        anyhow::Ok(())
    };
    tokio::select! {
        ended = incoming => ended,
        ended = outgoing => ended,
    }
}

/// Which server serves browsers at `address`, asked as a page at agent.1lc.uz would connect.
pub async fn identify(address: &str) -> Result<ServerIdentity> {
    let (mut socket, _) = open(&web_address::connect_url(address)?).await?;
    let identity = ws_identify(&mut socket).await;
    socket.close(None).await.ok();
    identity
}

async fn ws_identify<S>(socket: &mut WsStream<S>) -> Result<ServerIdentity>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    send_json(socket, &NetworkHello::Identify).await?;
    match recv_welcome(socket).await? {
        NetworkWelcome::Server(identity) => Ok(identity),
        NetworkWelcome::Refused(reason) => bail!("{reason}"),
        _ => bail!("the server didn't say who it is"),
    }
}

pub async fn send_json<S, T>(socket: &mut WsStream<S>, value: &T) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
    T: serde::Serialize,
{
    let text = serde_json::to_string(value)?;
    socket.send(Message::Text(text.into())).await?;
    Ok(())
}

async fn recv_welcome<S>(socket: &mut WsStream<S>) -> Result<NetworkWelcome>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let body = tokio::time::timeout(CONNECT_TIMEOUT, next_body(socket))
        .await
        .map_err(|_| anyhow!("the server didn't answer"))??
        .context("the server closed the connection")?;
    serde_json::from_slice(&body).context("decoding server welcome")
}

/// The next message's bytes, skipping pings and pongs; `None` once it's closed.
pub async fn next_body<S>(messages: &mut S) -> Result<Option<Vec<u8>>>
where
    S: futures::Stream<Item = std::result::Result<Message, async_tungstenite::tungstenite::Error>>
        + Unpin,
{
    while let Some(message) = messages.next().await {
        match message? {
            Message::Text(text) => return Ok(Some(text.as_bytes().to_vec())),
            Message::Binary(bytes) => return Ok(Some(bytes.to_vec())),
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
            Message::Close(_) => return Ok(None),
        }
    }
    Ok(None)
}

fn split_host_port(authority: &str, default_port: u16) -> Result<(String, u16)> {
    if let Some(rest) = authority.strip_prefix('[') {
        let (host, tail) = rest
            .split_once(']')
            .with_context(|| format!("invalid IPv6 host {authority}"))?;
        let port = match tail.strip_prefix(':') {
            Some(p) => p.parse().with_context(|| format!("invalid port {p}"))?,
            None => default_port,
        };
        return Ok((host.to_string(), port));
    }
    if let Some((host, port_str)) = authority.rsplit_once(':')
        && !host.is_empty()
        && port_str.chars().all(|c| c.is_ascii_digit())
    {
        let port = port_str
            .parse()
            .with_context(|| format!("invalid port {port_str}"))?;
        return Ok((host.to_string(), port));
    }
    if authority.is_empty() {
        bail!("missing relay host");
    }
    Ok((authority.to_string(), default_port))
}
