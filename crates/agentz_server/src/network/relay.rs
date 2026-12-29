//! Cloud Relay (`cloudflared` tunnel broker on `agent.1lc.uz`): lets a machine publish an
//! outbound Cloudflare Tunnel to `http://127.0.0.1:<port>` so any browser or desktop app signed
//! into the user's agentZ account can reach it without Tailscale or port forwarding.
//!
//! An app links it with its session, which stays with the app: that opens every machine of
//! the account, and the server only needs what the Worker answered it with, a relay credential
//! of the machine's own, which keeps its tunnel up from then on ([`api`]) and works on nothing
//! else of the account's, and the account and key that devices' access credentials are checked
//! against ([`super::account_access`]). No device token is made for it: devices
//! reach a relay only with short-lived access from the account. A link made before kept the
//! linking session and a device token every device held; its server swaps the session for a
//! credential as it starts, and revokes the token ([`StoredRelay::session_token`]).

mod api;
mod cloudflared;
mod connection;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentz_protocol::network::{
    DeviceId, RelayLinkGrant, RelayPreparation, RelayState, RelayStatus, RelayTunnel,
    ServerIdentity,
};
use anyhow::{Context as _, Result, anyhow, bail};
use parking_lot::MutexGuard;
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use super::Network;
use super::account_access::AccessKey;
use api::{HeartbeatError, RelayApiError, delete_tunnel, ensure_tunnel, send_heartbeat};
use connection::{TunnelChange, TunnelConnection};

const RELAY_FILE: &str = "relay.json";
/// A second in tests, which watch heartbeats go.
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 60 });
const STABLE_UPTIME: Duration = Duration::from_secs(30);
const MAX_BACKOFF: Duration = Duration::from_secs(60);
/// How long an app has to bring the tunnel it asked the account for: more than its request
/// waits. Another app's link, or turning the relay off, waits as long at most.
const LINK_WAIT: Duration = Duration::from_secs(30);
/// The waits after a download of `cloudflared` that went on for a while and failed: each try
/// can take tens of MB. One that fails at once, as offline, is tried again as anything else.
const DOWNLOAD_BACKOFF: Duration = Duration::from_secs(5 * 60);
const MAX_DOWNLOAD_BACKOFF: Duration = Duration::from_secs(60 * 60);
/// How often `cloudflared` is asked whether it has a connection while it has none…
const CONNECTING_POLL: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 1000 });
/// …and once it has.
const CONNECTED_POLL: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 30_000 });
/// How long without a connection `cloudflared` runs before it's started again. By itself it
/// goes from QUIC to HTTP/2, on a network that blocks UDP, only when it never connected with
/// QUIC since it started, and takes about two minutes for it. A new one also learns whether
/// its tunnel is gone.
const RESTART_UNCONNECTED: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 4 * 60 });
/// How long a `cloudflared` that can't be asked is shown as connecting.
const UNANSWERED_CONNECTS: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 15 });
const NO_CONNECTION: &str = "No connection to Cloudflare; trying again.";
/// Shown once the Worker no longer knows this machine's relay credential: Cloud Relay was
/// unlinked elsewhere (the account deleted, say). A signed-in app links it again.
const LINK_REMOVED: &str = "Cloud Relay's link to this machine was removed. Turn it on again \
                            in Settings › Sharing.";

/// What `network/relay.json` persists across server restarts and update handoffs.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct StoredRelay {
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    account_username: String,
    #[serde(default)]
    hostname: Option<String>,
    /// The linked account's user id, which access credentials must name.
    #[serde(default)]
    account_id: String,
    /// This machine's own relay credential: its tunnel's ensure, heartbeats and unlinking,
    /// and nothing else of the account's.
    #[serde(default)]
    relay_token: Option<String>,
    /// The Worker's public key (URL-safe base64), which access credentials are checked with.
    #[serde(default)]
    access_key: Option<String>,
    /// Turned off in Settings › Sharing: apps don't turn it on again by themselves.
    #[serde(default)]
    turned_off_by_user: bool,
    /// A link made before relay credentials: the app session that linked it, used once on
    /// start to get one, then dropped.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    session_token: String,
    /// A link made before relay credentials: the device whose token every device of the
    /// account held for it, revoked once it has a credential.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device_id: Option<DeviceId>,
}

