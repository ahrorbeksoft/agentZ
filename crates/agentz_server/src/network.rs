//! Network access (design/network-access, step 1 of its plan): a listener on one port (7400 or
//! the next free one), always on outside tests; Settings › Sharing switches only the Agent
//! HTTPS exit and Cloud Relay.
//!
//! - **This network** listens on the machine's addresses ([`addresses`]), TLS only, with the
//!   server's own key ([`identity`]), which an app pins when it pairs.
//! - **Tailscale** listens on the tailnet address too, where Tailscale runs ([`tailscale`]),
//!   and lets in devices of the same Tailscale user with no code while Trust my Tailscale
//!   account is on.
//! - **Browsers** lets in WebSockets at `/connect` from `https://agent.1lc.uz` alone
//!   ([`websocket`]), and listens on 127.0.0.1 in plain HTTP, where `tailscale serve` hands
//!   them over with a real certificate; it turns that on and off with the switch.
//!
//! While This network is on, the server announces itself over Bonjour ([`announce`]).
//!
//! The Agent HTTPS exit ([`exit`]) listens on the same addresses, on a port of its own, for
//! the machines given a credential for it ([`exit_machines`]).
//!
//! Each connection is told apart by its first bytes ([`listener`]): TLS, then HTTP or the
//! framed protocol. Either way it first proves it's a device let in, by token or by pairing
//! ([`pairing`]), and then runs the same protocol as the socket. Revoking a device closes its
//! connections. Over Cloud Relay ([`relay`]), the one route open to the internet, only devices
//! of the linked agentZ account get in, each with short-lived access ([`account_access`]).

mod account_access;
pub(crate) mod addresses;
mod announce;
mod app_calls;
mod browser_servers;
mod exit;
mod exit_machines;
mod identity;
mod listener;
mod loopback_peer;
mod pages_proxy;
mod pairing;
mod relay;
mod synced_logins;
mod tailscale;
#[cfg(test)]
mod tests;
mod websocket;

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agentz_protocol::network::{
    DEFAULT_PORT, DeviceGrant, DeviceId, DeviceKind, DeviceRoute, NetworkHello, NetworkResponse,
    NetworkSettings, NetworkStatus, PAIRING_LIFETIME_MS, PairingOffer, ServerIdentity,
};
use agentz_protocol::{ErrorResponse, Response};
use anyhow::{Context as _, Result, anyhow, bail};
use futures::channel::{mpsc, oneshot};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::ServerHandle;
use crate::server::{ClientId, Input};

#[cfg(test)]
pub(crate) use account_access::TestSigner;
use identity::Identity;
use pairing::{Devices, Offers};
pub(crate) use pairing::{constant_time_eq, hex, random_text};

/// How long a server taking over from another waits for its port, which the one before
/// holds until it has handed off.
const PORT_WAIT: Duration = Duration::from_secs(10);
/// How many ports past the first one are tried.
const PORT_RANGE: u16 = 100;

/// What `network/settings.json` keeps: Sharing's switches, the port taken and what
/// `tailscale serve` was turned on for. A port of 0 has the system pick one each time, for
/// tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct StoredSettings {
    #[serde(default, flatten)]
    switches: NetworkSettings,
    #[serde(default)]
    port: Option<u16>,
    /// The port `tailscale serve` hands browsers to, while this server turned it on.
    #[serde(default)]
    served: Option<u16>,
    /// The Agent HTTPS exit's port, once it has listened.
    #[serde(default)]
    exit_port: Option<u16>,
}

impl StoredSettings {
    fn switches(&self) -> NetworkSettings {
        self.switches
    }

    /// Where the listeners bind: every address for this network (the tailnet's and
    /// 127.0.0.1 among them), else the tailnet address while Tailscale runs, and 127.0.0.1
    /// for browsers behind `tailscale serve`.
    fn hosts(&self, this_network_host: IpAddr, tailnet: Option<IpAddr>) -> Vec<IpAddr> {
        if self.switches.this_network {
            return vec![this_network_host];
        }
        let mut hosts = Vec::new();
        if self.switches.tailscale
            && let Some(tailnet) = tailnet
        {
            hosts.push(tailnet);
        }
        if self.switches.browsers {
            hosts.push(IpAddr::V4(Ipv4Addr::LOCALHOST));
        }
        hosts
    }
}

