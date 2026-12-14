//! Browsers: HTTP upgraded to a WebSocket at `/connect`, let in only from pages at
//! `https://agent.1lc.uz` and only while Browsers is on. Each WebSocket message carries one
//! frame's JSON, with no length: first the device's hello and the server's answer, then the
//! same messages as the socket's.

use agentz_protocol::MAX_FRAME_SIZE;
use agentz_protocol::network::{DeviceRoute, NetworkHello, NetworkWelcome, WEB_APP_ORIGIN};
use anyhow::{Context as _, Result, anyhow, bail};
use async_tungstenite::tungstenite::Message;
use async_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use async_tungstenite::tungstenite::http::StatusCode;
use async_tungstenite::tungstenite::protocol::WebSocketConfig;
use futures::{SinkExt as _, StreamExt as _};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

use super::Network;
use super::listener::{HELLO_TIMEOUT, serve_device};

/// The path browsers connect at.
pub(crate) const CONNECT_PATH: &str = "/connect";
/// What `tailscale serve` adds to a request from a tailnet user it hands over.
const TAILSCALE_USER_HEADER: &str = "Tailscale-User-Login";
/// What Cloudflare Tunnel adds to a request arriving through Cloud Relay.
const CF_RAY_HEADER: &str = "cf-ray";
/// How much a device can have in flight between the WebSocket and the protocol.
const BRIDGE_BUFFER: usize = 1 << 16;

#[allow(
    clippy::result_large_err,
    reason = "tungstenite's handshake callback refuses with its own response"
)]
pub(super) async fn serve(
    network: Network,
    stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    loopback: bool,
) -> Result<()> {
    let browsers = network.settings().browsers;
    let mut tailscale_user: Option<String> = None;
    let mut via_cloudflare_relay = false;
    let check = |request: &Request, response: Response| {
        tailscale_user = request
            .headers()
            .get(TAILSCALE_USER_HEADER)
            .and_then(|login| login.to_str().ok())
            .map(str::to_string);
        via_cloudflare_relay = request.headers().contains_key(CF_RAY_HEADER);
        check_request(request, browsers).map(|()| response)
    };
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME_SIZE))
        .max_frame_size(Some(MAX_FRAME_SIZE));
    let mut socket = tokio::time::timeout(
        HELLO_TIMEOUT,
        async_tungstenite::tokio::accept_hdr_async_with_config(stream, check, Some(config)),
    )
    .await
    .context("its request timed out")?
    .context("refused its request")?;
    // `tailscale serve` names the tailnet user only on what it hands over to 127.0.0.1.
    let tailscale_user = tailscale_user.filter(|_| loopback);
    let route = match (loopback, tailscale_user.is_some(), via_cloudflare_relay) {
        (false, _, _) => DeviceRoute::ThisNetwork,
        (true, true, _) => DeviceRoute::Tailscale,
        (true, false, true) => DeviceRoute::Relay,
        (true, false, false) => DeviceRoute::ThisMachine,
    };

    // Asked which server this is first (another server finding the tailnet's servers for a
    // browser), it says, and waits for the hello.
    let hello = loop {
        let hello = tokio::time::timeout(HELLO_TIMEOUT, next_body(&mut socket))
            .await
            .context("it didn't say who it is")??
            .context("it closed the connection")?;
        let hello: NetworkHello = serde_json::from_slice(&hello).context("decoding its hello")?;
        if hello != NetworkHello::Identify {
            break hello;
        }
        let answer = match network.server_identity() {
            Some(identity) => NetworkWelcome::Server(identity),
            None => NetworkWelcome::Refused("The server is starting.".into()),
        };
        send_json(&mut socket, &answer).await?;
    };
    let admitted = match (hello, tailscale_user) {
        (NetworkHello::Tailnet { name, kind }, Some(login)) => {
            let peer = std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);
            network.admit_tailnet(peer, Some(login), name, kind).await
        }
        (hello, _) => network.admit(hello),
    };
    let (device, token) = match admitted {
        Ok(admitted) => admitted,
        Err(reason) => {
            send_json(&mut socket, &NetworkWelcome::Refused(reason.clone())).await?;
            socket.close(None).await.ok();
            bail!("refused: {reason}");
        }
    };
    send_json(
        &mut socket,
        &NetworkWelcome::Accepted {
            device: device.clone(),
            token,
        },
    )
    .await?;

    // The protocol runs on one end of a pipe; the other end turns frames into messages and
    // back. A closed WebSocket ends the protocol by ending its stream, and a protocol that
    // ends (the device revoked) drops its end, which ends the bridge.
    let (protocol_end, bridge_end) = tokio::io::duplex(BRIDGE_BUFFER);
    let bridge = async move {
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
                let text = String::from_utf8(body).context("a frame that isn't JSON")?;
                sink.send(Message::text(text)).await?;
            }
            sink.close(None).await.ok();
            anyhow::Ok(())
        };
        let ended = tokio::select! {
            ended = incoming => ended,
            ended = outgoing => ended,
        };
        if let Err(error) = ended {
            log::info!("a browser's connection ended: {error:#}");
        }
    };
    tokio::join!(bridge, serve_device(&network, &device, route, protocol_end));
    Ok(())
}

/// Lets in an upgrade at `/connect` from agent.1lc.uz alone, while Browsers is on.
#[allow(
    clippy::result_large_err,
    reason = "tungstenite's handshake callback refuses with its own response"
)]
fn check_request(request: &Request, browsers: bool) -> Result<(), ErrorResponse> {
    let refuse = |status: StatusCode, reason: &str| {
        let mut response = ErrorResponse::new(Some(reason.to_string()));
        *response.status_mut() = status;
        response
    };
    if request.uri().path() != CONNECT_PATH {
        return Err(refuse(StatusCode::NOT_FOUND, "Not found"));
    }
    if !browsers {
        return Err(refuse(
            StatusCode::FORBIDDEN,
            "Browsers are off on this machine (Settings › Sharing)",
        ));
    }
    let origin = request
        .headers()
        .get("Origin")
        .and_then(|origin| origin.to_str().ok());
    if origin != Some(WEB_APP_ORIGIN) {
        return Err(refuse(
            StatusCode::FORBIDDEN,
            "Only pages at https://agent.1lc.uz connect here",
        ));
    }
    Ok(())
}

/// The next message's bytes, skipping pings and pongs; `None` once it's closed.
pub(super) async fn next_body<S>(messages: &mut S) -> Result<Option<Vec<u8>>>
where
    S: futures::Stream<Item = Result<Message, async_tungstenite::tungstenite::Error>> + Unpin,
{
    while let Some(message) = messages.next().await {
        match message.map_err(|error| anyhow!(error))? {
            Message::Text(text) => return Ok(Some(text.as_bytes().to_vec())),
            Message::Binary(bytes) => return Ok(Some(bytes.to_vec())),
            Message::Close(_) => return Ok(None),
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
        }
    }
    Ok(None)
}

async fn send_json<S>(socket: &mut S, message: &impl serde::Serialize) -> Result<()>
where
    S: futures::Sink<Message, Error = async_tungstenite::tungstenite::Error> + Unpin,
{
    let text = serde_json::to_string(message).context("encoding a message")?;
    socket.send(Message::text(text)).await?;
    Ok(())
}
