//! Network access (design/network-access, step 1 of its plan): a listener, off by default and
//! switched per machine in Settings › Sharing, on one port (7400 or the next free one).
//!
//! - **This network** listens on the machine's addresses ([`addresses`]), TLS only, with the
//!   server's own key ([`identity`]), which an app pins when it pairs.
//! - **Browsers** lets in WebSockets at `/connect` from `https://agent.1lc.uz` alone
//!   ([`websocket`]), and listens on 127.0.0.1 in plain HTTP, where `tailscale serve` hands
//!   them over with a real certificate.
//!
//! Each connection is told apart by its first bytes ([`listener`]): TLS, then HTTP or the
//! framed protocol. Either way it first proves it's a device let in, by token or by pairing
//! ([`pairing`]), and then runs the same protocol as the socket. Revoking a device closes its
//! connections.

mod addresses;
mod identity;
mod listener;
mod pairing;
mod websocket;

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agentz_protocol::network::{
    DEFAULT_PORT, DeviceGrant, DeviceId, DeviceKind, DeviceRoute, NetworkHello, NetworkResponse,
    NetworkSettings, NetworkStatus, PAIRING_LIFETIME_MS, PairingOffer,
};
use agentz_protocol::{ErrorResponse, Response};
use anyhow::{Context as _, Result, anyhow, bail};
use futures::channel::{mpsc, oneshot};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::ServerHandle;
use crate::server::{ClientId, Input};

use identity::Identity;
use pairing::{Devices, Offers};

/// How long a server taking over from another waits for its port, which the one before
/// holds until it has handed off.
const PORT_WAIT: Duration = Duration::from_secs(10);
/// How many ports past the first one are tried.
const PORT_RANGE: u16 = 100;

/// What `network/settings.json` keeps: Sharing's switches and the port taken. A port of 0
/// has the system pick one each time, for tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct StoredSettings {
    #[serde(default)]
    this_network: bool,
    #[serde(default)]
    browsers: bool,
    #[serde(default)]
    port: Option<u16>,
}

impl StoredSettings {
    fn switches(&self) -> NetworkSettings {
        NetworkSettings {
            this_network: self.this_network,
            browsers: self.browsers,
        }
    }

    /// Where the listener binds: every address for this network, else 127.0.0.1 for
    /// browsers behind `tailscale serve`.
    fn host(&self, this_network_host: IpAddr) -> Option<IpAddr> {
        if self.this_network {
            Some(this_network_host)
        } else if self.browsers {
            Some(IpAddr::V4(Ipv4Addr::LOCALHOST))
        } else {
            None
        }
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
    identity: Mutex<Option<Identity>>,
    /// Starting and stopping the listener, one at a time.
    applying: tokio::sync::Mutex<()>,
    state: Mutex<State>,
}

struct State {
    settings: StoredSettings,
    /// Where This network binds: every address, or 127.0.0.1 in tests.
    this_network_host: IpAddr,
    listening: Option<Listening>,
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
    /// The clients showing Settings › Sharing.
    watchers: HashSet<ClientId>,
    /// Something they show changed since they were last sent it.
    changed: bool,
    status_sent: Option<NetworkStatus>,
}

struct Listening {
    address: SocketAddr,
    accept: tokio::task::AbortHandle,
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
        Self {
            inner: Arc::new(Inner {
                folder,
                runtime,
                inputs,
                server: Mutex::new(None),
                identity: Mutex::new(None),
                applying: tokio::sync::Mutex::new(()),
                state: Mutex::new(State {
                    settings,
                    this_network_host: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
                    listening: None,
                    error: None,
                    devices,
                    offers: Offers::default(),
                    connections: HashMap::new(),
                    next_connection: 0,
                    pairing_waiters: HashMap::new(),
                    watchers: HashSet::new(),
                    changed: false,
                    status_sent: None,
                }),
            }),
        }
    }

    /// Listens as the settings say, now that the server can serve the devices let in.
    pub(crate) fn start(&self, server: ServerHandle) {
        *self.inner.server.lock() = Some(server);
        let network = self.clone();
        self.inner
            .runtime
            .spawn(async move { network.apply(true).await });
    }

    /// Stops listening and closes every device's connections, as the server stops.
    pub(crate) fn stop(&self) {
        let mut state = self.inner.state.lock();
        if let Some(listening) = state.listening.take() {
            listening.accept.abort();
        }
        state.connections.clear();
        self.inner.server.lock().take();
    }

