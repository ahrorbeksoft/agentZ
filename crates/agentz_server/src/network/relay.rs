//! Cloud Relay (`cloudflared` tunnel broker on `agent.1lc.uz`): lets a machine publish an
//! outbound Cloudflare Tunnel to `http://127.0.0.1:<port>` so any browser or desktop app signed
//! into the user's agentZ account can reach it without Tailscale or port forwarding.
//!
//! Linking uses an app's session once: the Worker answers with a relay credential of the
//! machine's own, which keeps its tunnel up from then on ([`api`]) and works on nothing else
//! of the account's, and with the account and key that devices' access credentials are
//! checked against ([`super::account_access`]). No device token is made for it: devices
//! reach a relay only with short-lived access from the account. A link made before kept the
//! linking session and a device token every device held; its server swaps the session for a
//! credential as it starts, and revokes the token ([`StoredRelay::session_token`]).

mod api;
mod cloudflared;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentz_protocol::network::{DeviceId, RelayLinkGrant, RelayState, RelayStatus, ServerIdentity};
use anyhow::{Context as _, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use super::Network;
use super::account_access::AccessKey;
use api::{Ensured, HeartbeatError, RelayApiError, delete_tunnel, ensure_tunnel, send_heartbeat};

const RELAY_FILE: &str = "relay.json";
/// A second in tests, which watch heartbeats go.
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 60 });
const STABLE_UPTIME: Duration = Duration::from_secs(30);
const MAX_BACKOFF: Duration = Duration::from_secs(60);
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

/// Live Cloud Relay runtime held inside [`super::Network`].
pub(super) struct RelayRuntime {
    stored: Option<StoredRelay>,
    state: RelayState,
    error: Option<String>,
    cloudflared_installed: bool,
    task: Option<tokio::task::JoinHandle<()>>,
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