/// The machine's network access. Cloning it is cheap.
#[derive(Clone)]
pub(crate) struct Network {
    inner: Arc<Inner>,
}

struct Inner {
    /// `network/` in the data directory.
    folder: PathBuf,
    runtime: tokio::runtime::Handle,
    inputs: mpsc::UnboundedSender<Input>,
    /// Serves the devices let in; set once the server runs, dropped as it stops.
    server: Mutex<Option<ServerHandle>>,
    /// Who this server is, for [`NetworkHello::Identify`] and Bonjour; set as it starts.
    server_identity: Mutex<Option<ServerIdentity>>,
    /// Where the pages server listens (`127.0.0.1:<port>`), once it has started, for the
    /// pages browsers open ([`pages_proxy`]).
    pages_address: Mutex<Option<String>>,
    /// The `tailscale` CLI, if there's one; never the real one in tests.
    tailscale_cli: Mutex<Option<agentz_client::tailscale::Tailscale>>,
    identity: Mutex<Option<Identity>>,
    /// Starting and stopping the listener, one at a time.
    applying: tokio::sync::Mutex<()>,
    state: Mutex<State>,
    exit: Mutex<exit::ExitState>,
    relay: Mutex<relay::RelayRuntime>,
    /// The connections let in by the account's access over Cloud Relay.
    access: Mutex<account_access::AccessConnections>,
    /// Linking to the relay and unlinking, one at a time: each link replaces the machine's
    /// relay credential.
    relay_linking: tokio::sync::Mutex<()>,
    /// Told when Connected apps is turned on or off, which the next heartbeat says.
    apps_switched: tokio::sync::Notify,
}

struct State {
    settings: StoredSettings,
    /// Where This network binds: every address, or 127.0.0.1 in tests.
    this_network_host: IpAddr,
    /// One listener per host, all on one port.
    listening: Vec<Listening>,
    /// Tailscale here, as `tailscale status` last said.
    tailscale: tailscale::TailscaleState,
    /// The Bonjour announcement, with the port and addresses it names, while This network
    /// listens.
    announcement: Option<((u16, Vec<Ipv4Addr>), agentz_client::bonjour::Registration)>,
    /// Whether the last try at announcing failed, which is logged once.
    announcement_failed: bool,
    /// Tests treat connections on 127.0.0.1 as come over Tailscale.
    #[cfg(test)]
    loopback_is_tailnet: bool,
    /// Why it couldn't listen.
    error: Option<String>,
    devices: Devices,
    offers: Offers,
    /// Each connected device's connections, closed by dropping their senders.
    connections: HashMap<DeviceId, Vec<(u64, oneshot::Sender<()>)>>,
    next_connection: u64,
    /// Requests waiting for each offer to be used
    /// ([`agentz_protocol::network::NetworkRequest::WaitForPairing`]).
    pairing_waiters: HashMap<u64, Vec<(ClientId, u64)>>,
    /// The devices that used an offer before anyone waited for it: `pair` prints the code
    /// before its wait reaches the server, and a quick device can come in between.
    paired_unwatched: HashMap<u64, agentz_protocol::network::Device>,
    /// The clients showing Settings › Sharing.
    watchers: HashSet<ClientId>,
    /// Something they show changed since they were last sent it.
    changed: bool,
    status_sent: Option<NetworkStatus>,
}

struct Listening {
    address: SocketAddr,
    /// Owns the listener: it closes once the task has ended.
    accept: tokio::task::JoinHandle<()>,
}

