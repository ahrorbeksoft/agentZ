//! A machine's network access (design/network-access): its status while Settings › Sharing
//! shows it ([`NetworkRequest::Watch`]), the requests that change it, and trust from SSH
//! (round topic 3 A): connected over SSH, the app asks the server for a device token over
//! that connection and keeps it, with the certificate's fingerprint, in
//! `machine-tokens.json`, for the machine's network route later.

use std::collections::BTreeMap;
use std::path::PathBuf;

use agentz_protocol::network::{
    DeviceGrant, DeviceId, NetworkRequest, NetworkResponse, NetworkStatus,
};
use agentz_protocol::{Request, Response};
use anyhow::{Context as _, Result, anyhow};
use futures::FutureExt as _;
use futures::future::{BoxFuture, Shared};
use gpui::{App, AppContext as _, Context, Task, TaskExt as _};
use serde::{Deserialize, Serialize};

use agentz_client::routes::RouteKind;

use super::ServerClient;

/// What the client keeps of the machine's network access.
#[derive(Default)]
pub(super) struct NetworkState {
    status: Option<NetworkStatus>,
    /// Settings › Sharing shows this machine.
    watches: bool,
    /// What the server was last told of it, this connection.
    watches_sent: bool,
    /// Counts the connections, so what's done once a connection (Cloud Relay turned on by
    /// itself) is done again after a reconnect.
    connections: u64,
    /// The status asked once this connection, which learning its routes and Cloud Relay
    /// both read.
    status_this_connection: Option<Shared<BoxFuture<'static, Option<NetworkStatus>>>>,
}

impl NetworkState {
    pub(super) fn reconnected(&mut self) {
        self.watches_sent = false;
        self.connections += 1;
        self.status_this_connection = None;
    }
}

impl ServerClient {
    /// The machine's network access, as its server last sent it while Sharing showed it.
    pub fn network(&self) -> Option<&NetworkStatus> {
        self.network.status.as_ref()
    }

    /// Which connection this is: a new one after each reconnect.
    pub(crate) fn connection_number(&self) -> u64 {
        self.network.connections
    }

    /// The machine's connection came back, as a new one.
    #[cfg(test)]
    pub(crate) fn reconnect_for_test(&mut self, cx: &mut Context<Self>) {
        self.network.reconnected();
        self.set_online_for_test(cx);
    }

    /// Whether Settings › Sharing shows this machine: its server sends the status as it
    /// changes only while it does.
    pub fn watch_network(&mut self, watches: bool, cx: &App) {
        self.network.watches = watches;
        self.send_network_watch(cx);
    }

    pub(super) fn send_network_watch(&mut self, cx: &App) {
        if !self.is_online() || self.network.watches_sent == self.network.watches {
            return;
        }
        self.send(
            Request::Network(NetworkRequest::Watch(self.network.watches)),
            cx,
        );
        self.network.watches_sent = self.network.watches;
    }

