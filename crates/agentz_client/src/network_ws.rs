//! Native WebSocket client for Cloud Relay routes (`wss://t-<id>.1lc.uz/connect`).
//!
//! Unlike LAN/Tailscale connections (which pin the server's self-signed TLS certificate), a
//! Cloud Relay route terminates TLS at Cloudflare's edge with a standard WebPKI certificate
//! verified against the OS root store (`http_client_tls::tls_config()`), then runs the exact
//! same JSON-frame WebSocket protocol as browsers (`agentz_server/src/network/websocket.rs`).

use std::sync::Arc;
use std::time::Duration;

use agentz_protocol::network::{
    DeviceId, NetworkHello, NetworkWelcome, ServerIdentity, WEB_APP_ORIGIN,
};
use agentz_protocol::{ClientKind, MAX_FRAME_SIZE};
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
use tokio::net::TcpStream;

use crate::network::NetworkConnection;
use crate::{Connection, web_address};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const BRIDGE_BUFFER: usize = 1 << 16;

type WsStream<S> = WebSocketStream<TokioAdapter<S>>;

/// Connects to a machine over its Cloud Relay WebSocket hostname, a `tailscale serve` name (or
/// `ws://127.0.0.1:<port>` in tests), verifies its `machine_id` before sending `hello` (the
/// account's access over Cloud Relay, a device token elsewhere), and runs the normal agentZ
/// protocol over the bridged stream.
pub async fn connect_relay(
    runtime: &tokio::runtime::Handle,
    address: &str,
    machine_id: &str,
    hello: NetworkHello,
    client_kind: ClientKind,
    client_version: String,
) -> Result<NetworkConnection> {
    let url = web_address::connect_url(address)?;
    let (stream, device, granted_token) =
        connect_ws_and_authenticate(runtime, &url, machine_id, hello).await?;
    let (connection, events) = Connection::new(
        runtime,
        stream,
        client_kind,
        client_version,
        crate::REMOTE_WELCOME_TIMEOUT,
    )
    .await?;
    Ok(NetworkConnection {
        connection,
        events,
        device,
        token: granted_token,
        fingerprint: String::new(),
    })
}

/// Bare-protocol version of [`connect_relay`] for server updates over Cloud Relay.
pub async fn connect_bare_relay(
    runtime: &tokio::runtime::Handle,
    address: &str,
    machine_id: &str,
    hello: NetworkHello,
    client_kind: ClientKind,
    client_version: String,
) -> Result<crate::bare::BareConnection> {
    let url = web_address::connect_url(address)?;
    let (stream, _, _) = connect_ws_and_authenticate(runtime, &url, machine_id, hello).await?;
    crate::bare::BareConnection::new(
        stream,
        client_kind,
        client_version,
        crate::REMOTE_WELCOME_TIMEOUT,
    )
    .await
}

async fn connect_ws_and_authenticate(
    runtime: &tokio::runtime::Handle,
    url: &str,
    machine_id: &str,
    hello: NetworkHello,
) -> Result<(tokio::io::DuplexStream, DeviceId, Option<String>)> {
    let (scheme, rest) = url
        .split_once("://")
        .with_context(|| format!("invalid relay URL {url}"))?;
    let authority = rest.split('/').next().unwrap_or("");
    let (host, port) = split_host_port(authority, if scheme == "wss" { 443 } else { 80 })?;

    let tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((host.as_str(), port)))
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

    if scheme == "wss" {
        let server_name =
            ServerName::try_from(host.clone()).with_context(|| format!("invalid host {host}"))?;
        let connector = tokio_rustls::TlsConnector::from(Arc::new(http_client_tls::tls_config()));
        let tls = tokio::time::timeout(CONNECT_TIMEOUT, connector.connect(server_name, tcp))
            .await
            .map_err(|_| anyhow!("TLS handshake with {host} timed out"))?
            .with_context(|| format!("TLS handshake with {host}"))?;
        let (socket, _) = tokio::time::timeout(
            CONNECT_TIMEOUT,
            async_tungstenite::tokio::client_async_with_config(request, tls, Some(config)),
        )
        .await
        .map_err(|_| anyhow!("WebSocket handshake with {host} timed out"))?
        .with_context(|| format!("WebSocket handshake with {host}"))?;
        finish_ws_auth(runtime, socket, &host, machine_id, hello).await
    } else {
        let (socket, _) = tokio::time::timeout(
            CONNECT_TIMEOUT,
            async_tungstenite::tokio::client_async_with_config(request, tcp, Some(config)),
        )
        .await
        .map_err(|_| anyhow!("WebSocket handshake with {host} timed out"))?
        .with_context(|| format!("WebSocket handshake with {host}"))?;
        finish_ws_auth(runtime, socket, &host, machine_id, hello).await
    }
}

async fn finish_ws_auth<S>(
    runtime: &tokio::runtime::Handle,
    mut socket: WsStream<S>,
    host: &str,
    machine_id: &str,
    hello: NetworkHello,
) -> Result<(tokio::io::DuplexStream, DeviceId, Option<String>)>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let identity = ws_identify(&mut socket).await?;
    if identity.machine_id != machine_id {
        bail!("{host} is another machine's server ({})", identity.name);
    }
    send_json(&mut socket, &hello).await?;
    let welcome = recv_welcome(&mut socket).await?;
    let (device, granted_token) = match welcome {
        NetworkWelcome::Accepted { device, token } => (device, token),
        NetworkWelcome::Refused(reason) => bail!("{reason}"),
        _ => bail!("the server didn't answer our login"),
    };

    let (protocol_end, bridge_end) = tokio::io::duplex(BRIDGE_BUFFER);
    runtime.spawn(async move {
        let (mut from_protocol, mut to_protocol) = tokio::io::split(bridge_end);
        let (mut sink, mut messages) = socket.split();
        let incoming = async {
            while let Some(body) = next_body(&mut messages).await? {
                let length = u32::try_from(body.len()).context("frame length")?;
                to_protocol.write_all(&length.to_le_bytes()).await?;
                to_protocol.write_all(&body).await?;
            }
            anyhow::Ok(())
        };
        let outgoing = async {
            loop {
                let mut header = [0u8; 4];
                match from_protocol.read_exact(&mut header).await {
                    Ok(_) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => break,
                    Err(error) => return Err(error.into()),
                }
                let length = u32::from_le_bytes(header) as usize;
                if length > MAX_FRAME_SIZE {
                    bail!("outgoing frame exceeds limit");
                }
                let mut body = vec![0u8; length];
                from_protocol.read_exact(&mut body).await?;
                let text = String::from_utf8(body).context("protocol frame isn't UTF-8")?;
                sink.send(Message::Text(text.into())).await?;
            }
            if let Err(error) = sink.close(None).await {
                log::debug!("closing relay WebSocket sink: {error}");
            }
            anyhow::Ok(())
        };
        let result = tokio::select! {
            result = incoming => result,
            result = outgoing => result,
        };
        if let Err(error) = result {
            log::debug!("relay WebSocket bridge ended: {error:#}");
        }
    });

    Ok((protocol_end, device, granted_token))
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

async fn send_json<S, T>(socket: &mut WsStream<S>, value: &T) -> Result<()>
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

async fn next_body<S>(messages: &mut S) -> Result<Option<Vec<u8>>>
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