impl Network {
    pub(crate) fn new(
        data_dir: &Path,
        runtime: tokio::runtime::Handle,
        inputs: mpsc::UnboundedSender<Input>,
    ) -> Self {
        let folder = data_dir.join("network");
        let settings = load_settings(&folder)
            .map_err(|error| log::error!("{error:#}"))
            .unwrap_or_default();
        let devices = match Devices::load(&folder) {
            Ok(devices) => devices,
            Err(error) => {
                log::error!("{error:#}");
                Devices::empty(&folder)
            }
        };
        // Tests never run the real CLI: they give theirs.
        let tailscale_cli = if cfg!(test) {
            None
        } else {
            agentz_client::tailscale::Tailscale::find()
        };
        let exit_folder = folder.clone();
        let relay_runtime = relay::RelayRuntime::load(&folder);
        Self {
            inner: Arc::new(Inner {
                folder,
                runtime,
                inputs,
                server: Mutex::new(None),
                server_identity: Mutex::new(None),
                pages_address: Mutex::new(None),
                tailscale_cli: Mutex::new(tailscale_cli),
                identity: Mutex::new(None),
                applying: tokio::sync::Mutex::new(()),
                state: Mutex::new(State {
                    settings,
                    this_network_host: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
                    listening: Vec::new(),
                    tailscale: tailscale::TailscaleState::default(),
                    announcement: None,
                    announcement_failed: false,
                    #[cfg(test)]
                    loopback_is_tailnet: false,
                    error: None,
                    devices,
                    offers: Offers::default(),
                    connections: HashMap::new(),
                    next_connection: 0,
                    pairing_waiters: HashMap::new(),
                    paired_unwatched: HashMap::new(),
                    watchers: HashSet::new(),
                    changed: false,
                    status_sent: None,
                }),
                exit: Mutex::new(exit::ExitState::new(&exit_folder)),
                relay: Mutex::new(relay_runtime),
                access: Mutex::new(account_access::AccessConnections::default()),
                relay_linking: tokio::sync::Mutex::new(()),
                apps_switched: tokio::sync::Notify::new(),
            }),
        }
    }

    /// Listens as the settings say, now that the server can serve the devices let in, and
    /// keeps up with Tailscale.
    pub(crate) fn start(&self, server: ServerHandle) {
        let machine = server.machine();
        *self.inner.server_identity.lock() = Some(ServerIdentity {
            machine_id: machine.id.clone(),
            name: machine.hostname.clone(),
            version: server.version().to_string(),
        });
        *self.inner.server.lock() = Some(server);
        let network = self.clone();
        self.inner.runtime.spawn(async move {
            network.refresh_tailscale().await;
            network.apply(true).await;
            network.sync_relay();
            network.keep_up_with_tailscale().await;
        });
    }

    /// The pages server's address, for browsers' pages; `None` without one.
    pub(crate) fn set_pages_address(&self, address: Option<String>) {
        *self.inner.pages_address.lock() = address;
    }

    fn pages_address(&self) -> Option<String> {
        self.inner.pages_address.lock().clone()
    }

    /// Stops listening, as the server stops. The devices' connections end with the server's hold
    /// on its clients, once they've had their last answers.
    /// `tailscale serve` stays on for the server that takes over.
    pub(crate) fn stop(&self) {
        let mut state = self.inner.state.lock();
        for listening in state.listening.drain(..) {
            listening.accept.abort();
        }
        state.announcement = None;
        drop(state);
        self.close_account_access();
        self.stop_exit();
        self.stop_relay();
        self.inner.server.lock().take();
    }

    /// Changes Sharing's switches, saved; [`Self::apply`] then listens as they say.
    pub(crate) fn set_settings(&self, mut settings: NetworkSettings) -> Result<()> {
        if !cfg!(test) {
            settings.set_remote_access(true);
            settings.trust_tailscale = true;
        }
        let mut state = self.inner.state.lock();
        if state.settings.switches.connected_apps != settings.connected_apps {
            self.inner.apps_switched.notify_one();
        }
        state.settings.switches = settings;
        state.changed = true;
        save_settings(&self.inner.folder, &state.settings)
    }

    /// Starts, moves or stops the listener to match the settings. `wait_for_port` waits a
    /// while for the port taken before, which the server before this one holds until it has
    /// handed off.
    pub(crate) async fn apply(&self, wait_for_port: bool) {
        let _applying = self.inner.applying.lock().await;
        let (wanted, current, saved_port) = {
            let state = self.inner.state.lock();
            (
                state
                    .settings
                    .hosts(state.this_network_host, state.tailscale.address()),
                state
                    .listening
                    .iter()
                    .map(|listening| listening.address.ip())
                    .collect::<Vec<_>>(),
                state.settings.port,
            )
        };
        if wanted != current {
            self.listen_on(&wanted, saved_port, wait_for_port).await;
        }
        self.apply_exit(wait_for_port).await;
        self.sync_announcement();
        self.sync_serve().await;
        self.poke();
    }

