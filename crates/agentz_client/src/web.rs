//! Reaching a server from a browser (design/network-access, "The browser"): a WebSocket to
//! `wss://<address>/connect`, which `tailscale serve` hands to the server's listener. Each
//! WebSocket message carries one frame's body, with no length. The server says who it is as
//! the socket opens; once it's the machine's, the browser sends its hello
//! ([`NetworkHello`]), the protocol's and its first requests at once, and the server answers
//! with its [`NetworkWelcome`], its welcome and the rest: one round trip after the socket
//! opens. Frames after the welcome are compressed both ways
//! (`agentz_protocol::framing::compression`; `agentz_server/src/network/websocket.rs`).
//! Pairing and the bare protocol still wait for each answer, as servers of any version take
//! them. Browsers is a switch in the machine's Settings › Sharing, and only
//! `https://agent.1lc.uz` gets in.

use std::time::Duration;

use agentz_protocol::network::{DeviceId, NetworkHello, NetworkWelcome};
use agentz_protocol::{
    ClientHello, ClientKind, ClientMessage, MessageReader, MessageWriter, PROTOCOL_VERSION,
    Request, ServerMessage, ServerWelcome,
};
use anyhow::{Context as _, Result, anyhow, bail};
use futures::channel::mpsc;
use futures::{FutureExt as _, StreamExt as _};
use serde::Serialize;
use serde::de::DeserializeOwned;
use wasm_bindgen::JsCast as _;
use wasm_bindgen::prelude::*;

mod bare;

pub use bare::{WebBareConnection, WebPairing, connect_bare, pair};

pub use crate::Refused;
use crate::web_address::{connect_url, identity_first_url};
use crate::{
    Activity, Connection, Events, Parts, Pipeline, REMOTE_WELCOME_TIMEOUT, ResponseFuture,
    Unanswered, admitted, check_welcome,
};

/// How long reaching the machine may take, before any answer.
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);

/// A connection to a server, let in as a device.
pub struct WebConnection {
    pub connection: Connection,
    pub events: Events,
    pub device: DeviceId,
    /// The new device's token, after pairing.
    pub token: Option<String>,
    /// The first requests' answers, in order.
    pub first_responses: Vec<ResponseFuture>,
}

/// Connects to the machine at `address`, checks it's the machine `machine_id` (when known)
/// before saying `hello`, and sends the protocol's hello and `first_requests` with it.
/// `hello` is worked out while the socket opens (the account's access is fetched from the
/// Worker meanwhile). `machine` names the browser in the server's list of clients.
pub async fn connect(
    address: &str,
    machine_id: Option<&str>,
    hello: impl Future<Output = Result<NetworkHello>>,
    client_version: String,
    machine: Option<String>,
    first_requests: Vec<Request>,
) -> Result<WebConnection> {
    let url = identity_first_url(address)?;
    let reach = async {
        let mut socket = Socket::open(&url)?;
        let opened = with_timeout(OPEN_TIMEOUT, socket.opened()).await;
        opened
            .ok_or_else(|| anyhow!("{address} didn't answer"))?
            .with_context(|| not_reached(address))?;
        let identity = with_timeout(REMOTE_WELCOME_TIMEOUT, socket.receive::<NetworkWelcome>())
            .await
            .ok_or_else(|| anyhow!("{address} didn't say who it is in time"))??;
        match identity {
            NetworkWelcome::Server(identity) => {
                if let Some(machine_id) = machine_id
                    && identity.machine_id != machine_id
                {
                    bail!("{address} is another machine's server ({})", identity.name);
                }
            }
            NetworkWelcome::Refused(reason) => bail!("{reason}"),
            NetworkWelcome::Accepted { .. }
            | NetworkWelcome::SyncedLogin(_)
            | NetworkWelcome::SyncStopped => bail!("the machine didn't say who it is"),
        }
        anyhow::Ok(socket)
    };
    let (mut socket, hello) = futures::future::try_join(reach, hello).await?;

    let pipeline = Pipeline::new();
    let (first_messages, first_responses) = pipeline.first(first_requests);
    let asks_first = !first_messages.is_empty();
    let mut message_writer = MessageWriter::new(true);
    socket.send(&hello)?;
    socket.send(&ClientHello {
        protocol_version: PROTOCOL_VERSION,
        client_version,
        client_kind: ClientKind::App,
        bare: false,
        machine,
        compress: true,
        over_ssh: false,
    })?;
    for message in &first_messages {
        for body in message_writer.bodies(message)? {
            socket.send_body(&body)?;
        }
    }
    let handshake = async {
        let unanswered = |error: anyhow::Error| match asks_first {
            true => error.context(Unanswered),
            false => error,
        };
        let answer = socket.receive::<NetworkWelcome>().await;
        let (device, token) = admitted(answer.map_err(unanswered)?)?;
        let welcome = socket.receive::<ServerWelcome>().await;
        anyhow::Ok((device, token, welcome.map_err(unanswered)?))
    };
    let (device, token, welcome) = with_timeout(REMOTE_WELCOME_TIMEOUT, handshake)
        .await
        .ok_or_else(|| anyhow!("{address} didn't answer in time"))??;
    check_welcome(&welcome)?;

    let (outgoing, outgoing_messages) = mpsc::unbounded::<ClientMessage>();
    let (incoming, incoming_receiver) = mpsc::unbounded();
    wasm_bindgen_futures::spawn_local(pump(
        socket,
        message_writer,
        MessageReader::new(true),
        pipeline.activity.clone(),
        outgoing_messages,
        incoming,
    ));
    let (connection, events) = Connection::from_parts(Parts {
        welcome,
        outgoing,
        incoming: incoming_receiver,
        pipeline,
    });
    Ok(WebConnection {
        connection,
        events,
        device,
        token,
        first_responses,
    })
}