impl StoredRelay {
    /// Takes what the Worker said access is checked with; whether it changed.
    fn learn_access(&mut self, account_id: Option<String>, access_key: Option<String>) -> bool {
        let mut changed = false;
        if let Some(account_id) = account_id.filter(|id| !id.is_empty() && *id != self.account_id) {
            self.account_id = account_id;
            changed = true;
        }
        if let Some(key) = access_key.filter(|key| self.access_key.as_ref() != Some(key)) {
            self.access_key = Some(key);
            changed = true;
        }
        changed
    }
}

/// A link prepared for an app, which nothing else changes meanwhile: each link replaces the
/// machine's relay credential, so of two at once one would be left with a dead one.
struct PendingLink {
    link: u64,
    base_url: String,
    account_username: String,
    _linking: tokio::sync::OwnedMutexGuard<()>,
}

/// Live Cloud Relay runtime held inside [`super::Network`].
pub(super) struct RelayRuntime {
    stored: Option<StoredRelay>,
    state: RelayState,
    error: Option<String>,
    cloudflared_installed: bool,
    task: Option<tokio::task::JoinHandle<()>>,
    /// The link an app is asking the account for, and the number of the last one.
    pending_link: Option<PendingLink>,
    last_link: u64,
    /// Which supervisor is the one that runs, raised as each stops. Aborting a task stops it
    /// only at its next await, so one stopped while it's in the middle of a step on another
    /// thread finishes that step: it checks it's still the one before it changes anything,
    /// or Cloud Relay turned off showed Connected again, and could be saved as on.
    supervisor: u64,
    /// The `cloudflared` tests run in place of the real one; with none, they run none.
    #[cfg(test)]
    cloudflared_for_test: Option<PathBuf>,
}

impl RelayRuntime {
    pub(super) fn load(folder: &Path) -> Self {
        let stored = load_stored(folder)
            .map_err(|error| log::error!("loading {RELAY_FILE}: {error:#}"))
            .ok()
            .flatten();
        let data_dir = folder.parent().unwrap_or(folder);
        let cloudflared_installed = cloudflared::find_cloudflared(data_dir).is_some();
        let state = if stored.as_ref().is_some_and(|s| s.enabled) {
            RelayState::Connecting
        } else {
            RelayState::Off
        };
        Self {
            stored,
            state,
            error: None,
            cloudflared_installed,
            task: None,
            pending_link: None,
            last_link: 0,
            supervisor: 0,
            #[cfg(test)]
            cloudflared_for_test: None,
        }
    }

    /// The link to an account, while Cloud Relay is on.
    fn linked(&self) -> Option<&StoredRelay> {
        self.stored.as_ref().filter(|s| s.enabled)
    }

    pub(super) fn status(&self) -> RelayStatus {
        let linked = self.linked();
        RelayStatus {
            enabled: linked.is_some(),
            state: self.state,
            hostname: linked.and_then(|s| s.hostname.clone()),
            account: linked.map(|s| s.account_username.clone()),
            error: self.error.clone(),
            cloudflared_installed: self.cloudflared_installed,
            turned_off_by_user: self.stored.as_ref().is_some_and(|s| s.turned_off_by_user),
        }
    }

    fn supervisor_runs(&self) -> bool {
        self.task.as_ref().is_some_and(|task| !task.is_finished())
    }