    /// Replaces the listeners with one on each host, on one port: the one taken before, or
    /// the first free one from 7400 for the first host, the same for the rest.
    async fn listen_on(&self, hosts: &[IpAddr], saved_port: Option<u16>, wait_for_port: bool) {
        let stopped = self.stop_listening();
        // The port these held is waited for, as the one the server before holds at a
        // handoff: a process started meanwhile holds a copy of the listener until it has
        // exec'd.
        let wait_for_port = wait_for_port || !stopped.is_empty();
        closed(stopped).await;
        if hosts.is_empty() {
            self.inner.state.lock().offers.clear();
            return;
        }
        let started = async {
            let tls = self.identity()?.server_config()?;
            let mut listeners = Vec::new();
            let mut port = saved_port;
            for host in hosts {
                let listener = match listeners.is_empty() {
                    true => bind(*host, port, wait_for_port, DEFAULT_PORT).await?,
                    false => bind_exactly(*host, port.unwrap_or_default()).await?,
                };
                let address = listener
                    .local_addr()
                    .context("reading the listener's address")?;
                port = Some(address.port());
                listeners.push((listener, address));
            }
            Ok::<_, anyhow::Error>((listeners, tls))
        }
        .await;
        let mut state = self.inner.state.lock();
        state.changed = true;
        match started {
            Ok((listeners, tls)) => {
                for (listener, address) in listeners {
                    log::info!("listening for devices on {address}");
                    if state.settings.port != Some(0) && state.settings.port != Some(address.port())
                    {
                        state.settings.port = Some(address.port());
                        if let Err(error) = save_settings(&self.inner.folder, &state.settings) {
                            log::error!("{error:#}");
                        }
                    }
                    let accept = self.inner.runtime.spawn(listener::accept(
                        self.clone(),
                        listener,
                        tls.clone(),
                    ));
                    state.listening.push(Listening { address, accept });
                }
                state.error = None;
            }
            Err(error) => {
                log::error!("failed to listen for devices: {error:#}");
                state.error = Some(format!("{error:#}"));
            }
        }
    }

    /// Stops accepting, and returns the accepting tasks, whose listeners close once they've
    /// ended.
    fn stop_listening(&self) -> Vec<tokio::task::JoinHandle<()>> {
        let mut state = self.inner.state.lock();
        let mut stopped = Vec::new();
        if !state.listening.is_empty() {
            for listening in state.listening.drain(..) {
                log::info!("stopped listening for devices on {}", listening.address);
                listening.accept.abort();
                stopped.push(listening.accept);
            }
            // What came in over them goes with them.
            state.connections.clear();
            state.changed = true;
            state.error = None;
            drop(state);
            self.close_account_access();
            return stopped;
        }
        state.error = None;
        stopped
    }

    /// The port the listeners take, while they do.
    fn port(&self) -> Option<u16> {
        self.inner
            .state
            .lock()
            .listening
            .first()
            .map(|listening| listening.address.port())
    }

    /// The route a connection that came in at `local` took, if it's let in there: this
    /// network's addresses while This network is on, the tailnet's while Tailscale is, and
    /// this machine's own.
    pub(super) fn route_at(&self, local: IpAddr) -> Option<DeviceRoute> {
        let state = self.inner.state.lock();
        #[cfg(test)]
        if state.loopback_is_tailnet && local.is_loopback() {
            return Some(DeviceRoute::Tailscale);
        }
        let switches = state.settings.switches;
        if local.is_loopback() {
            Some(DeviceRoute::ThisMachine)
        } else if addresses::is_tailnet(local) {
            (switches.tailscale && state.tailscale.address() == Some(local))
                .then_some(DeviceRoute::Tailscale)
        } else if addresses::is_this_network(local) {
            switches.this_network.then_some(DeviceRoute::ThisNetwork)
        } else {
            None
        }
    }

