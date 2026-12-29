//! The Agent HTTPS exit (design/account-sync, topics 5 A, 9 A and 10 B): with Sharing's switch
//! on, an HTTP `CONNECT` proxy on its own port (7401 or the next free one, kept), on the
//! addresses This network and Tailscale let devices in at, never every address. Each machine
//! that may use it has a credential of its own (`exit_machines.rs`): without one that works it
//! answers 407, for a host off [`agentz_protocol::https_exit::EXIT_HOSTS`] or a port but 443
//! it answers 403, and otherwise it connects to the host and copies bytes both ways, with no
//! TLS ended and nothing read. On Unix a handoff passes its sockets to the next server, as the
//! pages server's (`pages.rs`), so its port never closes.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
#[cfg(unix)]
use std::os::fd::OwnedFd;

use agentz_protocol::https_exit::{
    ACCOUNT_HEADER, DEFAULT_EXIT_PORT, EXIT_PORT, ExitAddress, ExitGrant, ExitStatus, exits_through,
};
use agentz_protocol::network::DeviceRoute;
use anyhow::{Context as _, Result, bail};
use futures::channel::oneshot;
use tokio::net::{TcpListener, TcpStream};

use super::exit_machines::ExitMachines;
use super::{Network, State, addresses, bind, bind_exactly, now};
use crate::proxy_connect::{
    self, Dial, HEAD_TIMEOUT, Refusal, read_request, refuse, splice, tunnel_opened,
};

pub(super) struct ExitState {
    machines: ExitMachines,
    listening: Vec<ExitListening>,
    /// Why it couldn't listen.
    error: Option<String>,
    /// Each machine's open tunnels, closed by dropping their senders.
    tunnels: HashMap<String, Vec<(u64, oneshot::Sender<()>)>>,
    next_tunnel: u64,
    /// The sockets the server before this one listened on, taken as their addresses are
    /// wanted again.
    handed_over: Vec<std::net::TcpListener>,
    dial: Dial,
}

struct ExitListening {
    address: SocketAddr,
    route: DeviceRoute,
    /// Owns the listener: it closes once the task has ended.
    accept: tokio::task::JoinHandle<()>,
    /// A copy of the socket, for the server this one hands off to.
    #[cfg(unix)]
    socket: std::net::TcpListener,
}

impl ExitState {
    pub(super) fn new(folder: &std::path::Path) -> Self {
        Self {
            machines: ExitMachines::load(folder),
            listening: Vec::new(),
            error: None,
            tunnels: HashMap::new(),
            next_tunnel: 0,
            handed_over: Vec::new(),
            dial: proxy_connect::direct_dial(),
        }
    }
}

/// Where the exit listens: the tailnet's address while Tailscale is on (first, as grants list
/// it), and each of this network's while This network is.
fn exit_hosts(state: &State) -> Vec<(IpAddr, DeviceRoute)> {
    let switches = state.settings.switches;
    if !switches.https_exit {
        return Vec::new();
    }
    let mut hosts = Vec::new();
    if switches.tailscale
        && let Some(tailnet) = state.tailscale.address()
    {
        hosts.push((tailnet, DeviceRoute::Tailscale));
    }
    if switches.this_network {
        if state.this_network_host.is_loopback() {
            // Tests listen on 127.0.0.1 alone.
            hosts.push((state.this_network_host, DeviceRoute::ThisNetwork));
        } else {
            hosts.extend(
                addresses::this_network()
                    .into_iter()
                    .map(|address| (IpAddr::V4(address), DeviceRoute::ThisNetwork)),
            );
        }
    }
    hosts
}

