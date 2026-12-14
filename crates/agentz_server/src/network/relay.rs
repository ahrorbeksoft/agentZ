//! Cloud Relay (`cloudflared` tunnel broker on `agent.1lc.uz`): lets a machine publish an
//! outbound Cloudflare Tunnel to `http://127.0.0.1:<port>` so any browser or desktop app signed
//! into the user's agentZ account can reach it without Tailscale or port forwarding.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentz_protocol::network::{DeviceId, DeviceKind, RelayLinkGrant, RelayState, RelayStatus};
use anyhow::{Context as _, Result, anyhow, bail};
use futures::AsyncReadExt as _;
use http_client::{AsyncBody, HttpClient as _, HttpRequestExt as _, Method, Request, StatusCode};
use reqwest_client::ReqwestClient;
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use super::{Network, now};

const RELAY_FILE: &str = "relay.json";
const HTTP_TIMEOUT: Duration = Duration::from_secs(25);
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(60);
const STABLE_UPTIME: Duration = Duration::from_secs(30);
const MAX_BACKOFF: Duration = Duration::from_secs(60);
const CLOUDFLARED_ENV: &str = "AGENTZ_CLOUDFLARED";

/// What `network/relay.json` persists across server restarts and update handoffs.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredRelay {
    enabled: bool,
    base_url: String,
    session_token: String,
    account_username: String,
    #[serde(default)]
    hostname: Option<String>,
    #[serde(default)]
    device_id: Option<DeviceId>,
}

/// Live Cloud Relay runtime held inside [`super::Network`].
pub(super) struct RelayRuntime {
    stored: Option<StoredRelay>,
    state: RelayState,
    error: Option<String>,
    cloudflared_installed: bool,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl RelayRuntime {
    pub(super) fn load(folder: &Path) -> Self {
        let stored = load_stored(folder)
            .map_err(|error| log::error!("loading {RELAY_FILE}: {error:#}"))
            .ok()
            .flatten();
        let data_dir = folder.parent().unwrap_or(folder);
        let cloudflared_installed = find_cloudflared(data_dir).is_some();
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
        }
    }

    pub(super) fn status(&self) -> RelayStatus {
        RelayStatus {
            enabled: self.stored.as_ref().is_some_and(|s| s.enabled),
            state: self.state,
            hostname: self.stored.as_ref().and_then(|s| s.hostname.clone()),
            account: self.stored.as_ref().map(|s| s.account_username.clone()),
            error: self.error.clone(),
            cloudflared_installed: self.cloudflared_installed,
        }
    }

    pub(super) fn hostname(&self) -> Option<String> {
        self.stored
            .as_ref()
            .filter(|s| s.enabled)
            .and_then(|s| s.hostname.clone())
    }