    pub(super) fn server_identity(&self) -> Option<ServerIdentity> {
        self.inner.server_identity.lock().clone()
    }

    fn identity(&self) -> Result<Identity> {
        let mut identity = self.inner.identity.lock();
        if let Some(identity) = identity.as_ref() {
            return Ok(identity.clone());
        }
        let loaded = Identity::load_or_create(&self.inner.folder)?;
        *identity = Some(loaded.clone());
        Ok(loaded)
    }

    pub(crate) fn status(&self) -> NetworkStatus {
        let fingerprint = self.identity();
        let mut state = self.inner.state.lock();
        let state = &mut *state;
        let connections = &state.connections;
        state
            .devices
            .prune(now(), |device| connections.contains_key(device));
        NetworkStatus {
            settings: state.settings.switches(),
            port: state
                .listening
                .first()
                .map(|listening| listening.address.port()),
            addresses: addresses::this_network()
                .iter()
                .map(ToString::to_string)
                .collect(),
            error: match &fingerprint {
                Ok(_) => state.error.clone(),
                Err(error) => Some(format!("{error:#}")),
            },
            fingerprint: fingerprint
                .map(|identity| identity.fingerprint)
                .unwrap_or_default(),
            devices: state
                .devices
                .list(|device| connections.contains_key(device)),
            tailscale: state.tailscale.status(state.settings.served),
            exit: self.exit_status(),
            relay: self.relay_status(),
        }
    }

    /// While a client shows Sharing, Tailscale is read again at once, so what it says there
    /// is current.
    pub(crate) fn watch(&self, client: ClientId, watches: bool) {
        let mut state = self.inner.state.lock();
        if watches {
            state.watchers.insert(client);
            drop(state);
            let network = self.clone();
            self.inner.runtime.spawn(async move {
                if network.refresh_tailscale().await {
                    network.apply(false).await;
                }
            });
        } else {
            state.watchers.remove(&client);
        }
    }

    /// The clients to send the status to, when it changed since they were last sent it.
    pub(crate) fn take_changes(&self) -> Option<(Vec<ClientId>, NetworkStatus)> {
        {
            let mut state = self.inner.state.lock();
            if state.watchers.is_empty() || !std::mem::take(&mut state.changed) {
                return None;
            }
        }
        let status = self.status();
        let mut state = self.inner.state.lock();
        if state.status_sent.as_ref() == Some(&status) {
            return None;
        }
        state.status_sent = Some(status.clone());
        Some((state.watchers.iter().copied().collect(), status))
    }

    pub(crate) fn client_gone(&self, client: ClientId) {
        let mut state = self.inner.state.lock();
        state.watchers.remove(&client);
        for waiters in state.pairing_waiters.values_mut() {
            waiters.retain(|(waiter, _)| *waiter != client);
        }
    }

    /// Where the device pairing goes: a browser to the tailnet name `tailscale serve` serves,
    /// while it does (round topic 9 A), else to this machine's own; with `tailscale` (or Tailscale on without This
    /// network), this machine's tailnet MagicDNS name or IP with the listener's port; else
    /// this network's address, or this machine's own.
    fn pairing_address(&self, browsers: bool, tailscale: bool) -> Result<String> {
        let state = self.inner.state.lock();
        let Some(listening) = state.listening.first() else {
            match &state.error {
                Some(error) => bail!("This machine isn't listening for devices: {error}"),
                None => bail!("This machine isn't listening for devices yet."),
            }
        };
        let port = listening.address.port();
        let switches = state.settings.switches;
        let ts_status = state.tailscale.status(state.settings.served);
        if browsers && switches.browsers {
            // Without `tailscale serve` only this machine's own browser gets in: the listener's
            // certificate on this network is one that browsers refuse.
            return Ok(match ts_status.serve_url {
                Some(url) => url.trim_start_matches("https://").to_string(),
                None => format!("{}:{port}", Ipv4Addr::LOCALHOST),
            });
        }
        let tailnet_host = (ts_status.state == agentz_protocol::network::TailscaleState::Running)
            .then(|| {
                ts_status
                    .dns_name
                    .filter(|_| ts_status.magic_dns)
                    .or(ts_status.address)
            })
            .flatten();
        if tailscale && switches.tailscale {
            let Some(host) = tailnet_host else {
                bail!(
                    "This machine has no Tailscale address yet. Run `tailscale status` to check."
                );
            };
            return Ok(format!("{host}:{port}"));
        }
        let host = if switches.this_network
            && let Some(address) = addresses::this_network().first()
        {
            address.to_string()
        } else if switches.tailscale
            && let Some(host) = tailnet_host
        {
            host
        } else {
            Ipv4Addr::LOCALHOST.to_string()
        };
        Ok(format!("{host}:{port}"))
    }