impl Network {
    /// Starts, moves or stops the exit's listeners to match the switches and this network's
    /// addresses, which may change while it runs.
    pub(super) async fn apply_exit(&self, wait_for_port: bool) {
        let (wanted, saved_port) = {
            let state = self.inner.state.lock();
            (exit_hosts(&state), state.settings.exit_port)
        };
        let current: Vec<(IpAddr, DeviceRoute)> = self
            .inner
            .exit
            .lock()
            .listening
            .iter()
            .map(|listening| (listening.address.ip(), listening.route))
            .collect();
        if wanted == current {
            return;
        }
        let stopped = self.stop_exit_listening(wanted.is_empty());
        // As the devices' listeners do (`Network::listen_on`).
        let wait_for_port = wait_for_port || !stopped.is_empty();
        super::closed(stopped).await;
        if wanted.is_empty() {
            self.poke();
            return;
        }
        let mut listeners = Vec::new();
        let mut port = saved_port;
        let mut failed = None;
        for (host, route) in &wanted {
            let bound = match self.take_handed_over(*host, port) {
                Some(listener) => Ok(listener),
                None if listeners.is_empty() => {
                    bind(*host, port, wait_for_port, DEFAULT_EXIT_PORT).await
                }
                None => bind_exactly(*host, port.unwrap_or_default()).await,
            };
            let listener = match bound.and_then(|listener| {
                let address = listener
                    .local_addr()
                    .context("reading the exit's address")?;
                Ok((listener, address))
            }) {
                Ok(listener) => listener,
                Err(error) => {
                    failed = Some(error);
                    break;
                }
            };
            port = Some(listener.1.port());
            listeners.push((listener.0, listener.1, *route));
        }
        if let Some(error) = failed {
            log::error!("the Agent HTTPS exit couldn't listen: {error:#}");
            self.inner.exit.lock().error = Some(format!("{error:#}"));
            self.poke();
            return;
        }
        if let Some(port) = port {
            let mut state = self.inner.state.lock();
            if state.settings.exit_port != Some(0) && state.settings.exit_port != Some(port) {
                state.settings.exit_port = Some(port);
                if let Err(error) = super::save_settings(&self.inner.folder, &state.settings) {
                    log::error!("{error:#}");
                }
            }
        }
        let mut exit = self.inner.exit.lock();
        exit.error = None;
        for (listener, address, route) in listeners {
            // A copy of the socket stays, for the server this one hands off to.
            #[cfg(unix)]
            let accepting = listener
                .into_std()
                .and_then(|socket| Ok((socket.try_clone()?, socket)))
                .and_then(|(kept, socket)| Ok((kept, TcpListener::from_std(socket)?)));
            #[cfg(unix)]
            let (socket, listener) = match accepting {
                Ok(accepting) => accepting,
                Err(error) => {
                    log::error!("couldn't ready the exit's listener on {address}: {error}");
                    exit.error = Some(format!("listening on {address}: {error}"));
                    continue;
                }
            };
            log::info!("the Agent HTTPS exit listens on {address}");
            let accept = self.inner.runtime.spawn(accept(self.clone(), listener));
            exit.listening.push(ExitListening {
                address,
                route,
                accept,
                #[cfg(unix)]
                socket,
            });
        }
        drop(exit);
        self.poke();
    }

    /// A socket the server before this one listened on at `host` (and the port kept), if it
    /// handed one over.
    fn take_handed_over(&self, host: IpAddr, port: Option<u16>) -> Option<TcpListener> {
        let mut exit = self.inner.exit.lock();
        let index = exit.handed_over.iter().position(|socket| {
            socket.local_addr().is_ok_and(|address| {
                address.ip() == host && port.is_none_or(|port| port == address.port())
            })
        })?;
        let socket = exit.handed_over.remove(index);
        socket
            .set_nonblocking(true)
            .and_then(|()| TcpListener::from_std(socket))
            .map_err(|error| log::error!("couldn't take over the exit's socket: {error}"))
            .ok()
    }

    /// Stops accepting; with `close_tunnels`, the tunnels open through it end too. Returns the
    /// accepting tasks, whose listeners close once they've ended.
    fn stop_exit_listening(&self, close_tunnels: bool) -> Vec<tokio::task::JoinHandle<()>> {
        let mut exit = self.inner.exit.lock();
        let mut stopped = Vec::new();
        for listening in exit.listening.drain(..) {
            log::info!(
                "the Agent HTTPS exit stopped listening on {}",
                listening.address
            );
            listening.accept.abort();
            stopped.push(listening.accept);
        }
        if close_tunnels {
            exit.tunnels.clear();
        }
        exit.error = None;
        stopped
    }

