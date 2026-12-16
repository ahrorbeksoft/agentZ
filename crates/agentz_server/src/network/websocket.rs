//! Browsers: HTTP upgraded to a WebSocket at `/connect`, let in only from pages at
//! `https://agent.1lc.uz` and only while Browsers is on. Each WebSocket message carries one
//! frame's body, with no length: first the device's hello and the server's answer, then the
//! same frames as the socket's, binary (compressed ones aren't text). Asked with
//! [`IDENTITY_FIRST_QUERY`], the server says who it is as the socket opens, so the device
//! sends its hello and everything after it at once. What comes through Cloud Relay gets in
//! only with the account's short-lived access (`account_access.rs`).

use agentz_protocol::MAX_FRAME_SIZE;
use agentz_protocol::network::{
    DeviceId, DeviceRoute, IDENTITY_FIRST_QUERY, NetworkHello, NetworkWelcome, WEB_APP_ORIGIN,
};
use anyhow::{Context as _, Result, anyhow, bail};
use async_tungstenite::tungstenite::Message;
use async_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use async_tungstenite::tungstenite::http::StatusCode;
use async_tungstenite::tungstenite::protocol::WebSocketConfig;
use futures::{SinkExt as _, StreamExt as _};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

use super::Network;
use super::account_access::AccessClaims;
use super::listener::{HELLO_TIMEOUT, serve_device};

/// The path browsers connect at.
pub(crate) const CONNECT_PATH: &str = "/connect";
/// What `tailscale serve` adds to a request from a tailnet user it hands over.
const TAILSCALE_USER_HEADER: &str = "Tailscale-User-Login";
/// What Cloudflare Tunnel adds to a request arriving through Cloud Relay.
const CF_RAY_HEADER: &str = "cf-ray";
/// How much a device can have in flight between the WebSocket and the protocol.
const BRIDGE_BUFFER: usize = 1 << 16;
/// Why a hello over Cloud Relay other than the account's access is refused.
const RELAY_TAKES_ACCOUNTS: &str = "Over Cloud Relay, only devices signed in to the agentZ \
                                    account it's linked to get in. Sign in to reach it.";
/// How long a refused device's last messages are read, so its socket closes cleanly and the
/// refusal reaches it rather than a reset: it sent its first requests behind its hello.
pub(super) const DRAIN_TIMEOUT: Duration = Duration::from_secs(2);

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
    let mut identity_first = false;
    let check = |request: &Request, response: Response| {
        identity_first = request
            .uri()
            .query()
            .is_some_and(|query| query.split('&').any(|part| part == IDENTITY_FIRST_QUERY));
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
    // `tailscale serve` names the tailnet user only on what it hands over to 127.0.0.1. What
    // `cloudflared` hands over there came from anywhere on the internet with whatever headers
    // it chose, a Tailscale login among them, so Cloudflare's mark wins.
    let tailscale_user = tailscale_user.filter(|_| loopback && !via_cloudflare_relay);
    let route = match (loopback, via_cloudflare_relay, tailscale_user.is_some()) {
        (false, _, _) => DeviceRoute::ThisNetwork,
        (true, true, _) => DeviceRoute::Relay,
        (true, false, true) => DeviceRoute::Tailscale,
        (true, false, false) => DeviceRoute::ThisMachine,
    };

    if identity_first {
        let identity = server_identity(&network);
        let starting = matches!(identity, NetworkWelcome::Refused(_));
        send_json(&mut socket, &identity).await?;
        if starting {
            close_and_drain(socket).await;
            bail!("refused: the server is starting");
        }
    }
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
        send_json(&mut socket, &server_identity(&network)).await?;
    };
    let admitted = match (hello, tailscale_user) {
        (NetworkHello::AccountAccess(credential), _) => network
            .verify_access(&credential)
            .map(Admitted::Account)
            .map_err(|refusal| refusal.message()),
        // The one route open to the internet takes no long-lived token, which a device may
        // have had copied out: only the account's short-lived access.
        (_, _) if route == DeviceRoute::Relay => Err(RELAY_TAKES_ACCOUNTS.to_string()),
        (NetworkHello::Tailnet { name, kind }, Some(login)) => {
            let peer = std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);
            network
                .admit_tailnet(peer, Some(login), name, kind)
                .await
                .map(Admitted::Device)
        }
        (hello, _) => network.admit(hello).map(Admitted::Device),
    };
    let welcome = match &admitted {
        Ok(Admitted::Device((device, token))) => NetworkWelcome::Accepted {
            device: device.clone(),
            token: token.clone(),
        },
        Ok(Admitted::Account(claims)) => NetworkWelcome::Accepted {
            device: Network::access_device(claims),
            token: None,
        },
        Err(reason) => {
            send_json(&mut socket, &NetworkWelcome::Refused(reason.clone())).await?;
            close_and_drain(socket).await;
            bail!("refused: {reason}");
        }
    };
    send_json(&mut socket, &welcome).await?;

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
                sink.send(Message::binary(body)).await?;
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
    let serve = async move {
        match admitted {
            Ok(Admitted::Device((device, _))) => {
                serve_device(&network, &device, route, protocol_end).await;
            }
            Ok(Admitted::Account(claims)) => {
                network.serve_access(claims, route, protocol_end).await;
            }
            Err(_) => {}
        }
    };
    tokio::join!(bridge, serve);
    Ok(())
}

/// Who a hello let in.
enum Admitted {
    /// A device paired with the machine, by its id and its new token after pairing.
    Device((DeviceId, Option<String>)),
    /// A device of the account Cloud Relay is linked to.
    Account(AccessClaims),
}

/// Which server this is, or that it isn't ready to say.
fn server_identity(network: &Network) -> NetworkWelcome {
    match network.server_identity() {
        Some(identity) => NetworkWelcome::Server(identity),
        None => NetworkWelcome::Refused("The server is starting.".into()),
    }
}

/// Closes a refused device's socket, reading what it sent meanwhile until it closes too.
async fn close_and_drain<S>(mut socket: async_tungstenite::WebSocketStream<S>)
where
    S: futures::AsyncRead + futures::AsyncWrite + Unpin,
{
    if let Err(error) = socket.close(None).await {
        log::debug!("closing a refused device's socket: {error}");
    }
    let drained = tokio::time::timeout(DRAIN_TIMEOUT, async {
        while let Some(Ok(_)) = socket.next().await {}
    })
    .await;
    if drained.is_err() {
        log::debug!("a refused device kept its socket open");
    }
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