    pub(crate) fn create_pairing(&self, browsers: bool, tailscale: bool) -> Result<PairingOffer> {
        let address = self.pairing_address(browsers, tailscale)?;
        let mut offer = self.inner.state.lock().offers.create(&address, now())?;
        if browsers {
            offer.only_here = self.status().tailscale.not_serving().map(str::to_string);
        }
        let network = self.clone();
        self.inner.runtime.spawn(async move {
            tokio::time::sleep(Duration::from_millis(PAIRING_LIFETIME_MS)).await;
            network.expire_offers();
        });
        Ok(offer)
    }

    fn expire_offers(&self) {
        let expired = self.inner.state.lock().offers.expire(now());
        self.fail_waiters(&expired, "The code expired.");
    }

    /// Answers the request once a device uses the offer, or it expires.
    pub(crate) fn wait_for_pairing(&self, offer: u64, client: ClientId, id: u64) -> Result<()> {
        let mut state = self.inner.state.lock();
        if let Some(device) = state.paired_unwatched.remove(&offer) {
            drop(state);
            self.respond(
                client,
                id,
                Ok(Response::Network(NetworkResponse::Paired(device))),
            );
            return Ok(());
        }
        if !state.offers.is_open(offer) {
            bail!("The code expired.");
        }
        state
            .pairing_waiters
            .entry(offer)
            .or_default()
            .push((client, id));
        Ok(())
    }

    pub(crate) fn cancel_pairing(&self, offer: u64) {
        if self.inner.state.lock().offers.cancel(offer) {
            self.fail_waiters(&[offer], "The code was withdrawn.");
        }
    }

    fn fail_waiters(&self, offers: &[u64], message: &str) {
        let waiters: Vec<(ClientId, u64)> = {
            let mut state = self.inner.state.lock();
            offers
                .iter()
                .filter_map(|offer| state.pairing_waiters.remove(offer))
                .flatten()
                .collect()
        };
        for (client, id) in waiters {
            self.respond(
                client,
                id,
                Err(ErrorResponse {
                    message: message.to_string(),
                }),
            );
        }
    }

    fn respond(&self, client: ClientId, id: u64, result: Result<Response, ErrorResponse>) {
        self.inner
            .inputs
            .unbounded_send(Input::Respond { client, id, result })
            .ok();
    }

    /// Has the server send the watchers what changed.
    fn poke(&self) {
        self.inner.state.lock().changed = true;
        self.inner
            .inputs
            .unbounded_send(Input::Run(Box::new(|_| {})))
            .ok();
    }