    /// The sockets the server this one hands off to takes over.
    #[cfg(unix)]
    pub(crate) fn exit_sockets(&self) -> Vec<OwnedFd> {
        self.inner
            .exit
            .lock()
            .listening
            .iter()
            .filter_map(|listening| {
                listening
                    .socket
                    .try_clone()
                    .map(OwnedFd::from)
                    .map_err(|error| log::error!("handing off the exit's socket: {error}"))
                    .ok()
            })
            .collect()
    }

    /// The sockets the server before this one handed over, which [`Self::apply_exit`] takes.
    #[cfg(unix)]
    pub(crate) fn adopt_exit_sockets(&self, sockets: Vec<OwnedFd>) {
        self.inner.exit.lock().handed_over = sockets
            .into_iter()
            .map(std::net::TcpListener::from)
            .collect();
    }

    /// Saves the machines for the server about to be handed to, which reads them as it starts.
    #[cfg(unix)]
    pub(crate) fn flush_exit_machines(&self) {
        self.inner.exit.lock().machines.flush(now());
    }

    /// The server this one handed off to accepts on the exit's sockets now, and keeps the
    /// machines that may use it.
    #[cfg(unix)]
    pub(crate) fn exit_handed_off(&self) {
        let mut exit = self.inner.exit.lock();
        for listening in exit.listening.drain(..) {
            listening.accept.abort();
        }
        exit.machines.stop_saving();
    }

    pub(super) fn stop_exit(&self) {
        self.stop_exit_listening(true);
        self.inner.exit.lock().machines.flush(now());
    }

    /// Whether the exit listens, so machines can be granted it.
    pub(crate) fn exit_listens(&self) -> bool {
        !self.inner.exit.lock().listening.is_empty()
    }

    pub(super) fn exit_status(&self) -> ExitStatus {
        let exit = self.inner.exit.lock();
        ExitStatus {
            listening: exit
                .listening
                .iter()
                .map(|listening| ExitAddress {
                    address: listening.address.to_string(),
                    route: listening.route,
                })
                .collect(),
            error: exit.error.clone(),
            machines: exit.machines.list(),
        }
    }

    /// A new credential for the machine, with where the exit listens.
    pub(crate) fn grant_exit(&self, machine_id: &str, name: &str) -> Result<ExitGrant> {
        let identity = self.server_identity().context("the server is starting")?;
        if machine_id == identity.machine_id {
            bail!("A machine can't use its own exit.");
        }
        let mut exit = self.inner.exit.lock();
        if exit.listening.is_empty() {
            bail!(
                "Agent HTTPS exit is off on {}. Turn it on in Settings › Sharing, with This \
                 network or Tailscale.",
                identity.name
            );
        }
        let addresses = exit
            .listening
            .iter()
            .map(|listening| listening.address.to_string())
            .collect();
        let (username, password) = exit.machines.grant(machine_id, name, now())?;
        drop(exit);
        log::info!("granted {name} the Agent HTTPS exit");
        self.poke();
        Ok(ExitGrant {
            machine_id: identity.machine_id,
            machine_name: identity.name,
            addresses,
            username,
            password,
        })
    }

    /// Drops the machine's credential and closes its tunnels.
    pub(crate) fn revoke_exit(&self, machine_id: &str) -> Result<()> {
        let mut exit = self.inner.exit.lock();
        if !exit.machines.revoke(machine_id, now())? {
            bail!("No machine of that id may use the exit here.");
        }
        exit.tunnels.remove(machine_id);
        drop(exit);
        self.poke();
        Ok(())
    }

    /// Drops the machine's credential if it has one, as Revoke does; false if it had none.
    pub(crate) fn release_exit(&self, machine_id: &str) -> Result<bool> {
        if !self.inner.exit.lock().machines.contains(machine_id) {
            return Ok(false);
        }
        self.revoke_exit(machine_id)?;
        Ok(true)
    }

    /// The machine whose credential this is.
    fn exit_machine(&self, username: &str, password: &str) -> Option<String> {
        self.inner
            .exit
            .lock()
            .machines
            .authenticate(username, password)
    }