/// The socket closed before it opened: nothing answers at the address, as far as a page is told.
#[derive(Debug)]
struct NotOpened(String);

impl std::fmt::Display for NotOpened {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for NotOpened {}

/// Opens a WebSocket to the machine at `address` and says `hello`, which lets the browser in
/// as a device: its id, and its new token after pairing.
async fn open_as_device(
    address: &str,
    hello: NetworkHello,
) -> Result<(Socket, DeviceId, Option<String>)> {
    let url = connect_url(address)?;
    let mut socket = Socket::open(&url)?;
    let opened = with_timeout(OPEN_TIMEOUT, socket.opened()).await;
    opened
        .ok_or_else(|| anyhow!("{address} didn't answer"))?
        .with_context(|| not_reached(address))?;
    let welcome = async {
        socket.send(&hello)?;
        socket.receive::<NetworkWelcome>().await
    };
    let welcome = with_timeout(REMOTE_WELCOME_TIMEOUT, welcome)
        .await
        .ok_or_else(|| anyhow!("{address} didn't answer in time"))??;
    match welcome {
        NetworkWelcome::Accepted { device, token } => Ok((socket, device, token)),
        NetworkWelcome::Refused(reason) => Err(Refused(reason).into()),
        // Answers to `Identify` and to a server pulling a synced login, which this never sends.
        NetworkWelcome::Server(_)
        | NetworkWelcome::SyncedLogin(_)
        | NetworkWelcome::SyncStopped => bail!("the machine answered out of turn"),
    }
}

/// Carries messages both ways until the socket closes or nothing more is to be sent (the
/// connection was closed or dropped), which closes the socket.
async fn pump(
    mut socket: Socket,
    mut writer: MessageWriter,
    mut reader: MessageReader,
    activity: Activity,
    mut outgoing: mpsc::UnboundedReceiver<ClientMessage>,
    incoming: mpsc::UnboundedSender<crate::Incoming>,
) {
    loop {
        futures::select_biased! {
            message = outgoing.next() => {
                let Some(message) = message else { break };
                let sent = writer.bodies(&message).and_then(|bodies| {
                    bodies.iter().try_for_each(|body| socket.send_body(body))
                });
                if let Err(error) = sent {
                    log::warn!("failed to write to the server: {error:#}");
                    break;
                }
            }
            event = socket.events.next() => match event {
                Some(SocketEvent::Message(body)) => {
                    activity.touch();
                    match reader.decode::<ServerMessage>(&body) {
                        Ok(Some(message)) => {
                            let Some(message) = crate::Incoming::from_server(message) else {
                                continue;
                            };
                            if incoming.unbounded_send(message).is_err() {
                                break;
                            }
                        }
                        Ok(None) => {}
                        Err(error) => {
                            log::warn!("failed to read from the server: {error:#}");
                            break;
                        }
                    }
                }
                Some(SocketEvent::Opened) => {}
                Some(SocketEvent::Closed(reason)) => {
                    log::info!("the server closed the connection: {reason}");
                    break;
                }
                None => break,
            },
        }
    }
}

enum SocketEvent {
    Opened,
    Message(Vec<u8>),
    Closed(String),
}

/// A browser WebSocket whose callbacks feed a channel. Dropping it closes the socket.
struct Socket {
    socket: web_sys::WebSocket,
    events: mpsc::UnboundedReceiver<SocketEvent>,
    _on_open: Closure<dyn FnMut(web_sys::Event)>,
    _on_message: Closure<dyn FnMut(web_sys::MessageEvent)>,
    _on_error: Closure<dyn FnMut(web_sys::Event)>,
    _on_close: Closure<dyn FnMut(web_sys::CloseEvent)>,
}

impl Socket {
    fn open(url: &str) -> Result<Self> {
        let socket = web_sys::WebSocket::new(url).map_err(|error| js_error("opening", error))?;
        socket.set_binary_type(web_sys::BinaryType::Arraybuffer);
        let (sender, events) = mpsc::unbounded();

        let on_open = {
            let sender = sender.clone();
            Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
                sender.unbounded_send(SocketEvent::Opened).ok();
            })
        };
        let on_message = {
            let sender = sender.clone();
            Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |event: web_sys::MessageEvent| {
                let data = event.data();
                let body = match data.as_string() {
                    Some(text) => text.into_bytes(),
                    None => js_sys::Uint8Array::new(&data).to_vec(),
                };
                sender.unbounded_send(SocketEvent::Message(body)).ok();
            })
        };
        let on_close =
            Closure::<dyn FnMut(web_sys::CloseEvent)>::new(move |event: web_sys::CloseEvent| {
                let reason = match event.reason() {
                    reason if reason.is_empty() => format!("closed ({})", event.code()),
                    reason => reason,
                };
                sender.unbounded_send(SocketEvent::Closed(reason)).ok();
                sender.close_channel();
            });
        let on_error = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            // Browsers give no reason for a failed WebSocket (a refused Origin, a bad
            // certificate or nothing listening all look alike), and the close follows.
            log::warn!("the WebSocket failed");
        });
        socket.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        socket.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        socket.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        socket.set_onclose(Some(on_close.as_ref().unchecked_ref()));
        Ok(Self {
            socket,
            events,
            _on_open: on_open,
            _on_message: on_message,
            _on_error: on_error,
            _on_close: on_close,
        })
    }

    async fn opened(&mut self) -> Result<()> {
        match self.events.next().await {
            Some(SocketEvent::Opened) => Ok(()),
            Some(SocketEvent::Closed(reason)) => Err(NotOpened(reason).into()),
            Some(SocketEvent::Message(_)) => bail!("the machine spoke before the browser"),
            None => bail!("the connection closed"),
        }
    }

    fn send(&self, message: &impl Serialize) -> Result<()> {
        let text = serde_json::to_string(message).context("encoding a message")?;
        self.socket
            .send_with_str(&text)
            .map_err(|error| js_error("sending", error))
    }

    /// Sends a frame's body as a binary message: compressed frames aren't text.
    fn send_body(&self, body: &[u8]) -> Result<()> {
        self.socket
            .send_with_u8_array(body)
            .map_err(|error| js_error("sending", error))
    }

    async fn receive<T: DeserializeOwned>(&mut self) -> Result<T> {
        loop {
            match self.events.next().await {
                Some(SocketEvent::Message(body)) => {
                    return serde_json::from_slice(&body).context("decoding the server's answer");
                }
                Some(SocketEvent::Opened) => {}
                Some(SocketEvent::Closed(reason)) => bail!("the server closed: {reason}"),
                None => bail!("the server closed the connection"),
            }
        }
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        self.socket.set_onopen(None);
        self.socket.set_onmessage(None);
        self.socket.set_onerror(None);
        self.socket.set_onclose(None);
        if let Err(error) = self.socket.close() {
            log::warn!("{:#}", js_error("closing", error));
        }
    }
}

