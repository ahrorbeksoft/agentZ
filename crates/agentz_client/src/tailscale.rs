//! Tailscale through its own CLI (design/network-access, round topics 3 C and 6 A): `tailscale
//! status --json` for whether it runs, who it's signed in as, this machine's tailnet name and
//! address and its peers; `tailscale whois --json` for who a connection comes from; and
//! `tailscale serve` for browsers. agentZ never changes Tailscale's settings beyond `serve`.
//!
//! [`TAILSCALE_ENV_VAR`] names the CLI to run in its place, which tests point at a fake
//! script: they never run the real one.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use serde::Deserialize;
use std::collections::HashMap;

/// The CLI to run in place of the one found; empty means there's none.
pub const TAILSCALE_ENV_VAR: &str = "AGENTZ_TAILSCALE";
/// How long a command may take: the daemon answers at once or not at all.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);
/// Where it's installed when the app's environment lacks the shell's `PATH`.
#[cfg(not(windows))]
const KNOWN_PATHS: &[&str] = &[
    "/usr/local/bin/tailscale",
    "/opt/homebrew/bin/tailscale",
    "/usr/bin/tailscale",
    "/usr/sbin/tailscale",
    // The Mac app's CLI, which runs as the CLI when given arguments.
    "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
];
/// Tailscale's Windows installer keeps the CLI here.
#[cfg(windows)]
const KNOWN_PATHS: &[&str] = &["C:\\Program Files\\Tailscale\\tailscale.exe"];

#[cfg(not(windows))]
const CLI_FILE_NAME: &str = "tailscale";
#[cfg(windows)]
const CLI_FILE_NAME: &str = "tailscale.exe";
/// The user Tailscale names tagged machines by: they're nobody's, so never trusted as one.
const TAGGED_DEVICES: &str = "tagged-devices";
pub use agentz_protocol::network::{
    TAILSCALE_DNS_ADMIN_URL as DNS_ADMIN_URL, TAILSCALE_INSTALL_URL as INSTALL_URL,
};

/// The `tailscale` CLI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tailscale {
    program: PathBuf,
}

impl Tailscale {
    /// The CLI [`TAILSCALE_ENV_VAR`] names, or `tailscale` on `PATH` or where it's installed;
    /// `None` when it isn't.
    pub fn find() -> Option<Self> {
        if let Some(program) = std::env::var_os(TAILSCALE_ENV_VAR) {
            return (!program.is_empty()).then(|| Self::new(PathBuf::from(program)));
        }
        let on_path = std::env::var_os("PATH").and_then(|path| {
            std::env::split_paths(&path)
                .map(|folder| folder.join(CLI_FILE_NAME))
                .find(|candidate| candidate.is_file())
        });
        on_path
            .or_else(|| {
                KNOWN_PATHS
                    .iter()
                    .map(PathBuf::from)
                    .find(|candidate| candidate.is_file())
            })
            .map(Self::new)
    }

    pub fn new(program: PathBuf) -> Self {
        Self { program }
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    /// `tailscale status --json`. A daemon that isn't running fails here.
    pub async fn status(&self) -> Result<Status> {
        let output = self.run(&["status", "--json"]).await?;
        Status::parse(&output)
    }

    /// `tailscale whois --json <address>`: who the connection from `address` is.
    pub async fn whois(&self, address: IpAddr) -> Result<WhoIs> {
        let output = self.run(&["whois", "--json", &address.to_string()]).await?;
        WhoIs::parse(&output)
    }

    /// Serves `http://127.0.0.1:<port>` at the machine's tailnet name over HTTPS, in the
    /// background, until [`Self::serve_off`].
    pub async fn serve_on(&self, port: u16) -> Result<()> {
        let arguments = serve_on_arguments(port);
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        self.run(&arguments).await.map(|_| ())
    }

    pub async fn serve_off(&self) -> Result<()> {
        self.run(&SERVE_OFF_ARGUMENTS).await.map(|_| ())
    }

    async fn run(&self, arguments: &[&str]) -> Result<Vec<u8>> {
        let mut command = tokio::process::Command::new(&self.program);
        child_process::without_window(&mut command);
        command.args(arguments).kill_on_drop(true);
        let shown = format!("tailscale {}", arguments.join(" "));
        let output = tokio::time::timeout(COMMAND_TIMEOUT, child_process::output(&mut command))
            .await
            .map_err(|_| anyhow!("`{shown}` didn't answer"))?
            .with_context(|| format!("running {}", self.program.display()))?;
        if !output.status.success() {
            let error = String::from_utf8_lossy(&output.stderr);
            let error = error.trim();
            if error.is_empty() {
                bail!("`{shown}` failed ({})", output.status);
            }
            bail!("{error}");
        }
        Ok(output.stdout)
    }
}

/// `tailscale serve`'s arguments for browsers: HTTPS on 443 to the listener on 127.0.0.1.
pub fn serve_on_arguments(port: u16) -> Vec<String> {
    vec![
        "serve".into(),
        "--bg".into(),
        "--https=443".into(),
        format!("http://127.0.0.1:{port}"),
    ]
}

/// What turns it off again, leaving whatever else is served.
pub const SERVE_OFF_ARGUMENTS: [&str; 3] = ["serve", "--https=443", "off"];

/// What `tailscale status --json` says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// "Running", "NeedsLogin", "Stopped", "Starting"…
    pub backend_state: String,
    /// This machine.
    pub this_node: Option<Node>,
    /// Who it's signed in as.
    pub login: Option<String>,
    pub magic_dns: bool,
    /// HTTPS certificates are on: it names the domains it can get them for.
    pub https: bool,
    /// The other machines on the tailnet.
    pub peers: Vec<Node>,
}