    /// A tunnel for the machine, noted as used for `account`; `None` once it's revoked.
    fn open_tunnel(
        &self,
        machine_id: &str,
        account: Option<&str>,
    ) -> Option<(u64, oneshot::Receiver<()>)> {
        let mut exit = self.inner.exit.lock();
        if !exit.machines.contains(machine_id) {
            return None;
        }
        let changed = exit.machines.used(machine_id, account, now());
        exit.next_tunnel += 1;
        let tunnel = exit.next_tunnel;
        let (close, closed) = oneshot::channel();
        exit.tunnels
            .entry(machine_id.to_string())
            .or_default()
            .push((tunnel, close));
        drop(exit);
        if changed {
            self.poke();
        }
        Some((tunnel, closed))
    }

    fn close_tunnel(&self, machine_id: &str, tunnel: u64) {
        let mut exit = self.inner.exit.lock();
        if let Some(tunnels) = exit.tunnels.get_mut(machine_id) {
            tunnels.retain(|(id, _)| *id != tunnel);
            if tunnels.is_empty() {
                exit.tunnels.remove(machine_id);
            }
        }
    }

    fn exit_dial(&self) -> Dial {
        self.inner.exit.lock().dial.clone()
    }

    /// Connects to hosts as `dial` does, in place of the hosts themselves.
    #[cfg(test)]
    pub(crate) fn set_exit_dial_for_test(&self, dial: Dial) {
        self.inner.exit.lock().dial = dial;
    }
}

async fn accept(network: Network, listener: TcpListener) {
    loop {
        match listener.accept().await {
            Ok((stream, peer)) => {
                let network = network.clone();
                tokio::spawn(async move {
                    if let Err(error) = connection(network, stream).await {
                        log::info!("an exit connection from {peer}: {error:#}");
                    }
                });
            }
            Err(error) => {
                log::error!("failed to accept an exit connection: {error}");
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        }
    }
}

async fn connection(network: Network, mut stream: TcpStream) -> Result<()> {
    let (head, rest) = tokio::time::timeout(HEAD_TIMEOUT, read_request(&mut stream))
        .await
        .context("it sent no request")??;
    if !head.method.eq_ignore_ascii_case("CONNECT") {
        refuse(&mut stream, Refusal::MethodNotAllowed).await?;
        bail!("refused {} {}: only CONNECT", head.method, head.target);
    }
    let Some((username, password)) = head.proxy_credentials() else {
        refuse(&mut stream, Refusal::AuthenticationRequired).await?;
        bail!("refused: no credentials");
    };
    let Some((host, port)) = head.connect_target() else {
        refuse(&mut stream, Refusal::BadRequest).await?;
        bail!("refused: {:?} isn't host:port", head.target);
    };
    // Checked before the host, so a host's refusal says nothing to who has no credential.
    let Some(machine_id) = network.exit_machine(&username, &password) else {
        refuse(&mut stream, Refusal::AuthenticationRequired).await?;
        bail!("refused: credentials that don't work");
    };
    if port != EXIT_PORT || !exits_through(&host) {
        refuse(&mut stream, Refusal::Forbidden).await?;
        bail!("refused {host}:{port}: not a vendor's host");
    }
    let account = head.header(ACCOUNT_HEADER);
    let Some((tunnel, closed)) = network.open_tunnel(&machine_id, account) else {
        refuse(&mut stream, Refusal::AuthenticationRequired).await?;
        bail!("refused: the credential was revoked");
    };
    let tunneled = async {
        let upstream = match (network.exit_dial())(host.clone(), port).await {
            Ok(upstream) => upstream,
            Err(error) => {
                refuse(&mut stream, Refusal::BadGateway).await?;
                bail!("couldn't reach {host}:{port}: {error}");
            }
        };
        tunnel_opened(&mut stream).await?;
        splice(stream, rest, upstream, Vec::new()).await
    };
    let result = tokio::select! {
        result = tunneled => result,
        // Revoke, or the switch turned off.
        _ = closed => Ok(()),
    };
    network.close_tunnel(&machine_id, tunnel);
    result
}