    /// Lets a device in by its token, or pairs a new one: its id, and its token if it's new.
    /// A hello over Tailscale with no code goes through [`Self::admit_tailnet`] instead.
    fn admit(&self, hello: NetworkHello) -> Result<(DeviceId, Option<String>), String> {
        let now = now();
        let mut state = self.inner.state.lock();
        let admitted = match hello {
            NetworkHello::Token(token) => state
                .devices
                .authenticate(&token, now)
                .map(|device| (device, None))
                .map_err(|refusal| refusal.message()),
            NetworkHello::Identify | NetworkHello::Tailnet { .. } => {
                Err("This server lets that in only over Tailscale.".to_string())
            }
            NetworkHello::SyncedLogin { .. } => {
                Err("A machine's synced login is asked for on its own.".to_string())
            }
            NetworkHello::AccountAccess(_) => {
                Err("Your agentZ account's devices get in over Cloud Relay.".to_string())
            }
            NetworkHello::Pair { code, name, kind } => match state.offers.redeem(&code, now) {
                Ok(offer) => {
                    let (device, token) = state
                        .devices
                        .add(&name, kind, now)
                        .map_err(|error| format!("{error:#}"))?;
                    log::info!("paired {} ({})", device.name, kind.label());
                    let waiters = state.pairing_waiters.remove(&offer).unwrap_or_default();
                    if waiters.is_empty() {
                        state.paired_unwatched.insert(offer, device.clone());
                    }
                    drop(state);
                    for (client, id) in waiters {
                        self.respond(
                            client,
                            id,
                            Ok(Response::Network(NetworkResponse::Paired(device.clone()))),
                        );
                    }
                    self.poke();
                    return Ok((device.id, Some(token)));
                }
                Err((refusal, withdrawn)) => {
                    drop(state);
                    log::warn!("a device gave a wrong pairing code");
                    self.fail_waiters(&withdrawn, &refusal.message());
                    return Err(refusal.message());
                }
            },
        };
        drop(state);
        self.poke();
        admitted
    }

    /// Notes a device's connection, which closes when its sender is dropped; `None` if the
    /// device was revoked meanwhile.
    fn connected(
        &self,
        device: &DeviceId,
        route: DeviceRoute,
    ) -> Option<(u64, oneshot::Receiver<()>)> {
        let mut state = self.inner.state.lock();
        if !state.devices.contains(device) {
            return None;
        }
        state.devices.seen(device, Some(route), now());
        state.next_connection += 1;
        let connection = state.next_connection;
        let (close, closed) = oneshot::channel();
        state
            .connections
            .entry(device.clone())
            .or_default()
            .push((connection, close));
        drop(state);
        self.poke();
        Some((connection, closed))
    }

    fn disconnected(&self, device: &DeviceId, connection: u64) {
        let mut state = self.inner.state.lock();
        if let Some(connections) = state.connections.get_mut(device) {
            connections.retain(|(id, _)| *id != connection);
            if connections.is_empty() {
                state.connections.remove(device);
            }
        }
        state.devices.seen(device, None, now());
        drop(state);
        self.poke();
    }

    /// Removes the device and closes its connections.
    pub(crate) fn revoke(&self, device: &DeviceId) -> Result<()> {
        let mut state = self.inner.state.lock();
        if !state.devices.remove(device) {
            bail!("No device {} is let in here.", device.0);
        }
        // Dropping the senders closes the connections.
        state.connections.remove(device);
        drop(state);
        self.poke();
        Ok(())
    }

    /// A token for an app asking over a connection the server already trusts (SSH), or word
    /// that the one it holds still works.
    pub(crate) fn issue_token(&self, name: &str, current: Option<&str>) -> Result<DeviceGrant> {
        let fingerprint = self.identity()?.fingerprint;
        let now = now();
        let mut state = self.inner.state.lock();
        if let Some(device) = current.and_then(|token| state.devices.authenticate(token, now).ok())
        {
            state.devices.seen(&device, None, now);
            return Ok(DeviceGrant {
                device,
                token: None,
                fingerprint,
            });
        }
        let (device, token) = state.devices.add(name, DeviceKind::App, now)?;
        drop(state);
        self.poke();
        Ok(DeviceGrant {
            device: device.id,
            token: Some(token),
            fingerprint,
        })
    }

    fn server(&self) -> Option<ServerHandle> {
        self.inner.server.lock().clone()
    }

    fn settings(&self) -> NetworkSettings {
        self.inner.state.lock().settings.switches()
    }

    #[cfg(test)]
    pub(crate) fn listen_on_loopback_for_test(&self) {
        self.inner.state.lock().this_network_host = IpAddr::V4(Ipv4Addr::LOCALHOST);
    }

    /// Runs `cli` for `tailscale`, and takes connections on 127.0.0.1 as come over the
    /// tailnet.
    #[cfg(test)]
    pub(crate) fn use_tailscale_for_test(&self, cli: agentz_client::tailscale::Tailscale) {
        *self.inner.tailscale_cli.lock() = Some(cli);
        self.inner.state.lock().loopback_is_tailnet = true;
    }

