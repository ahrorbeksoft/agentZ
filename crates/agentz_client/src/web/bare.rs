//! The bare protocol from a browser ([`agentz_protocol::bare`], round topic 9 A in
//! `design/updates/`): a WebSocket let in with the device's token, whose hello asks for the
//! bare protocol, so a server too old for the web app still takes its update requests.

use agentz_protocol::bare::{
    BareClientMessage, BareRequest, BareResult, BareServerMessage, UpdateStep,
};
use agentz_protocol::network::{DeviceId, NetworkHello};
use agentz_protocol::{ClientHello, ClientKind, PROTOCOL_VERSION, ServerWelcome};
use anyhow::{Result, anyhow};

use super::{Socket, open_as_device, with_timeout};
use crate::REMOTE_WELCOME_TIMEOUT;

pub struct WebBareConnection {
    socket: Socket,
    welcome: ServerWelcome,
    next_id: u64,
}

/// Connects to the machine at `address` as the device `hello` names, for the bare protocol.
/// A server of another protocol version answers with an error in its welcome, and takes the
/// bare requests all the same.
pub async fn connect_bare(
    address: &str,
    hello: NetworkHello,
    client_version: String,
    machine: Option<String>,
) -> Result<WebBareConnection> {
    let (socket, _, _, welcome) = open_bare(address, hello, client_version, machine).await?;
    Ok(WebBareConnection {
        socket,
        welcome,
        next_id: 1,
    })
}

/// A browser just paired with a machine: its device and token there, and how its server
/// described itself.
pub struct WebPairing {
    pub device: DeviceId,
    pub token: Option<String>,
    pub welcome: ServerWelcome,
}

/// Pairs with the machine at `address` by `hello` (`NetworkHello::Pair`) over a bare
/// connection, which a server of any protocol version answers: a browser paired with a server
/// older than the page can then update it, as the desktop app updates one it reaches by SSH.
pub async fn pair(
    address: &str,
    hello: NetworkHello,
    client_version: String,
    machine: Option<String>,
) -> Result<WebPairing> {
    // Dropping the socket closes it: the machine is connected to as any other from now on.
    let (_, device, token, welcome) = open_bare(address, hello, client_version, machine)
        .await
        .map_err(|error| match error.downcast_ref::<super::NotOpened>() {
            // Someone just typed it: most often its Tailscale or its server is off.
            Some(_) => {
                anyhow!("{error:#}; is agentZ running on that machine with Tailscale connected?")
            }
            None => error,
        })?;
    Ok(WebPairing {
        device,
        token,
        welcome,
    })
}

async fn open_bare(
    address: &str,
    hello: NetworkHello,
    client_version: String,
    machine: Option<String>,
) -> Result<(Socket, DeviceId, Option<String>, ServerWelcome)> {
    let (mut socket, device, token) = open_as_device(address, hello).await?;
    let handshake = async {
        socket.send(&ClientHello {
            protocol_version: PROTOCOL_VERSION,
            client_version,
            client_kind: ClientKind::App,
            bare: true,
            machine,
            compress: false,
            over_ssh: false,
        })?;
        socket.receive::<ServerWelcome>().await
    };
    let welcome = with_timeout(REMOTE_WELCOME_TIMEOUT, handshake)
        .await
        .ok_or_else(|| anyhow!("{address} didn't answer in time"))??;
    Ok((socket, device, token, welcome))
}

impl WebBareConnection {
    pub fn welcome(&self) -> &ServerWelcome {
        &self.welcome
    }

    /// Sends `request` and waits for its answer, telling `on_step` where it is. Fails when the
    /// connection does.
    pub async fn request(
        &mut self,
        request: BareRequest,
        on_step: &mut dyn FnMut(UpdateStep),
    ) -> Result<BareResult> {
        let id = self.next_id;
        self.next_id += 1;
        self.socket.send(&BareClientMessage { id, request })?;
        loop {
            match self.socket.receive::<BareServerMessage>().await? {
                BareServerMessage::Progress { id: of, step } if of == id => on_step(step),
                BareServerMessage::Response { id: of, result } if of == id => return Ok(result),
                _ => {}
            }
        }
    }

    /// Has the server download the release of `version` (the newest with none) itself and
    /// hand off to it.
    pub async fn update_to(
        &mut self,
        version: Option<String>,
        stop_running_turns: bool,
        on_step: &mut dyn FnMut(UpdateStep),
    ) -> Result<BareResult> {
        let request = BareRequest::UpdateTo {
            version,
            stop_running_turns,
        };
        self.request(request, on_step).await
    }

    /// Has the server hand off to the binary installed at its path now.
    pub async fn hand_off(&mut self, stop_running_turns: bool) -> Result<BareResult> {
        self.request(BareRequest::HandOff { stop_running_turns }, &mut |_| {})
            .await
    }
}