    pub(super) fn set_network(&mut self, status: NetworkStatus, cx: &mut Context<Self>) {
        if self.network.status.as_ref() != Some(&status) {
            self.network.status = Some(status);
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn set_network_for_test(&mut self, status: NetworkStatus, cx: &mut Context<Self>) {
        self.set_network(status, cx);
    }

    /// The machine's network status as asked once this connection: one request, whoever
    /// asks first (learning its routes, Cloud Relay turning on by itself). `None` when it
    /// couldn't be read.
    pub(crate) fn status_this_connection(
        &mut self,
    ) -> Shared<BoxFuture<'static, Option<NetworkStatus>>> {
        if let Some(status) = &self.network.status_this_connection {
            return status.clone();
        }
        let response = self.request(Request::Network(NetworkRequest::Status));
        let status = async move {
            match response.await {
                Ok(Response::Network(NetworkResponse::Status(status))) => Some(status),
                Ok(response) => {
                    log::warn!("the network status: unexpected response {response:?}");
                    None
                }
                Err(error) => {
                    log::info!("the network status: {error:#}");
                    None
                }
            }
        }
        .boxed()
        .shared();
        if self.is_online() {
            self.network.status_this_connection = Some(status.clone());
        }
        status
    }

    /// Asks the machine's server something about its network access.
    pub fn network_request(
        &self,
        request: NetworkRequest,
        cx: &App,
    ) -> Task<Result<NetworkResponse>> {
        let response = self.request(Request::Network(request));
        cx.background_spawn(async move {
            match response.await? {
                Response::Network(response) => Ok(response),
                Response::Ok => Ok(NetworkResponse::Status(NetworkStatus::default())),
                response => Err(anyhow!("unexpected response: {response:?}")),
            }
        })
    }

    /// Over SSH, asks for a device token for this Mac, or has the one kept confirmed, so the
    /// machine's other routes can let it in without pairing.
    pub(super) fn ask_for_device_token(&self, cx: &mut Context<Self>) {
        let over_ssh = self
            .routes
            .in_use
            .as_ref()
            .is_some_and(|route| route.kind == RouteKind::Ssh);
        if over_ssh {
            self.issue_device_token(cx).detach_and_log_err(cx);
        }
    }

    /// Asks the machine, over the connection there is, for a device token for this Mac and
    /// keeps it: pairing with no code (`design/connections`, topic 10 B).
    pub(super) fn issue_device_token(&self, cx: &mut Context<Self>) -> gpui::Task<Result<()>> {
        let Some(machine_id) = self
            .connection
            .as_ref()
            .map(|connection| connection.welcome().machine.id.clone())
        else {
            return gpui::Task::ready(Err(anyhow!("it isn't connected")));
        };
        let name = this_mac_name();
        cx.spawn(async move |this, cx| {
            let kept_for = machine_id.clone();
            let current = cx
                .background_spawn(async move {
                    load_tokens()
                        .unwrap_or_default()
                        .remove(&kept_for)
                        .map(|kept| kept.token)
                })
                .await;
            let request = Request::Network(NetworkRequest::IssueDeviceToken {
                name,
                current: current.clone(),
            });
            let response = this.update(cx, |this, _| this.request(request))?;
            let grant = match response.await? {
                Response::Network(NetworkResponse::Granted(grant)) => grant,
                response => return Err(anyhow!("unexpected response: {response:?}")),
            };
            cx.background_spawn(async move { keep_token(&machine_id, grant, current) })
                .await
        })
    }
}

/// A token a machine gave this Mac, with the certificate to pin there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct KeptToken {
    pub(crate) device: DeviceId,
    pub(crate) token: String,
    pub(crate) fingerprint: String,
    /// When the machine issued it, in seconds since the epoch (0 before this was kept), so
    /// account sync keeps the newest token for a machine.
    #[serde(default)]
    pub(crate) issued_at: i64,
}

fn tokens_path() -> PathBuf {
    paths::data_dir().join("machine-tokens.json")
}

/// The tokens kept, by the machine id each server reports.
pub(crate) fn load_tokens() -> Result<BTreeMap<String, KeptToken>> {
    let path = tokens_path();
    match std::fs::read(&path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", path.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

/// Replaces the saved machine tokens file atomically (used by cloud vault sync).
pub(crate) fn save_tokens_map(tokens: &BTreeMap<String, KeptToken>) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(tokens).context("encoding the tokens")?;
    let path = tokens_path();
    let folder = path.parent().context("a file in a folder")?;
    std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    let mut file = tempfile::NamedTempFile::new_in(folder)
        .with_context(|| format!("writing in {}", folder.display()))?;
    std::io::Write::write_all(&mut file, &bytes)
        .with_context(|| format!("writing {}", path.display()))?;
    // Readable by its owner alone, as a temporary file is made.
    file.persist(&path)
        .with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

/// Keeps the token a machine gave this Mac, over SSH, by pairing or as its Tailscale user.
pub(crate) fn keep_token(
    machine_id: &str,
    grant: DeviceGrant,
    current: Option<String>,
) -> Result<()> {
    let Some(token) = grant.token.or(current) else {
        return Ok(());
    };
    let mut tokens = load_tokens().unwrap_or_default();
    if tokens.get(machine_id).is_some_and(|kept| {
        kept.device == grant.device && kept.token == token && kept.fingerprint == grant.fingerprint
    }) {
        return Ok(());
    }
    let kept = KeptToken {
        device: grant.device,
        token,
        fingerprint: grant.fingerprint,
        issued_at: chrono::Utc::now().timestamp(),
    };
    tokens.insert(machine_id.to_string(), kept);
    save_tokens_map(&tokens)
}

/// What this Mac is called in a machine's devices: its host name, without `.local`.
pub(crate) fn this_mac_name() -> String {
    #[cfg(target_family = "wasm")]
    return crate::web_storage::browser_name();
    #[cfg(not(target_family = "wasm"))]
    agentz_client::hostname()
        .map(|name| name.trim_end_matches(".local").to_string())
        .unwrap_or_else(|| "agentZ".to_string())
}