    /// Links this machine to the user's Cloud Relay account with an app's session, which it
    /// uses once and doesn't keep, provisions its Cloudflare Tunnel, starts `cloudflared`,
    /// and returns the relay hostname for the account's vault.
    ///
    /// One at a time, and already linked to the same account it answers as it did, without
    /// linking again: each link replaces the machine's relay credential. `automatic` is a
    /// signed-in app turning it on by itself, refused where someone turned it off or where
    /// another account linked it.
    pub(crate) async fn enable_relay(
        &self,
        base_url: String,
        session_token: String,
        account_username: String,
        automatic: bool,
    ) -> Result<RelayLinkGrant> {
        let _linking = self.inner.relay_linking.lock().await;
        let base_url = base_url.trim().trim_end_matches('/').to_string();
        let account_username = account_username.trim().to_string();
        if base_url.is_empty() || session_token.trim().is_empty() {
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
            return Ok(grant);
        }
        match self
            .link_relay(identity, base_url, session_token, account_username)
            .await
        {
            Ok(grant) => Ok(grant),
            Err(error) => {
                // Shown where the switch is, on every app, while it stays off.
                let mut relay = self.inner.relay.lock();
                if relay.linked().is_none() {
                    relay.error = Some(format!("{error:#}"));
                }
                drop(relay);
                self.poke();
                Err(error)
            }
        }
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

    async fn link_relay(
        &self,
        identity: ServerIdentity,
        base_url: String,
        session_token: String,
        account_username: String,
    ) -> Result<RelayLinkGrant> {
        // Make sure the local HTTP/WS listener is running so `cloudflared` has a port to target.
        if self.port().is_none() {
            self.apply(false).await;
        }
        let port = self
            .port()
            .context("network listener is not running; cannot start Cloud Relay")?;

        let ensured = ensure_tunnel(
            &base_url,
            &session_token,
            &identity.machine_id,
            &identity.name,
            port,
        )
        .await
        .map_err(|error| match error {
            RelayApiError::Unauthorized(msg) => anyhow!("{msg}"),
            RelayApiError::Other(err) => err,
        })?;
        let hostname = ensured.hostname.clone();
        let (stored, tunnel_token) = linked_with(ensured, base_url, account_username)?;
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
        )
        .await?;
        let (upgraded, tunnel_token) = linked_with(
            ensured,
            stored.base_url.clone(),
            stored.account_username.clone(),
        )?;
        save_stored(&self.inner.folder, &upgraded)?;
        if let Some(device) = &stored.device_id {
            self.revoke_legacy_relay_device(device);
        }
        self.inner.relay.lock().stored = Some(upgraded);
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
    fn relay_link_removed(&self) {
        {
            let mut relay = self.inner.relay.lock();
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
        save_stored(&self.inner.folder, &turned_off)?;
        let previous = {
            let mut relay = self.inner.relay.lock();
            relay.stop_task();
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
        let network = self.clone();
        let handle = self.inner.runtime.spawn(async move {
            network.relay_supervisor_loop(initial_token).await;
        });
        self.inner.relay.lock().task = Some(handle);
    }

    async fn relay_supervisor_loop(&self, mut cached_token: Option<String>) {
        let mut backoff = Duration::from_secs(2);
        let mut use_http2 = false;

        loop {
            let stored = {
                let relay = self.inner.relay.lock();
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
                    RelayState::Connecting,
                    Some("Waiting for local network listener…".into()),
                );
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            };

            let binary = match self.cloudflared().await {
                Ok(path) => {
                    self.inner.relay.lock().cloudflared_installed = true;
                    path
                }
                Err(error) => {
                    self.set_relay_state(
                        RelayState::Error,
                        Some(format!("cloudflared unavailable: {error:#}")),
                    );
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(MAX_BACKOFF);
                    continue;
                }
            };

            let provisioned = match (cached_token.take(), &stored.relay_token) {
                (Some(token), _) => Ok(token),
                (None, Some(relay_token)) => {
                    self.set_relay_state(RelayState::Connecting, None);
                    ensure_tunnel(
                        &stored.base_url,
                        relay_token,
                        &identity.machine_id,
                        &identity.name,
                        port,
                    )
                    .await
                    .map(|ensured| self.note_ensured(stored.clone(), ensured))
                }
                (None, None) if !stored.session_token.is_empty() => {
                    self.set_relay_state(RelayState::Connecting, None);
                    self.upgrade_legacy_link(&stored, &identity, port).await
                }
                (None, None) => Err(RelayApiError::Unauthorized(LINK_REMOVED.to_string())),
            };
            let tunnel_token = match provisioned {
                Ok(token) => token,
                Err(RelayApiError::Unauthorized(msg)) => {
                    log::warn!("Cloud Relay's link was refused: {msg}");
                    self.relay_link_removed();
                    break;
                }
                Err(RelayApiError::Other(error)) => {
                    self.set_relay_state(RelayState::Error, Some(format!("{error:#}")));
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(MAX_BACKOFF);
                    continue;
                }
            };
            // What the loop beats with: the credential the upgrade or link left.
            let Some(relay_token) = self
                .inner
                .relay
                .lock()
                .linked()
                .and_then(|linked| linked.relay_token.clone())
            else {
                self.relay_link_removed();
                break;
            };

            let protocol = if use_http2 { "http2" } else { "quic" };
            let mut command = Command::new(&binary);
            command
                .args(["tunnel", "--no-autoupdate", "--protocol", protocol, "run"])
                .env("TUNNEL_TOKEN", &tunnel_token)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::piped())
                .kill_on_drop(true);

            let mut child = match command.spawn() {
                Ok(child) => child,
                Err(error) => {
                    self.set_relay_state(
                        RelayState::Error,
                        Some(format!("failed to start cloudflared: {error}")),
                    );
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(MAX_BACKOFF);
                    continue;
                }
            };

            let started_at = Instant::now();
            self.set_relay_state(RelayState::Connected, None);

            let mut heartbeat = tokio::time::interval(HEARTBEAT_INTERVAL);
            heartbeat.tick().await;
            let mut needs_reprovision = false;
            let mut link_removed = false;

            let exit_status = loop {
                tokio::select! {
                    status = child.wait() => break Some(status),
                    _ = heartbeat.tick() => {
                        let current_port = self.port().unwrap_or(port);
                        match send_heartbeat(
                            &stored.base_url,
                            &relay_token,
                            &identity.machine_id,
                            &identity.name,
                            current_port,
                        ).await {
                            Ok(beat) => self.note_access(beat.account_id, beat.access_key),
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
                self.relay_link_removed();
                break;
            }
            if needs_reprovision {
                backoff = Duration::from_secs(2);
                continue;
            }

            let uptime = started_at.elapsed();
            if uptime >= STABLE_UPTIME {
                backoff = Duration::from_secs(2);
            } else {
                // Fast exit on QUIC often means UDP/7844 is blocked; fall back to HTTP/2.
                use_http2 = !use_http2;
                backoff = (backoff * 2).min(MAX_BACKOFF);
            }
            let detail = match exit_status {
                Some(Ok(status)) => format!("cloudflared exited ({status}); reconnecting…"),
                Some(Err(error)) => format!("cloudflared wait failed: {error}"),
                None => "cloudflared stopped; reconnecting…".to_string(),
            };
            self.set_relay_state(RelayState::Connecting, Some(detail));
            tokio::time::sleep(backoff).await;
        }
    }

    /// Keeps the hostname and access key a re-provisioned tunnel answered with; its token.
    fn note_ensured(&self, mut stored: StoredRelay, ensured: Ensured) -> String {
        let mut changed = stored.learn_access(ensured.account_id, ensured.access_key);
        if stored.hostname.as_deref() != Some(ensured.hostname.as_str()) {
            stored.hostname = Some(ensured.hostname);
            changed = true;
        }
        if changed {
            if let Err(error) = save_stored(&self.inner.folder, &stored) {
                log::warn!("saving relay hostname: {error:#}");
            }
            self.inner.relay.lock().stored = Some(stored);
        }
        ensured.tunnel_token
    }

    /// Keeps the account and key a heartbeat answered with, when they changed (the Worker's
    /// key rotated, say).
    fn note_access(&self, account_id: Option<String>, access_key: Option<String>) {
        let mut relay = self.inner.relay.lock();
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

    fn set_relay_state(&self, state: RelayState, error: Option<String>) {
        {
            let mut relay = self.inner.relay.lock();
            relay.state = state;
            relay.error = error;
        }
        self.poke();
    }
}

/// The link a session's ensure answered with: the machine's credential, the account and
/// key access is checked with, and the tunnel's token.
fn linked_with(
    ensured: Ensured,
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