    pub(super) fn stop_task(&mut self) {
        self.supervisor += 1;
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

impl Network {
    pub(super) fn relay_status(&self) -> RelayStatus {
        self.inner.relay.lock().status()
    }

    /// The Worker's key and the account access credentials must name, while it's linked.
    pub(super) fn relay_access_key(&self) -> Option<(AccessKey, String)> {
        let relay = self.inner.relay.lock();
        let linked = relay.linked()?;
        if linked.account_id.is_empty() {
            return None;
        }
        let key = AccessKey::parse(linked.access_key.as_deref()?)
            .map_err(|error| log::warn!("{error:#}"))
            .ok()?;
        Some((key, linked.account_id.clone()))
    }

    pub(super) fn stop_relay(&self) {
        self.inner.relay.lock().stop_task();
    }

    /// Starts the managed `cloudflared` supervisor if `relay.json` has Cloud Relay enabled.
    pub(super) fn sync_relay(&self) {
        let should_start = {
            let relay = self.inner.relay.lock();
            relay.stored.as_ref().is_some_and(|s| s.enabled) && relay.task.is_none()
        };
        if !should_start {
            return;
        }
        self.spawn_relay_supervisor(None);
    }

    /// Gets ready for an app to link this machine to the user's Cloud Relay account: where
    /// its tunnel is to lead, or, already linked to the same account, the grant it gave,
    /// without linking again. [`Self::link_relay`] goes on with what the account answers.
    /// `automatic` is a signed-in app turning it on by itself, refused where someone turned
    /// it off or where another account linked it.
    pub(crate) async fn prepare_relay(
        &self,
        base_url: String,
        account_username: String,
        automatic: bool,
    ) -> Result<RelayPreparation> {
        let linking = self.inner.relay_linking.clone().lock_owned().await;
        let base_url = base_url.trim().trim_end_matches('/').to_string();
        let account_username = account_username.trim().to_string();
        if base_url.is_empty() {
            bail!("Sign in to your agentZ account first.");
        }
        let identity = self.server_identity().context("server is still starting")?;
        {
            let relay = self.inner.relay.lock();
            if automatic && relay.stored.as_ref().is_some_and(|s| s.turned_off_by_user) {
                bail!("Cloud Relay was turned off on this machine.");
            }
            if automatic
                && let Some(linked) = relay.linked()
                && !same_account(linked, &base_url, &account_username)
            {
                bail!(
                    "Cloud Relay here is linked to @{}.",
                    linked.account_username
                );
            }
        }
        if let Some(grant) = self.current_grant(&identity, &base_url, &account_username) {
            return Ok(RelayPreparation::Linked(grant));
        }
        // The local HTTP/WS listener has to run for `cloudflared` to have a port to target.
        if self.port().is_none() {
            self.apply(false).await;
        }
        let Some(port) = self.port() else {
            return Err(self.link_failed(anyhow!(
                "network listener is not running; cannot start Cloud Relay"
            )));
        };
        let link = {
            let mut relay = self.inner.relay.lock();
            relay.last_link += 1;
            let link = relay.last_link;
            relay.pending_link = Some(PendingLink {
                link,
                base_url,
                account_username,
                _linking: linking,
            });
            link
        };
        let network = self.clone();
        self.inner.runtime.spawn(async move {
            tokio::time::sleep(LINK_WAIT).await;
            // An app that went away meanwhile keeps no other from linking it.
            network.take_pending_link(link);
        });
        Ok(RelayPreparation::NeedsTunnel {
            link,
            name: identity.name,
            port,
            apps: self.apps_version(),
        })
    }

    fn take_pending_link(&self, link: u64) -> Option<PendingLink> {
        self.inner
            .relay
            .lock()
            .pending_link
            .take_if(|pending| pending.link == link)
    }

    /// Links the machine as prepared, with the tunnel the account gave the app for it, and
    /// starts `cloudflared`. Returns the relay's hostname for the account's vault.
    pub(crate) fn link_relay(
        &self,
        link: u64,
        tunnel: Result<RelayTunnel, String>,
    ) -> Result<RelayLinkGrant> {
        let linked = self
            .take_pending_link(link)
            .context("linking took too long; try again")
            .and_then(|pending| {
                let tunnel = tunnel.map_err(|error| anyhow!("{error}"))?;
                self.linked_with_tunnel(pending, tunnel)
            });
        linked.map_err(|error| self.link_failed(error))
    }

    /// Shows why the link failed where the switch is, on every app, while it stays off.
    fn link_failed(&self, error: anyhow::Error) -> anyhow::Error {
        {
            let mut relay = self.inner.relay.lock();
            if relay.linked().is_none() {
                relay.error = Some(format!("{error:#}"));
            }
        }
        self.poke();
        error
    }

    /// The grant given when it was linked, while it's linked to this account with a relay
    /// credential of its own. A supervisor that stopped starts again.
    fn current_grant(
        &self,
        identity: &ServerIdentity,
        base_url: &str,
        account_username: &str,
    ) -> Option<RelayLinkGrant> {
        let hostname = {
            let mut relay = self.inner.relay.lock();
            let linked = relay
                .linked()
                .filter(|linked| same_account(linked, base_url, account_username))
                .filter(|linked| linked.relay_token.is_some())?;
            let hostname = linked.hostname.clone()?;
            if relay.supervisor_runs() {
                Some((hostname, false))
            } else {
                relay.stop_task();
                relay.state = RelayState::Connecting;
                relay.error = None;
                Some((hostname, true))
            }
        };
        let (hostname, restart) = hostname?;
        if restart {
            self.poke();
            self.spawn_relay_supervisor(None);
        }
        Some(RelayLinkGrant {
            machine_id: identity.machine_id.clone(),
            name: identity.name.clone(),
            hostname,
        })
    }

    fn linked_with_tunnel(
        &self,
        pending: PendingLink,
        tunnel: RelayTunnel,
    ) -> Result<RelayLinkGrant> {
        let identity = self.server_identity().context("server is still starting")?;
        let hostname = tunnel.hostname.clone();
        let PendingLink {
            base_url,
            account_username,
            _linking,
            ..
        } = pending;
        let (stored, tunnel_token) = linked_with(tunnel, base_url, account_username)?;
        let previous = self.inner.relay.lock().stored.clone();
        save_stored(&self.inner.folder, &stored)?;
        if previous
            .as_ref()
            .is_none_or(|previous| !previous.enabled || previous.account_id != stored.account_id)
        {
            // Another account's devices, or one unlinked meanwhile, go.
            self.close_account_access();
        }
        if let Some(device) = previous.and_then(|previous| previous.device_id) {
            self.revoke_legacy_relay_device(&device);
        }

        {
            let mut relay = self.inner.relay.lock();
            relay.stop_task();
            relay.stored = Some(stored);
            relay.state = RelayState::Connecting;
            relay.error = None;
        }
        self.poke();
        self.spawn_relay_supervisor(Some(tunnel_token));

        Ok(RelayLinkGrant {
            machine_id: identity.machine_id,
            name: identity.name,
            hostname,
        })
    }

    /// Swaps the session a link made before relay credentials kept for a credential of the
    /// machine's own, and revokes the device token every device held for it: what the
    /// supervisor does first for such a link. Answers with the tunnel's token.
    async fn upgrade_legacy_link(
        &self,
        supervisor: u64,
        stored: &StoredRelay,
        identity: &ServerIdentity,
        port: u16,
    ) -> std::result::Result<String, RelayApiError> {
        let ensured = ensure_tunnel(
            &stored.base_url,
            &stored.session_token,
            &identity.machine_id,
            &identity.name,
            port,
            self.apps_version(),
        )
        .await?;
        let (upgraded, tunnel_token) = linked_with(
            ensured,
            stored.base_url.clone(),
            stored.account_username.clone(),
        )?;
        {
            let Some(mut relay) = self.supervised(supervisor) else {
                return Err(RelayApiError::Other(anyhow!("Cloud Relay was stopped")));
            };
            save_stored(&self.inner.folder, &upgraded)?;
            relay.stored = Some(upgraded);
        }
        if let Some(device) = &stored.device_id {
            self.revoke_legacy_relay_device(device);
        }
        log::info!("Cloud Relay's link has a credential of its own now");
        Ok(tunnel_token)
    }

    /// Removes the device whose token a link made before relay credentials gave every
    /// device, and closes its connections.
    fn revoke_legacy_relay_device(&self, device: &DeviceId) {
        let mut state = self.inner.state.lock();
        state.devices.remove(device);
        state.connections.remove(device);
    }

    /// The Worker no longer knows this machine's link: it's not linked any more, which
    /// signed-in apps see, and link again with their session.
    fn relay_link_removed(&self, supervisor: u64) {
        {
            let Some(mut relay) = self.supervised(supervisor) else {
                return;
            };
            if let Some(stored) = relay.stored.as_mut() {
                stored.enabled = false;
                stored.relay_token = None;
                stored.session_token.clear();
                if let Err(error) = save_stored(&self.inner.folder, stored) {
                    log::warn!("saving the relay's state: {error:#}");
                }
            }
            relay.state = RelayState::Off;
            relay.error = Some(LINK_REMOVED.to_string());
        }
        self.close_account_access();
        self.poke();
    }

    /// Stops `cloudflared`, unlinks the machine on `agent.1lc.uz` (which revokes its relay
    /// credential), and closes the connections the account's devices have here.
    /// It stays off: `turned_off_by_user` keeps apps from turning it on by themselves.
    pub(crate) async fn disable_relay(&self) -> Result<()> {
        let _linking = self.inner.relay_linking.lock().await;
        let turned_off = StoredRelay {
            turned_off_by_user: true,
            ..StoredRelay::default()
        };
        let previous = {
            let mut relay = self.inner.relay.lock();
            // Saved once the supervisor stopped, so a step it was in the middle of can't
            // save the link over it.
            relay.stop_task();
            if let Err(error) = save_stored(&self.inner.folder, &turned_off) {
                // Still on, as it's kept.
                drop(relay);
                self.sync_relay();
                return Err(error);
            }
            relay.state = RelayState::Off;
            relay.error = None;
            relay.stored.replace(turned_off).filter(|s| s.enabled)
        };
        self.close_account_access();

        if let Some(stored) = previous {
            if let Some(device) = &stored.device_id {
                self.revoke_legacy_relay_device(device);
            }
            let credential = stored
                .relay_token
                .clone()
                .unwrap_or_else(|| stored.session_token.clone());
            if let Some(identity) = self.server_identity()
                && !credential.is_empty()
                && let Err(error) =
                    delete_tunnel(&stored.base_url, &credential, &identity.machine_id).await
            {
                log::warn!("deleting remote relay tunnel failed: {error:#}");
            }
        }
        self.poke();
        Ok(())
    }

    fn spawn_relay_supervisor(&self, initial_token: Option<String>) {
        let mut relay = self.inner.relay.lock();
        relay.stop_task();
        let supervisor = relay.supervisor;
        let network = self.clone();
        relay.task = Some(self.inner.runtime.spawn(async move {
            network
                .relay_supervisor_loop(supervisor, initial_token)
                .await;
        }));
    }

    /// The relay's runtime, while `supervisor` is the one that runs.
    fn supervised(&self, supervisor: u64) -> Option<MutexGuard<'_, RelayRuntime>> {
        let relay = self.inner.relay.lock();
        (relay.supervisor == supervisor).then_some(relay)
    }

    async fn relay_supervisor_loop(&self, supervisor: u64, mut cached_token: Option<String>) {
        let mut backoff = Duration::from_secs(2);
        let mut download_backoff = DOWNLOAD_BACKOFF;

        loop {
            let stored = {
                let Some(relay) = self.supervised(supervisor) else {
                    break;
                };
                match relay.stored.clone().filter(|s| s.enabled) {
                    Some(stored) => stored,
                    None => break,
                }
            };
            let Some(identity) = self.server_identity() else {
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            };
            let Some(port) = self.port() else {
                self.set_relay_state(
                    supervisor,
                    RelayState::Connecting,
                    Some("Waiting for local network listener…".into()),
                );
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            };

            let looking_since = Instant::now();
            let binary = match self.cloudflared().await {
                Ok(path) => {
                    if let Some(mut relay) = self.supervised(supervisor) {
                        relay.cloudflared_installed = true;
                    }
                    path
                }
                Err(error) => {
                    self.set_relay_state(
                        supervisor,
                        RelayState::Error,
                        Some(format!("cloudflared unavailable: {error:#}")),
                    );
                    if looking_since.elapsed() >= STABLE_UPTIME {
                        tokio::time::sleep(download_backoff).await;
                        download_backoff = (download_backoff * 2).min(MAX_DOWNLOAD_BACKOFF);
                    } else {
                        tokio::time::sleep(backoff).await;
                        backoff = (backoff * 2).min(MAX_BACKOFF);
                    }
                    continue;
                }
            };

            let provisioned = match (cached_token.take(), &stored.relay_token) {
                (Some(token), _) => Ok(token),
                (None, Some(relay_token)) => {
                    self.set_relay_state(supervisor, RelayState::Connecting, None);
                    ensure_tunnel(
                        &stored.base_url,
                        relay_token,
                        &identity.machine_id,
                        &identity.name,
                        port,
                        self.apps_version(),
                    )
                    .await
                    .map(|ensured| self.note_ensured(supervisor, stored.clone(), ensured))
                }
                (None, None) if !stored.session_token.is_empty() => {
                    self.set_relay_state(supervisor, RelayState::Connecting, None);
                    self.upgrade_legacy_link(supervisor, &stored, &identity, port)
                        .await
                }
                (None, None) => Err(RelayApiError::Unauthorized(LINK_REMOVED.to_string())),
            };
            let tunnel_token = match provisioned {
                Ok(token) => token,
                Err(RelayApiError::Unauthorized(msg)) => {
                    log::warn!("Cloud Relay's link was refused: {msg}");
                    self.relay_link_removed(supervisor);
                    break;
                }
                Err(RelayApiError::Other(error)) => {
                    self.set_relay_state(supervisor, RelayState::Error, Some(format!("{error:#}")));
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(MAX_BACKOFF);
                    continue;
                }
            };
            // What the loop beats with: the credential the upgrade or link left.
            let Some(relay_token) = self
                .supervised(supervisor)
                .and_then(|relay| relay.linked().and_then(|linked| linked.relay_token.clone()))
            else {
                self.relay_link_removed(supervisor);
                break;
            };

            let metrics_port = free_loopback_port();
            let mut command = Command::new(&binary);
            command.args(["tunnel", "--no-autoupdate"]);
            if let Some(port) = metrics_port {
                command.args(["--metrics", &format!("127.0.0.1:{port}")]);
            }
            // With no protocol named: told one, `cloudflared` never tries the other.
            command
                .arg("run")
                .env("TUNNEL_TOKEN", &tunnel_token)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                // Nothing reads its log, and a pipe nobody reads fills: `cloudflared` then
                // stops for good at its next line, still running with no connection.
                .stderr(std::process::Stdio::null())
                .kill_on_drop(true);

            let mut child = match command.spawn() {
                Ok(child) => child,
                Err(error) => {
                    self.set_relay_state(
                        supervisor,
                        RelayState::Error,
                        Some(format!("failed to start cloudflared: {error}")),
                    );
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(MAX_BACKOFF);
                    continue;
                }
            };

            let started_at = Instant::now();
            self.set_relay_state(supervisor, RelayState::Connecting, None);

            let mut connection = TunnelConnection::new(metrics_port);
            let mut unconnected = false;
            let mut heartbeat = tokio::time::interval(HEARTBEAT_INTERVAL);
            heartbeat.tick().await;
            let mut needs_reprovision = false;
            let mut link_removed = false;

            let exit_status = loop {
                tokio::select! {
                    status = child.wait() => break Some(status),
                    change = connection.next_change() => match change {
                        TunnelChange::Connected => {
                            self.set_relay_state(supervisor, RelayState::Connected, None);
                        }
                        TunnelChange::Lost => self.set_relay_state(
                            supervisor,
                            RelayState::Connecting,
                            Some(NO_CONNECTION.into()),
                        ),
                        TunnelChange::GaveUp => {
                            log::info!("starting cloudflared again: it has had no connection");
                            unconnected = true;
                            if let Err(error) = child.kill().await {
                                log::debug!("killing cloudflared with no connection: {error}");
                            }
                            break None;
                        }
                    },
                    _ = async {
                        tokio::select! {
                            _ = heartbeat.tick() => {}
                            // The Worker sends no more calls here, or some again, at once.
                            () = self.inner.apps_switched.notified() => {}
                        }
                    } => {
                        let current_port = self.port().unwrap_or(port);
                        match send_heartbeat(
                            &stored.base_url,
                            &relay_token,
                            &identity.machine_id,
                            &identity.name,
                            current_port,
                            self.apps_version(),
                        ).await {
                            Ok(beat) => self.note_access(supervisor, beat.account_id, beat.access_key),
                            Err(HeartbeatError::Reclaimed) => {
                                needs_reprovision = true;
                                if let Err(error) = child.kill().await {
                                    log::debug!("killing reclaimed cloudflared: {error}");
                                }
                                break None;
                            }
                            Err(HeartbeatError::Unauthorized(msg)) => {
                                log::warn!("Cloud Relay's heartbeat was refused: {msg}");
                                link_removed = true;
                                if let Err(error) = child.kill().await {
                                    log::debug!("killing cloudflared after 401: {error}");
                                }
                                break None;
                            }
                            Err(HeartbeatError::Transient(error)) => {
                                log::warn!("relay heartbeat failed: {error:#}");
                            }
                        }
                    }
                }
            };

            if link_removed {
                self.relay_link_removed(supervisor);
                break;
            }
            if needs_reprovision || unconnected {
                backoff = Duration::from_secs(2);
                continue;
            }

            let uptime = started_at.elapsed();
            if uptime >= STABLE_UPTIME {
                backoff = Duration::from_secs(2);
            } else {
                backoff = (backoff * 2).min(MAX_BACKOFF);
            }
            let detail = match exit_status {
                Some(Ok(status)) => format!("cloudflared exited ({status}); reconnecting…"),
                Some(Err(error)) => format!("cloudflared wait failed: {error}"),
                None => "cloudflared stopped; reconnecting…".to_string(),
            };
            self.set_relay_state(supervisor, RelayState::Connecting, Some(detail));
            tokio::time::sleep(backoff).await;
        }
    }

    /// Keeps the hostname and access key a re-provisioned tunnel answered with; its token.
    fn note_ensured(
        &self,
        supervisor: u64,
        mut stored: StoredRelay,
        ensured: RelayTunnel,
    ) -> String {
        let mut changed = stored.learn_access(ensured.account_id, ensured.access_key);
        if stored.hostname.as_deref() != Some(ensured.hostname.as_str()) {
            stored.hostname = Some(ensured.hostname);
            changed = true;
        }
        if changed && let Some(mut relay) = self.supervised(supervisor) {
            if let Err(error) = save_stored(&self.inner.folder, &stored) {
                log::warn!("saving relay hostname: {error:#}");
            }
            relay.stored = Some(stored);
        }
        ensured.tunnel_token
    }

    /// Keeps the account and key a heartbeat answered with, when they changed (the Worker's
    /// key rotated, say).
    fn note_access(&self, supervisor: u64, account_id: Option<String>, access_key: Option<String>) {
        let Some(mut relay) = self.supervised(supervisor) else {
            return;
        };
        let Some(stored) = relay.stored.as_mut().filter(|stored| stored.enabled) else {
            return;
        };
        if stored.learn_access(account_id, access_key)
            && let Err(error) = save_stored(&self.inner.folder, stored)
        {
            log::warn!("saving the relay's access key: {error:#}");
        }
    }

    /// The `cloudflared` to run, downloaded if there's none; tests never run the real one.
    async fn cloudflared(&self) -> Result<PathBuf> {
        #[cfg(test)]
        {
            self.inner
                .relay
                .lock()
                .cloudflared_for_test
                .clone()
                .context("tests run no real cloudflared")
        }
        #[cfg(not(test))]
        {
            let data_dir = self.inner.folder.parent().unwrap_or(&self.inner.folder);
            cloudflared::find_or_install_cloudflared(data_dir).await
        }
    }

    fn set_relay_state(&self, supervisor: u64, state: RelayState, error: Option<String>) {
        {
            let Some(mut relay) = self.supervised(supervisor) else {
                return;
            };
            relay.state = state;
            relay.error = error;
        }
        self.poke();
    }
}

/// What the account answers an app linking the machine, for the tests that stand for one.
#[cfg(test)]
pub(crate) async fn tunnel_for_an_app(
    base_url: &str,
    session_token: &str,
    machine_id: &str,
    name: &str,
    port: u16,
    apps: u32,
) -> Result<RelayTunnel, String> {
    ensure_tunnel(base_url, session_token, machine_id, name, port, apps)
        .await
        .map_err(|error| match error {
            RelayApiError::Unauthorized(message) => message,
            RelayApiError::Other(error) => format!("{error:#}"),
        })
}

/// A port of 127.0.0.1 free just now, for `cloudflared`'s metrics.
fn free_loopback_port() -> Option<u16> {
    let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .map_err(|error| log::warn!("finding a port for cloudflared's metrics: {error}"))
        .ok()?;
    Some(listener.local_addr().ok()?.port())
}

/// The link a session's ensure answered with: the machine's credential, the account and
/// key access is checked with, and the tunnel's token.
fn linked_with(
    ensured: RelayTunnel,
    base_url: String,
    account_username: String,
) -> Result<(StoredRelay, String)> {
    let (Some(relay_token), Some(account_id), Some(access_key)) =
        (ensured.relay_token, ensured.account_id, ensured.access_key)
    else {
        bail!("agent.1lc.uz didn't give this machine a relay credential; it needs updating");
    };
    AccessKey::parse(&access_key)?;
    let stored = StoredRelay {
        enabled: true,
        base_url,
        account_username,
        hostname: Some(ensured.hostname),
        account_id,
        relay_token: Some(relay_token),
        access_key: Some(access_key),
        turned_off_by_user: false,
        session_token: String::new(),
        device_id: None,
    };
    Ok((stored, ensured.tunnel_token))
}

fn relay_path(folder: &Path) -> PathBuf {
    folder.join(RELAY_FILE)
}

fn load_stored(folder: &Path) -> Result<Option<StoredRelay>> {
    let path = relay_path(folder);
    match std::fs::read(&path) {
        Ok(bytes) => Ok(Some(
            serde_json::from_slice(&bytes)
                .with_context(|| format!("parsing {}", path.display()))?,
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

/// Only the user may read it: it holds the machine's relay credential.
fn save_stored(folder: &Path, stored: &StoredRelay) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(stored).context("encoding relay settings")?;
    super::write_private(&relay_path(folder), &bytes)
}

fn same_account(linked: &StoredRelay, base_url: &str, account_username: &str) -> bool {
    linked.base_url == base_url && linked.account_username == account_username
}

#[cfg(test)]
impl Network {
    /// Runs `path` in place of `cloudflared`.
    pub(crate) fn use_cloudflared_for_test(&self, path: PathBuf) {
        self.inner.relay.lock().cloudflared_for_test = Some(path);
    }
}