    pub(super) fn stop_task(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

#[derive(Deserialize)]
struct EnsureResponse {
    hostname: String,
    tunnel_token: String,
}

#[derive(Deserialize)]
struct ApiErrorBody {
    error: String,
    #[serde(default)]
    reclaimed: bool,
}

impl Network {
    pub(super) fn relay_status(&self) -> RelayStatus {
        self.inner.relay.lock().status()
    }

    pub(super) fn relay_hostname(&self) -> Option<String> {
        self.inner.relay.lock().hostname()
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

    /// Links this machine to the user's Cloud Relay account, provisions its Cloudflare Tunnel,
    /// starts `cloudflared`, and returns the relay hostname + device token for the E2E vault.
    pub(crate) async fn enable_relay(
        &self,
        base_url: String,
        session_token: String,
        account_username: String,
    ) -> Result<RelayLinkGrant> {
        let base_url = base_url.trim().trim_end_matches('/').to_string();
        if base_url.is_empty() || session_token.trim().is_empty() {
            bail!("Sign in to your agentZ account first.");
        }
        let identity = self.server_identity().context("server is still starting")?;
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

        // Issue a device token for this account's Cloud Relay access (replacing any old relay
        // device entry if the account changed).
        let previous_device = self
            .inner
            .relay
            .lock()
            .stored
            .as_ref()
            .and_then(|s| s.device_id.clone());
        let (device_id, device_token) = {
            let mut state = self.inner.state.lock();
            if let Some(old) = previous_device {
                state.devices.remove(&old);
                state.connections.remove(&old);
            }
            let label = format!("Cloud Relay (@{})", account_username.trim());
            let (device, token) = state.devices.add(&label, DeviceKind::App, now())?;
            (device.id, token)
        };

        let stored = StoredRelay {
            enabled: true,
            base_url,
            session_token,
            account_username: account_username.trim().to_string(),
            hostname: Some(ensured.hostname.clone()),
            device_id: Some(device_id.clone()),
        };
        save_stored(&self.inner.folder, &stored)?;

        {
            let mut relay = self.inner.relay.lock();
            relay.stop_task();
            relay.stored = Some(stored);
            relay.state = RelayState::Connecting;
            relay.error = None;
        }
        self.poke();
        self.spawn_relay_supervisor(Some(ensured.tunnel_token));

        Ok(RelayLinkGrant {
            machine_id: identity.machine_id,
            name: identity.name,
            hostname: ensured.hostname,
            device: device_id,
            token: device_token,
        })
    }

    /// Stops `cloudflared`, revokes the relay device token, and deletes the tunnel on
    /// `agent.1lc.uz`.
    pub(crate) async fn disable_relay(&self) -> Result<()> {
        let previous = {
            let mut relay = self.inner.relay.lock();
            relay.stop_task();
            relay.state = RelayState::Off;
            relay.error = None;
            relay.stored.take()
        };
        remove_stored(&self.inner.folder)?;

        if let Some(stored) = previous {
            if let Some(device_id) = stored.device_id {
                let mut state = self.inner.state.lock();
                state.devices.remove(&device_id);
                state.connections.remove(&device_id);
            }
            if let Some(identity) = self.server_identity()
                && let Err(error) = delete_tunnel(
                    &stored.base_url,
                    &stored.session_token,
                    &identity.machine_id,
                )
                .await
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

            let data_dir = self
                .inner
                .folder
                .parent()
                .unwrap_or(&self.inner.folder)
                .to_path_buf();
            let binary = match find_or_install_cloudflared(&data_dir).await {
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

            let tunnel_token = match cached_token.take() {
                Some(token) => token,
                None => {
                    self.set_relay_state(RelayState::Connecting, None);
                    match ensure_tunnel(
                        &stored.base_url,
                        &stored.session_token,
                        &identity.machine_id,
                        &identity.name,
                        port,
                    )
                    .await
                    {
                        Ok(ensured) => {
                            if stored.hostname.as_deref() != Some(ensured.hostname.as_str()) {
                                let mut updated = stored.clone();
                                updated.hostname = Some(ensured.hostname);
                                if let Err(error) = save_stored(&self.inner.folder, &updated) {
                                    log::warn!("saving relay hostname: {error:#}");
                                }
                                self.inner.relay.lock().stored = Some(updated);
                            }
                            ensured.tunnel_token
                        }
                        Err(RelayApiError::Unauthorized(msg)) => {
                            self.set_relay_state(
                                RelayState::Error,
                                Some(format!(
                                    "{msg} Re-enable Cloud Relay in Settings › Sharing."
                                )),
                            );
                            break;
                        }
                        Err(RelayApiError::Other(error)) => {
                            self.set_relay_state(RelayState::Error, Some(format!("{error:#}")));
                            tokio::time::sleep(backoff).await;
                            backoff = (backoff * 2).min(MAX_BACKOFF);
                            continue;
                        }
                    }
                }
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
            let mut auth_expired = false;

            let exit_status = loop {
                tokio::select! {
                    status = child.wait() => break Some(status),
                    _ = heartbeat.tick() => {
                        let current_port = self.port().unwrap_or(port);
                        match send_heartbeat(
                            &stored.base_url,
                            &stored.session_token,
                            &identity.machine_id,
                            &identity.name,
                            current_port,
                        ).await {
                            Ok(()) => {}
                            Err(HeartbeatError::Reclaimed) => {
                                needs_reprovision = true;
                                if let Err(error) = child.kill().await {
                                    log::debug!("killing reclaimed cloudflared: {error}");
                                }
                                break None;
                            }
                            Err(HeartbeatError::Unauthorized(msg)) => {
                                auth_expired = true;
                                self.set_relay_state(
                                    RelayState::Error,
                                    Some(format!("{msg} Re-enable Cloud Relay in Settings › Sharing.")),
                                );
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

            if auth_expired {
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

    fn set_relay_state(&self, state: RelayState, error: Option<String>) {
        {
            let mut relay = self.inner.relay.lock();
            relay.state = state;
            relay.error = error;
        }
        self.poke();
    }
}

enum RelayApiError {
    Unauthorized(String),
    Other(anyhow::Error),
}

impl From<anyhow::Error> for RelayApiError {
    fn from(error: anyhow::Error) -> Self {
        Self::Other(error)
    }
}

enum HeartbeatError {
    Reclaimed,
    Unauthorized(String),
    Transient(anyhow::Error),
}

fn relay_http_client() -> ReqwestClient {
    ReqwestClient::user_agent(concat!("agentZ-server/", env!("CARGO_PKG_VERSION")))
        .unwrap_or_else(|_| ReqwestClient::new())
}

async fn ensure_tunnel(
    base_url: &str,
    session_token: &str,
    machine_id: &str,
    name: &str,
    port: u16,
) -> std::result::Result<EnsureResponse, RelayApiError> {
    let client = relay_http_client();
    let url = format!("{base_url}/api/relay/tunnels/ensure");
    let body = serde_json::to_vec(&serde_json::json!({
        "machine_id": machine_id,
        "name": name,
        "port": port,
    }))
    .context("encoding relay ensure request")?;
    let request = Request::builder()
        .method(Method::POST)
        .uri(&url)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {session_token}"))
        .header("X-AgentZ-Client", "1")
        .timeout(HTTP_TIMEOUT)
        .body(AsyncBody::from(body))
        .context("building relay ensure request")?;
    let response = client
        .send(request)
        .await
        .with_context(|| format!("reaching {base_url}"))?;
    let status = response.status();
    let mut bytes = Vec::new();
    response
        .into_body()
        .read_to_end(&mut bytes)
        .await
        .context("reading relay ensure response")?;
    if status == StatusCode::UNAUTHORIZED {
        let msg = extract_error_message(&bytes, status);
        return Err(RelayApiError::Unauthorized(msg));
    }
    if !status.is_success() {
        return Err(RelayApiError::Other(anyhow!(
            "{}",
            extract_error_message(&bytes, status)
        )));
    }
    serde_json::from_slice(&bytes)
        .context("parsing relay ensure response")
        .map_err(RelayApiError::Other)
}

async fn send_heartbeat(
    base_url: &str,
    session_token: &str,
    machine_id: &str,
    name: &str,
    port: u16,
) -> std::result::Result<(), HeartbeatError> {
    let client = relay_http_client();
    let url = format!("{base_url}/api/relay/tunnels/{machine_id}/heartbeat");
    let body = serde_json::to_vec(&serde_json::json!({
        "name": name,
        "port": port,
    }))
    .map_err(|e| HeartbeatError::Transient(e.into()))?;
    let request = Request::builder()
        .method(Method::POST)
        .uri(&url)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {session_token}"))
        .header("X-AgentZ-Client", "1")
        .timeout(HTTP_TIMEOUT)
        .body(AsyncBody::from(body))
        .map_err(|e| HeartbeatError::Transient(e.into()))?;
    let response = client
        .send(request)
        .await
        .map_err(HeartbeatError::Transient)?;
    let status = response.status();
    let mut bytes = Vec::new();
    response
        .into_body()
        .read_to_end(&mut bytes)
        .await
        .map_err(|e| HeartbeatError::Transient(e.into()))?;
    if status.is_success() {
        return Ok(());
    }
    if status == StatusCode::UNAUTHORIZED {
        return Err(HeartbeatError::Unauthorized(extract_error_message(
            &bytes, status,
        )));
    }
    if status == StatusCode::GONE
        || serde_json::from_slice::<ApiErrorBody>(&bytes).is_ok_and(|body| body.reclaimed)
    {
        return Err(HeartbeatError::Reclaimed);
    }
    Err(HeartbeatError::Transient(anyhow!(
        "{}",
        extract_error_message(&bytes, status)
    )))
}

async fn delete_tunnel(base_url: &str, session_token: &str, machine_id: &str) -> Result<()> {
    let client = relay_http_client();
    let url = format!("{base_url}/api/relay/tunnels/{machine_id}");
    let request = Request::builder()
        .method(Method::DELETE)
        .uri(&url)
        .header("Authorization", format!("Bearer {session_token}"))
        .header("X-AgentZ-Client", "1")
        .timeout(HTTP_TIMEOUT)
        .body(AsyncBody::empty())
        .context("building relay delete request")?;
    let response = client
        .send(request)
        .await
        .with_context(|| format!("reaching {base_url}"))?;
    let status = response.status();
    if status.is_success() || status == StatusCode::NOT_FOUND {
        return Ok(());
    }
    let mut bytes = Vec::new();
    response.into_body().read_to_end(&mut bytes).await?;
    bail!("{}", extract_error_message(&bytes, status))
}

fn extract_error_message(bytes: &[u8], status: StatusCode) -> String {
    if let Ok(parsed) = serde_json::from_slice::<ApiErrorBody>(bytes)
        && !parsed.error.trim().is_empty()
    {
        return parsed.error;
    }
    let text = String::from_utf8_lossy(bytes).trim().to_string();
    if text.is_empty() {
        format!("server returned HTTP {}", status.as_u16())
    } else {
        format!("HTTP {}: {text}", status.as_u16())
    }
}

fn find_cloudflared(data_dir: &Path) -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var(CLOUDFLARED_ENV) {
        let trimmed = explicit.trim();
        return (!trimmed.is_empty()).then(|| PathBuf::from(trimmed));
    }
    let managed = managed_cloudflared_path(data_dir);
    if managed.is_file() {
        return Some(managed);
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        let bin_name = if cfg!(windows) {
            "cloudflared.exe"
        } else {
            "cloudflared"
        };
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(bin_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    for common in [
        "/opt/homebrew/bin/cloudflared",
        "/usr/local/bin/cloudflared",
        "/usr/bin/cloudflared",
    ] {
        let path = PathBuf::from(common);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn managed_cloudflared_path(data_dir: &Path) -> PathBuf {
    let name = if cfg!(windows) {
        "cloudflared.exe"
    } else {
        "cloudflared"
    };
    data_dir.join("bin").join(name)
}

async fn find_or_install_cloudflared(data_dir: &Path) -> Result<PathBuf> {
    if let Ok(explicit) = std::env::var(CLOUDFLARED_ENV) {
        let trimmed = explicit.trim();
        if trimmed.is_empty() {
            bail!("disabled by {CLOUDFLARED_ENV}");
        }
        return Ok(PathBuf::from(trimmed));
    }
    if let Some(found) = find_cloudflared(data_dir) {
        return Ok(found);
    }
    install_cloudflared(data_dir).await
}

async fn install_cloudflared(data_dir: &Path) -> Result<PathBuf> {
    let (asset, is_tgz) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => ("cloudflared-darwin-arm64.tgz", true),
        ("macos", "x86_64") => ("cloudflared-darwin-amd64.tgz", true),
        ("linux", "x86_64") => ("cloudflared-linux-amd64", false),
        ("linux", "aarch64") => ("cloudflared-linux-arm64", false),
        ("windows", "x86_64") => ("cloudflared-windows-amd64.exe", false),
        (os, arch) => {
            bail!("no automatic cloudflared download for {os}/{arch}; install it manually")
        }
    };
    let url = format!("https://github.com/cloudflare/cloudflared/releases/latest/download/{asset}");
    log::info!("downloading cloudflared from {url}");

    let client = relay_http_client();
    let request = Request::builder()
        .method(Method::GET)
        .uri(&url)
        .timeout(Duration::from_secs(120))
        .body(AsyncBody::empty())
        .context("building cloudflared download request")?;
    let response = client
        .send(request)
        .await
        .with_context(|| format!("downloading {url}"))?;
    if !response.status().is_success() {
        bail!(
            "downloading cloudflared failed with HTTP {}",
            response.status().as_u16()
        );
    }
    let mut bytes = Vec::new();
    response
        .into_body()
        .read_to_end(&mut bytes)
        .await
        .context("reading cloudflared download")?;

    let target = managed_cloudflared_path(data_dir);
    let bin_dir = target.parent().context("cloudflared bin dir")?;
    tokio::fs::create_dir_all(bin_dir)
        .await
        .with_context(|| format!("creating {}", bin_dir.display()))?;

    let tmp_dir = tempfile::tempdir_in(bin_dir).context("creating cloudflared temp dir")?;
    let extracted = if is_tgz {
        let archive = tmp_dir.path().join(asset);
        tokio::fs::write(&archive, &bytes)
            .await
            .context("writing cloudflared archive")?;
        let status = Command::new("tar")
            .args(["-xzf"])
            .arg(&archive)
            .arg("-C")
            .arg(tmp_dir.path())
            .status()
            .await
            .context("extracting cloudflared archive")?;
        if !status.success() {
            bail!("tar exited with {status} while extracting cloudflared");
        }
        tmp_dir.path().join("cloudflared")
    } else {
        let binary = tmp_dir.path().join("cloudflared");
        tokio::fs::write(&binary, &bytes)
            .await
            .context("writing cloudflared binary")?;
        binary
    };

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        tokio::fs::set_permissions(&extracted, std::fs::Permissions::from_mode(0o755))
            .await
            .context("marking cloudflared executable")?;
    }
    tokio::fs::rename(&extracted, &target)
        .await
        .with_context(|| format!("installing {}", target.display()))?;
    Ok(target)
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

fn save_stored(folder: &Path, stored: &StoredRelay) -> Result<()> {
    use std::io::Write as _;
    std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    let path = relay_path(folder);
    let tmp = folder.join(format!("{RELAY_FILE}.tmp"));
    let bytes = serde_json::to_vec_pretty(stored).context("encoding relay settings")?;
    projects::write_durably(&path, &tmp, |file| file.write_all(&bytes))
}

fn remove_stored(folder: &Path) -> Result<()> {
    let path = relay_path(folder);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("removing {}", path.display())),
    }
}
