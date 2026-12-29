//! A machine's network access (design/network-access): its status while Settings › Sharing
//! shows it ([`NetworkRequest::Watch`]), the requests that change it, and trust from SSH
//! (round topic 3 A): connected over SSH, the app asks the server for a device token over
//! that connection and keeps it, with the certificate's fingerprint, in
//! `machine-tokens.json`, for the machine's network route later.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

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

    /// Which of the machine's devices this one is, by the token it was given there; `None`
    /// where it has none, as on the machine itself.
    pub(crate) fn own_device(&self, cx: &App) -> gpui::Task<Option<DeviceId>> {
        #[cfg(target_family = "wasm")]
        return gpui::Task::ready({
            _ = cx;
            self.routes()
                .iter()
                .find_map(|route| crate::web_storage::token_for(&route.route.address))
                .map(|token| DeviceId(token.device))
        });
        #[cfg(not(target_family = "wasm"))]
        {
            use util::ResultExt as _;

            let Some(machine_id) = self.machine_id() else {
                return gpui::Task::ready(None);
            };
            cx.background_spawn(async move {
                Some(load_tokens().log_err()?.remove(&machine_id)?.device)
            })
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
                    // Tokens that can't be read now are still there: asking without the one
                    // kept would have the machine list this Mac twice.
                    anyhow::Ok(load_tokens()?.remove(&kept_for).map(|kept| kept.token))
                })
                .await?;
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
    // The data directory is the user's own, whose machines a test must not touch. A test runs
    // on one thread, its background tasks too.
    if cfg!(test) {
        return std::env::temp_dir()
            .join(format!(
                "agentz-test-tokens-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ))
            .join("machine-tokens.json");
    }
    paths::data_dir().join("machine-tokens.json")
}

/// Held over a read, a change and a write of the tokens: a new computer's synced machines all
/// connect at once, each giving it a token.
fn lock_tokens() -> MutexGuard<'static, ()> {
    static TOKENS: Mutex<()> = Mutex::new(());
    TOKENS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The tokens kept, by the machine id each server reports.
pub(crate) fn load_tokens() -> Result<BTreeMap<String, KeptToken>> {
    let _lock = lock_tokens();
    read_tokens(&tokens_path())
}

/// Changes the tokens kept.
pub(crate) fn update_tokens(change: impl FnOnce(&mut BTreeMap<String, KeptToken>)) -> Result<()> {
    update_tokens_in(&tokens_path(), change)
}

fn update_tokens_in(
    path: &Path,
    change: impl FnOnce(&mut BTreeMap<String, KeptToken>),
) -> Result<()> {
    let _lock = lock_tokens();
    let before = read_tokens(path)?;
    let mut tokens = before.clone();
    change(&mut tokens);
    if tokens == before {
        return Ok(());
    }
    write_tokens(path, &tokens)
}

/// A file that's there and can't be opened is an error, so it's never written over with the
/// tokens it holds missing. Of one that can't be read whole the other tokens are used, and it's
/// kept aside, or no machine could be paired again.
fn read_tokens(path: &Path) -> Result<BTreeMap<String, KeptToken>> {
    let tokens =
        projects::try_load_state(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(tokens.state)
}

/// Replaces the tokens' file, whole or not at all.
fn write_tokens(path: &Path, tokens: &BTreeMap<String, KeptToken>) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(tokens).context("encoding the tokens")?;
    let folder = path.parent().context("a file in a folder")?;
    std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    let mut file = tempfile::NamedTempFile::new_in(folder)
        .with_context(|| format!("writing in {}", folder.display()))?;
    std::io::Write::write_all(&mut file, &bytes)
        .with_context(|| format!("writing {}", path.display()))?;
    // Readable by its owner alone, as a temporary file is made.
    file.persist(path)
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
    update_tokens(|tokens| {
        if tokens.get(machine_id).is_some_and(|kept| {
            kept.device == grant.device
                && kept.token == token
                && kept.fingerprint == grant.fingerprint
        }) {
            return;
        }
        let kept = KeptToken {
            device: grant.device,
            token,
            fingerprint: grant.fingerprint,
            issued_at: chrono::Utc::now().timestamp(),
        };
        tokens.insert(machine_id.to_string(), kept);
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    fn token(name: &str) -> KeptToken {
        KeptToken {
            device: DeviceId(format!("device-{name}")),
            token: format!("token-{name}"),
            fingerprint: "fingerprint".into(),
            issued_at: 1,
        }
    }

    /// Tokens that can't be read this once stay as they are, two machines giving theirs at
    /// once both keep them, and of a file that can't be read whole, what can be is used and
    /// the rest put aside, so pairing works again.
    #[test]
    fn the_tokens_survive_each_others_writes_and_a_failed_read() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("machine-tokens.json");
        std::thread::scope(|scope| {
            for name in ["one", "two", "three", "four"] {
                let path = &path;
                scope.spawn(move || {
                    update_tokens_in(path, |tokens| {
                        tokens.insert(name.into(), token(name));
                    })
                    .expect("a token kept");
                });
            }
        });
        assert_eq!(read_tokens(&path).expect("the tokens").len(), 4);

        // Something in the file's place that can't be read as one.
        let blocked = folder.path().join("blocked.json");
        std::fs::create_dir(&blocked).expect("a folder in its place");
        let mut changed = false;
        assert!(update_tokens_in(&blocked, |_| changed = true).is_err());
        assert!(!changed, "nothing is changed from an empty start");

        // One that isn't a token takes no other with it, and the file is kept as it was.
        let kept_as = folder.path().join("machine-tokens.json.unreadable");
        let mut written = serde_json::to_value(read_tokens(&path).expect("the tokens"))
            .expect("the tokens as JSON");
        written["one"]["token"] = 7.into();
        std::fs::write(&path, written.to_string()).expect("writes");
        update_tokens_in(&path, |tokens| {
            tokens.insert("five".into(), token("five"));
        })
        .expect("a token kept");
        assert_eq!(
            read_tokens(&path)
                .expect("the tokens")
                .into_keys()
                .collect::<Vec<_>>(),
            ["five", "four", "three", "two"]
        );
        let kept = std::fs::read(&kept_as).expect("the file as it was");
        assert_eq!(kept, written.to_string().as_bytes());

        let cut_short = "{\"one\": {\"dev";
        std::fs::write(&path, cut_short).expect("a file cut short");
        update_tokens_in(&path, |tokens| {
            tokens.insert("five".into(), token("five"));
        })
        .expect("pairing works again");
        assert_eq!(
            read_tokens(&path)
                .expect("the tokens")
                .into_keys()
                .collect::<Vec<_>>(),
            ["five"]
        );
        let kept = std::fs::read(&kept_as).expect("the file as it was");
        assert_eq!(kept, cut_short.as_bytes());
        assert_eq!(projects::take_unreadable(folder.path()).len(), 2);
    }
}