    /// Changes Sharing's switches, saved; [`Self::apply`] then listens as they say.
    pub(crate) fn set_settings(&self, settings: NetworkSettings) -> Result<()> {
        let mut state = self.inner.state.lock();
        state.settings.this_network = settings.this_network;
        state.settings.browsers = settings.browsers;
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
                state.settings.host(state.this_network_host),
                state
                    .listening
                    .as_ref()
                    .map(|listening| listening.address.ip()),
                state.settings.port,
            )
        };
        if wanted == current {
            return;
        }
        self.stop_listening();
        let Some(host) = wanted else {
            self.inner.state.lock().offers.clear();
            return;
        };
        let started = async {
            let tls = self.identity()?.server_config()?;
            let listener = bind(host, saved_port, wait_for_port).await?;
            let address = listener
                .local_addr()
                .context("reading the listener's address")?;
            Ok::<_, anyhow::Error>((listener, address, tls))
        }
        .await;
        let mut state = self.inner.state.lock();
        state.changed = true;
        match started {
            Ok((listener, address, tls)) => {
                log::info!("listening for devices on {address}");
                if state.settings.port != Some(0) && state.settings.port != Some(address.port()) {
                    state.settings.port = Some(address.port());
                    if let Err(error) = save_settings(&self.inner.folder, &state.settings) {
                        log::error!("{error:#}");
                    }
                }
                let accept = self
                    .inner
                    .runtime
                    .spawn(listener::accept(self.clone(), listener, tls))
                    .abort_handle();
                state.listening = Some(Listening { address, accept });
                state.error = None;
            }
            Err(error) => {
                log::error!("failed to listen for devices: {error:#}");
                state.error = Some(format!("{error:#}"));
            }
        }
        drop(state);
        self.poke();
    }

    fn stop_listening(&self) {
        let mut state = self.inner.state.lock();
        if let Some(listening) = state.listening.take() {
            log::info!("stopped listening for devices on {}", listening.address);
            listening.accept.abort();
            // What came in over it goes with it.
            state.connections.clear();
            state.changed = true;
        }
        state.error = None;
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
                .as_ref()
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
        }
    }

    pub(crate) fn watch(&self, client: ClientId, watches: bool) {
        let mut state = self.inner.state.lock();
        if watches {
            state.watchers.insert(client);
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

    /// Where a device reaches this machine, for a pairing link: this network's first
    /// address while it listens there, else 127.0.0.1, where `tailscale serve` hands
    /// browsers over.
    fn pairing_address(&self) -> Result<String> {
        let state = self.inner.state.lock();
        let Some(listening) = &state.listening else {
            bail!(
                "Network access is off here. Turn on This network or Browsers in Settings › \
                 Sharing first."
            );
        };
        let port = listening.address.port();
        let host = match addresses::this_network().first() {
            Some(address) if state.settings.this_network => address.to_string(),
            _ => Ipv4Addr::LOCALHOST.to_string(),
        };
        Ok(format!("{host}:{port}"))
    }

    pub(crate) fn create_pairing(&self) -> Result<PairingOffer> {
        let address = self.pairing_address()?;
        let offer = self.inner.state.lock().offers.create(&address, now())?;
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
    fn admit(&self, hello: NetworkHello) -> Result<(DeviceId, Option<String>), String> {
        let now = now();
        let mut state = self.inner.state.lock();
        let admitted = match hello {
            NetworkHello::Token(token) => state
                .devices
                .authenticate(&token, now)
                .map(|device| (device, None))
                .map_err(|refusal| refusal.message()),
            NetworkHello::Pair { code, name, kind } => match state.offers.redeem(&code, now) {
                Ok(offer) => {
                    let (device, token) = state
                        .devices
                        .add(&name, kind, now)
                        .map_err(|error| format!("{error:#}"))?;
                    log::info!("paired {} ({})", device.name, kind.label());
                    let waiters = state.pairing_waiters.remove(&offer).unwrap_or_default();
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

/// Binds the port taken before, or the first free one from 7400.
async fn bind(
    host: IpAddr,
    saved: Option<u16>,
    wait_for_port: bool,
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
        None => DEFAULT_PORT,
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
    match std::fs::read(&path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", path.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(StoredSettings::default()),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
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
    let mut file = tempfile::NamedTempFile::new_in(folder)
        .with_context(|| format!("writing in {}", folder.display()))?;
    file.write_all(bytes)
        .with_context(|| format!("writing {}", path.display()))?;
    // NamedTempFile is made readable by its owner alone.
    file.persist(path)
        .with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

/// Milliseconds since the Unix epoch.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or_default()
}