    #[cfg(test)]
    pub(crate) fn set_last_seen_for_test(&self, device: &DeviceId, last_seen: u64) {
        let mut state = self.inner.state.lock();
        state.devices.set_last_seen_for_test(device, last_seen);
    }

    #[cfg(test)]
    pub(crate) fn device_for_test(
        &self,
        id: &DeviceId,
    ) -> Option<agentz_protocol::network::Device> {
        let state = self.inner.state.lock();
        let connections = &state.connections;
        state
            .devices
            .list(|device| connections.contains_key(device))
            .into_iter()
            .find(|device| device.id == *id)
    }
}

/// Waits for stopped accepting tasks to end, which closes their listeners. Aborting only asks
/// a task to stop; until the runtime has dropped it, its listener holds the port, and binding
/// that port again would find it taken and move to another.
async fn closed(tasks: Vec<tokio::task::JoinHandle<()>>) {
    for task in tasks {
        if let Err(error) = task.await
            && !error.is_cancelled()
        {
            log::error!("a listener's task failed: {error}");
        }
    }
}

/// Binds `port` on another host, beside the first listener.
async fn bind_exactly(host: IpAddr, port: u16) -> Result<tokio::net::TcpListener> {
    tokio::net::TcpListener::bind((host, port))
        .await
        .with_context(|| format!("listening on {host}:{port}"))
}

/// Binds the port taken before, or the first free one from `default_port`.
async fn bind(
    host: IpAddr,
    saved: Option<u16>,
    wait_for_port: bool,
    default_port: u16,
) -> Result<tokio::net::TcpListener> {
    let first = match saved {
        Some(0) => {
            return tokio::net::TcpListener::bind((host, 0))
                .await
                .with_context(|| format!("listening on {host}"));
        }
        Some(port) => {
            let deadline = tokio::time::Instant::now() + PORT_WAIT;
            loop {
                match tokio::net::TcpListener::bind((host, port)).await {
                    Ok(listener) => return Ok(listener),
                    Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                        if !wait_for_port || tokio::time::Instant::now() >= deadline {
                            log::warn!("port {port} is taken; looking for another");
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                    Err(error) => {
                        return Err(error).with_context(|| format!("listening on {host}:{port}"));
                    }
                }
            }
            port.saturating_add(1)
        }
        None => default_port,
    };
    for port in first..first.saturating_add(PORT_RANGE) {
        match tokio::net::TcpListener::bind((host, port)).await {
            Ok(listener) => return Ok(listener),
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => continue,
            Err(error) => {
                return Err(error).with_context(|| format!("listening on {host}:{port}"));
            }
        }
    }
    Err(anyhow!(
        "ports {first} to {} are all taken",
        first.saturating_add(PORT_RANGE - 1)
    ))
}

fn load_settings(folder: &Path) -> Result<StoredSettings> {
    let path = folder.join("settings.json");
    let mut stored = match std::fs::read(&path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", path.display()))?
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => StoredSettings::default(),
        Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
    };
    if !cfg!(test) {
        stored.switches.set_remote_access(true);
        stored.switches.trust_tailscale = true;
    }
    Ok(stored)
}

fn save_settings(folder: &Path, settings: &StoredSettings) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(settings).context("encoding the network settings")?;
    write_private(&folder.join("settings.json"), &bytes)
}

/// Writes a file only the user can read, replacing it whole.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write as _;
    let folder = path.parent().context("a file in a folder")?;
    std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    // A name of its own, as two may be written at once.
    let temporary = tempfile::Builder::new()
        .prefix(".agentz-")
        .tempfile_in(folder)
        .with_context(|| format!("writing in {}", folder.display()))?
        .into_temp_path();
    projects::write_durably(path, &temporary, |file| file.write_all(bytes))
}

/// [`now`], for tests writing what a server finds as it starts.
#[cfg(test)]
pub(crate) fn now_for_test() -> u64 {
    now()
}

/// Milliseconds since the Unix epoch.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or_default()
}