/// What to make of a socket that closed before it opened, whose reason browsers keep to
/// themselves.
fn not_reached(address: &str) -> String {
    let host = address.split('/').next().unwrap_or(address);
    if host.ends_with(".1lc.uz") {
        "Cloud Relay didn't put it through. The machine may be asleep or offline, or Cloudflare \
         turned this network away"
            .into()
    } else {
        format!("reaching {address}")
    }
}

fn js_error(doing: &str, error: JsValue) -> anyhow::Error {
    let message = error
        .dyn_ref::<js_sys::Error>()
        .map(|error| String::from(error.message()))
        .or_else(|| error.as_string())
        .unwrap_or_else(|| format!("{error:?}"));
    anyhow!("{doing} the WebSocket: {message}")
}

/// `None` when `future` didn't finish within `duration`.
async fn with_timeout<T>(duration: Duration, future: impl Future<Output = T>) -> Option<T> {
    futures::select_biased! {
        output = future.fuse() => Some(output),
        _ = sleep(duration).fuse() => None,
    }
}

async fn sleep(duration: Duration) {
    let milliseconds = i32::try_from(duration.as_millis()).unwrap_or(i32::MAX);
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(window) = web_sys::window()
            && let Err(error) =
                window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, milliseconds)
        {
            log::error!("{:#}", js_error("timing", error));
        }
    });
    if let Err(error) = wasm_bindgen_futures::JsFuture::from(promise).await {
        log::error!("{:#}", js_error("timing", error));
    }
}