/// A machine on the tailnet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub host_name: String,
    /// "devbox1.tail4c2e.ts.net", without the trailing dot.
    pub dns_name: String,
    pub addresses: Vec<IpAddr>,
    pub online: bool,
    pub user_id: Option<u64>,
}

impl Node {
    /// Its tailnet IPv4 address, which the listener takes.
    pub fn ipv4(&self) -> Option<IpAddr> {
        self.addresses.iter().copied().find(IpAddr::is_ipv4)
    }
}

impl Status {
    pub fn parse(json: &[u8]) -> Result<Self> {
        let raw: RawStatus =
            serde_json::from_slice(json).context("reading `tailscale status --json`")?;
        let this_node = raw.this_node.map(Node::from);
        let login = this_node
            .as_ref()
            .and_then(|node| node.user_id)
            .and_then(|id| raw.users.as_ref()?.get(&id.to_string()))
            .map(|user| user.login_name.clone())
            .filter(|login| !login.is_empty());
        let magic_dns = raw
            .current_tailnet
            .as_ref()
            .is_some_and(|tailnet| tailnet.magic_dns_enabled);
        let mut peers: Vec<Node> = raw
            .peers
            .unwrap_or_default()
            .into_values()
            .map(Node::from)
            .collect();
        peers.sort_by(|a, b| a.dns_name.cmp(&b.dns_name));
        Ok(Self {
            backend_state: raw.backend_state,
            this_node,
            login,
            magic_dns,
            https: !raw.cert_domains.unwrap_or_default().is_empty(),
            peers,
        })
    }

    pub fn is_running(&self) -> bool {
        self.backend_state == "Running"
    }

    pub fn needs_login(&self) -> bool {
        self.backend_state == "NeedsLogin" || self.backend_state == "NeedsMachineAuth"
    }

    /// This machine's tailnet IPv4 address, while it runs.
    pub fn address(&self) -> Option<IpAddr> {
        self.this_node
            .as_ref()
            .filter(|_| self.is_running())
            .and_then(Node::ipv4)
    }

    /// Whether a connection from `whois` is the same Tailscale user as this machine's, so
    /// it's let in with no code (round topic 3 C). Tagged machines are nobody's.
    pub fn same_user(&self, whois: &WhoIs) -> bool {
        let Some(own) = self.this_node.as_ref().and_then(|node| node.user_id) else {
            return false;
        };
        own == whois.user_id
            && whois.login != TAGGED_DEVICES
            && self.login.as_deref() != Some(TAGGED_DEVICES)
    }
}

/// Who a connection on the tailnet comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhoIs {
    pub user_id: u64,
    pub login: String,
    /// The connecting machine's tailnet name.
    pub node: String,
}

impl WhoIs {
    pub fn parse(json: &[u8]) -> Result<Self> {
        let raw: RawWhoIs =
            serde_json::from_slice(json).context("reading `tailscale whois --json`")?;
        Ok(Self {
            user_id: raw.user_profile.id,
            login: raw.user_profile.login_name,
            node: raw
                .node
                .map(|node| node.name.trim_end_matches('.').to_string())
                .unwrap_or_default(),
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawStatus {
    #[serde(default)]
    backend_state: String,
    #[serde(rename = "Self", default)]
    this_node: Option<RawNode>,
    #[serde(rename = "Peer", default)]
    peers: Option<HashMap<String, RawNode>>,
    #[serde(rename = "User", default)]
    users: Option<HashMap<String, RawUser>>,
    #[serde(default)]
    current_tailnet: Option<RawTailnet>,
    #[serde(default)]
    cert_domains: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawNode {
    #[serde(default)]
    host_name: String,
    #[serde(rename = "DNSName", default)]
    dns_name: String,
    #[serde(rename = "TailscaleIPs", default)]
    tailscale_ips: Option<Vec<String>>,
    #[serde(default)]
    online: bool,
    #[serde(rename = "UserID", default)]
    user_id: Option<u64>,
}

impl From<RawNode> for Node {
    fn from(raw: RawNode) -> Self {
        Self {
            host_name: raw.host_name,
            dns_name: raw.dns_name.trim_end_matches('.').to_string(),
            addresses: raw
                .tailscale_ips
                .unwrap_or_default()
                .iter()
                .filter_map(|address| address.parse().ok())
                .collect(),
            online: raw.online,
            user_id: raw.user_id,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawUser {
    #[serde(default)]
    login_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawTailnet {
    #[serde(rename = "MagicDNSEnabled", default)]
    magic_dns_enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawWhoIs {
    #[serde(default)]
    node: Option<RawWhoIsNode>,
    user_profile: RawUserProfile,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawWhoIsNode {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawUserProfile {
    #[serde(rename = "ID")]
    id: u64,
    #[serde(default)]
    login_name: String,
}

#[cfg(test)]
mod tests;
