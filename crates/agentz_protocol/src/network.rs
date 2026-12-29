//! Network access (design/network-access): what a client asks a server about its network
//! listener, pairing and the devices it let in ([`NetworkRequest`]), and what a device says
//! first on that listener, before the ordinary handshake ([`NetworkHello`]).
//!
//! On the network a connection starts with one [`NetworkHello`] and the server's
//! [`NetworkWelcome`], framed as every message is (over a WebSocket, one message each, with no
//! length). Once accepted, the [`crate::ClientHello`] and everything after it follow, as on
//! the socket. A device needn't wait for the welcome: it sends its hello, the
//! `ClientHello` and its first requests in one flight, and the server reads them in order,
//! answering once it has let the device in (or reading on to the end, so a refused device
//! still hears why).

use serde::{Deserialize, Serialize};

/// Where pairing links open, and the only page whose WebSockets a server lets in.
pub const WEB_APP_ORIGIN: &str = "https://agent.1lc.uz";
/// A WebSocket at `/connect` with this query has the server say who it is
/// ([`NetworkWelcome::Server`]) as soon as it opens, unasked, so the device checks it and
/// sends its hello, the protocol's and its first requests in one flight. Without it (pairing
/// and the bare protocol, which reach servers of any version) it waits for the hello, and
/// answers [`NetworkHello::Identify`] when asked.
pub const IDENTITY_FIRST_QUERY: &str = "identity=first";

/// How long a pairing code and its link work, once.
pub const PAIRING_LIFETIME_MS: u64 = 10 * 60 * 1000;

/// A device unused this long must pair again (t3code's rule).
pub const DEVICE_UNUSED_LIMIT_MS: u64 = 30 * 24 * 60 * 60 * 1000;

/// The first port the listener tries; it takes the next free one when that's taken.
pub const DEFAULT_PORT: u16 = 7400;

/// A paired app's or browser's id on a server.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DeviceId(pub String);

/// Sharing's switches for one machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkSettings {
    /// Listen on this network's addresses (TLS, for apps), and announce it over Bonjour.
    #[serde(default)]
    pub this_network: bool,
    /// Listen on the tailnet address too, where Tailscale runs.
    #[serde(default)]
    pub tailscale: bool,
    /// Let WebSockets from [`WEB_APP_ORIGIN`] in, and serve them on 127.0.0.1 for
    /// `tailscale serve`, which this turns on.
    #[serde(default)]
    pub browsers: bool,
    /// Over Tailscale, devices of the same Tailscale user as this machine come in without a
    /// code (round topic 3 C). On by default.
    #[serde(default = "default_true")]
    pub trust_tailscale: bool,
    /// Agent HTTPS exit: your other machines' agents may reach their vendors through this
    /// one, on the addresses This network and Tailscale listen on
    /// ([`crate::https_exit`]). Off by default.
    #[serde(default)]
    pub https_exit: bool,
    /// Connected apps: the apps the user let in through their agentZ account may use this
    /// machine over Cloud Relay. On by default, as each took the account's password.
    #[serde(default = "default_true")]
    pub connected_apps: bool,
}

impl Default for NetworkSettings {
    fn default() -> Self {
        Self {
            this_network: false,
            tailscale: false,
            browsers: false,
            trust_tailscale: true,
            https_exit: false,
            connected_apps: true,
        }
    }
}

fn default_true() -> bool {
    true
}

impl NetworkSettings {
    /// Automatic remote access: LAN, Tailscale and browsers (`tailscale serve` when available).
    pub fn set_remote_access(&mut self, on: bool) {
        self.this_network = on;
        self.tailscale = on;
        self.browsers = on;
    }

    pub fn is_on(&self) -> bool {
        self.this_network || self.tailscale || self.browsers
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceKind {
    App,
    Browser,
}

impl DeviceKind {
    pub fn label(self) -> &'static str {
        match self {
            DeviceKind::App => "App",
            DeviceKind::Browser => "Browser",
        }
    }
}

/// How a device last reached the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceRoute {
    /// The listener on this network's addresses.
    ThisNetwork,
    /// Through `tailscale serve`, which forwards to 127.0.0.1 and names the tailnet user.
    Tailscale,
    /// Through the Cloud Relay (`cloudflared` tunnel to `agent.1lc.uz`).
    Relay,
    /// 127.0.0.1 with no word from Tailscale: something on this machine.
    ThisMachine,
}

impl DeviceRoute {
    pub fn label(self) -> &'static str {
        match self {
            DeviceRoute::ThisNetwork => "This network",
            DeviceRoute::Tailscale => "Tailscale",
            DeviceRoute::Relay => "Relay",
            DeviceRoute::ThisMachine => "This machine",
        }
    }
}

/// A device the server let in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: DeviceId,
    pub name: String,
    pub kind: DeviceKind,
    /// The route it last connected over; `None` before it has (a token given over SSH).
    pub route: Option<DeviceRoute>,
    /// Milliseconds since the Unix epoch.
    pub paired_at: u64,
    pub last_seen: u64,
    /// It's connected now.
    pub connected: bool,
}

/// A machine's network access, for Settings › Sharing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkStatus {
    pub settings: NetworkSettings,
    /// The port it listens on, while it does.
    pub port: Option<u16>,
    /// This network's addresses, which the listener takes while This network is on.
    pub addresses: Vec<String>,
    /// Why it couldn't listen.
    pub error: Option<String>,
    /// The SHA-256 of the server's certificate, in hex, which apps pin when they pair.
    pub fingerprint: String,
    /// The devices let in, the most recently seen first.
    pub devices: Vec<Device>,
    /// Tailscale on this machine, as `tailscale status` last said.
    #[serde(default)]
    pub tailscale: TailscaleStatus,
    /// The Agent HTTPS exit: where it listens and the machines that may use it.
    #[serde(default)]
    pub exit: crate::https_exit::ExitStatus,
    /// Cloud Relay (`cloudflared` tunnel via `agent.1lc.uz`) status for this machine.
    #[serde(default)]
    pub relay: RelayStatus,
}

/// Lifecycle state of this machine's managed Cloudflare Tunnel relay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelayState {
    #[default]
    Off,
    Connecting,
    Connected,
    Error,
}

/// Cloud Relay status for Settings › Sharing and `agentz-server status`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayStatus {
    pub enabled: bool,
    pub state: RelayState,
    /// Public relay hostname (e.g. `t-a1b2c3d4e5f6.1lc.uz`), once allocated.
    pub hostname: Option<String>,
    /// Username of the linked agentZ account (`@alex_uzb`).
    pub account: Option<String>,
    /// Why the tunnel couldn't start or stay up.
    pub error: Option<String>,
    /// Whether `cloudflared` is already installed on this machine.
    pub cloudflared_installed: bool,
    /// Someone turned Cloud Relay off here in Settings › Sharing: no app turns it on again
    /// by itself ([`NetworkRequest::PrepareRelay`]'s `automatic`), until the switch is turned
    /// on.
    #[serde(default)]
    pub turned_off_by_user: bool,
}

/// Returned when a machine enables Cloud Relay so the caller can publish its relay route to
/// the user's E2E-encrypted vault. No token comes with it: every device reaches a relay with
/// short-lived access from the account ([`NetworkHello::AccountAccess`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayLinkGrant {
    pub machine_id: String,
    pub name: String,
    pub hostname: String,
}

/// Where linking a machine to Cloud Relay stands ([`NetworkRequest::PrepareRelay`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelayPreparation {
    /// It's linked to the account already, with this grant.
    Linked(RelayLinkGrant),
    /// Its tunnel is to lead to `port` on it, by the name `name`. The account is told what the
    /// machine takes of connected apps, `apps`, as each of its heartbeats does.
    NeedsTunnel {
        link: u64,
        name: String,
        port: u16,
        apps: u32,
    },
}

/// A machine's tunnel, as the account's Worker answers for it, and what the machine checks
/// devices' access with. The credentials work for this machine's tunnel alone.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayTunnel {
    pub hostname: String,
    pub tunnel_token: String,
    /// The machine's own relay credential, given when it's linked with a session.
    #[serde(default)]
    pub relay_token: Option<String>,
    #[serde(default)]
    pub account_id: Option<String>,
    /// The Worker's public key, which access credentials are checked with.
    #[serde(default)]
    pub access_key: Option<String>,
}

/// Without its credentials: requests are logged as they fail.
impl std::fmt::Debug for RelayTunnel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelayTunnel")
            .field("hostname", &self.hostname)
            .finish_non_exhaustive()
    }
}

/// How long before an account access credential expires a device renews it
/// ([`NetworkRequest::RenewAccess`]): the Worker gives them for five minutes.
pub const ACCESS_RENEW_INTERVAL_SECS: u64 = 2 * 60;

/// Where Sharing sends someone without Tailscale (in the app and the web app alike).
pub const TAILSCALE_INSTALL_URL: &str = "https://tailscale.com/download";
/// Where MagicDNS and HTTPS certificates are turned on.
pub const TAILSCALE_DNS_ADMIN_URL: &str = "https://login.tailscale.com/admin/dns";

/// Whether Tailscale runs on a machine, and what Sharing says of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TailscaleState {
    /// No `tailscale` CLI here.
    #[default]
    NotInstalled,
    /// Installed, but stopped or not answering.
    Stopped,
    /// Running, and needs someone to sign in.
    SignedOut,
    Running,
}

/// Tailscale on a machine (round topic 6 A), for Settings › Sharing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TailscaleStatus {
    pub state: TailscaleState,
    /// Who it's signed in as: "dana@northwind.dev".
    pub login: Option<String>,
    /// This machine's name on the tailnet: "devbox1.tail4c2e.ts.net".
    pub dns_name: Option<String>,
    /// This machine's tailnet IPv4 address.
    pub address: Option<String>,
    /// MagicDNS is on in the tailnet, which HTTPS for browsers needs.
    pub magic_dns: bool,
    /// HTTPS certificates are on in the tailnet's admin, which `tailscale serve` needs.
    pub https: bool,
    /// Where `tailscale serve` serves browsers, while it does: "https://devbox1.tail4c2e.ts.net".
    pub serve_url: Option<String>,
    /// Why `tailscale serve` couldn't be turned on or off.
    pub serve_error: Option<String>,
}

impl TailscaleStatus {
    /// Why no browser elsewhere reaches the machine: only a page over `tailscale serve`'s
    /// certificate does. `None` while it serves one.
    pub fn not_serving(&self) -> Option<&'static str> {
        if self.serve_url.is_some() {
            return None;
        }
        Some(match self.state {
            TailscaleState::NotInstalled => "Tailscale isn't installed.",
            TailscaleState::Stopped => "Tailscale isn't running.",
            TailscaleState::SignedOut => "Tailscale is signed out.",
            TailscaleState::Running => "Tailscale isn't serving it yet.",
        })
    }
}

/// A one-time way in, good for [`PAIRING_LIFETIME_MS`]: the code to type, or the link.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingOffer {
    pub id: u64,
    /// Six digits.
    pub code: String,
    /// The link's secret, which works as the code does.
    pub secret: String,
    /// Where a device reaches the server: `host:port`.
    pub address: String,
    /// `https://agent.1lc.uz/pair#<address>/<secret>`.
    pub link: String,
    /// Why only a browser on this machine itself can use the code: "Tailscale isn't
    /// installed." `None` when it works from elsewhere.
    #[serde(default)]
    pub only_here: Option<String>,
    /// Milliseconds since the Unix epoch.
    pub expires_at: u64,
}

impl PairingOffer {
    /// The code as it's shown, "482 913".
    pub fn spaced_code(&self) -> String {
        spaced_code(&self.code)
    }
}

/// A six-digit code as it's shown, in two groups of three.
pub fn spaced_code(code: &str) -> String {
    if code.len() == 6 && code.is_ascii() {
        format!("{} {}", &code[..3], &code[3..])
    } else {
        code.to_string()
    }
}

/// The link a pairing opens at [`WEB_APP_ORIGIN`]: the address and secret go after the `#`,
/// which the browser never sends to the site.
pub fn pairing_link(address: &str, secret: &str) -> String {
    format!("{WEB_APP_ORIGIN}/pair#{address}/{secret}")
}

/// What lets an app in on a machine's other routes: a token given over a connection already
/// trusted (SSH, round topic 3 A), with the certificate to pin.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceGrant {
    pub device: DeviceId,
    /// A new token, or `None` when the one the app holds still works.
    pub token: Option<String>,
    pub fingerprint: String,
}

impl std::fmt::Debug for DeviceGrant {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DeviceGrant")
            .field("device", &self.device)
            .field("fingerprint", &self.fingerprint)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum NetworkRequest {
    /// [`NetworkResponse::Status`].
    Status,
    /// Whether the client shows Settings › Sharing for this machine: it's sent
    /// [`crate::Event::Network`] at once and as the status changes.
    Watch(bool),
    /// Sharing's switches. Answered once the listener has started or stopped, with the
    /// status.
    Set(NetworkSettings),
    /// Pair a Device: a new [`NetworkResponse::Pairing`]. Refused while nothing listens.
    /// For a browser, its address is the machine's tailnet name while `tailscale serve`
    /// serves it, the only way a browser reaches it from elsewhere. With `tailscale`, it
    /// uses the machine's tailnet name or address with the listener's port.
    CreatePairing {
        browsers: bool,
        #[serde(default)]
        tailscale: bool,
    },
    /// Answered with [`NetworkResponse::Paired`] once a device uses the offer, or an error once
    /// it expires or is withdrawn.
    WaitForPairing(u64),
    /// Withdraws an offer that wasn't used.
    CancelPairing(u64),
    /// Removes the device and closes its connections.
    Revoke(DeviceId),
    /// A token for the app asking, over a connection the server already trusts (SSH): it
    /// keeps `current` when that still works.
    IssueDeviceToken {
        name: String,
        current: Option<String>,
    },
    /// The agentZ servers on this machine's tailnet that serve browsers, for a browser,
    /// which can't ask Tailscale itself (decision 13 B):
    /// [`NetworkResponse::BrowserServers`].
    BrowserServers,
    /// A credential for the machine `machine_id` (named `name`) to use the Agent HTTPS exit,
    /// replacing the one it had: [`NetworkResponse::ExitGrant`]. Refused while the exit
    /// doesn't listen.
    GrantExit { machine_id: String, name: String },
    /// Withdraws the machine's credential for the exit and closes its tunnels.
    RevokeExit(String),
    /// The first step of linking this machine to the user's Cloud Relay account:
    /// [`NetworkResponse::RelayPrepared`]. The app then asks the account for the machine's
    /// tunnel with its own session, which reaches every machine of the account and so never
    /// goes to one, and brings it in [`Self::LinkRelay`]. One app at a time: another's waits
    /// for the link, or a while.
    PrepareRelay {
        base_url: String,
        account_username: String,
        /// A signed-in app turning it on by itself, not the switch: refused where someone
        /// turned it off, or where it's linked to another account.
        #[serde(default)]
        automatic: bool,
    },
    /// Links it with the tunnel the account gave for the preparation `link`, or says why it
    /// gave none, and starts its managed `cloudflared`: [`NetworkResponse::RelayLinked`].
    LinkRelay {
        link: u64,
        tunnel: Result<RelayTunnel, String>,
    },
    /// Stops this machine's managed `cloudflared` tunnel and deletes its relay allocation,
    /// and keeps it off: apps no longer turn it on by themselves.
    DisableRelay,
    /// A newer account access credential for the connection asking, which it let in with
    /// [`NetworkHello::AccountAccess`]: the connection stays open until the newer one
    /// expires. It must be the same session's, for this machine.
    RenewAccess(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum NetworkResponse {
    Status(NetworkStatus),
    Pairing(PairingOffer),
    Paired(Device),
    Granted(DeviceGrant),
    BrowserServers(Vec<BrowserServer>),
    ExitGrant(crate::https_exit::ExitGrant),
    RelayPrepared(RelayPreparation),
    RelayLinked(RelayLinkGrant),
}

/// An agentZ server on the tailnet that a browser can pair with: one that answers at its
/// `tailscale serve` name (decisions 11 D and 12 A).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserServer {
    pub identity: ServerIdentity,
    /// Where browsers reach it, as a browser's machine address: "devbox1.tail4c2e.ts.net".
    pub address: String,
}

/// What a device says first on the network listener.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetworkHello {
    /// Which server this is, answered with [`NetworkWelcome::Server`] before the hello that
    /// lets the device in: an app checks the machine id before it sends its token, and finds
    /// servers on the tailnet with it.
    Identify,
    /// A device paired before. Not over Cloud Relay, which lets in [`Self::AccountAccess`]
    /// alone.
    Token(String),
    /// A device signed in to the agentZ account the machine's Cloud Relay is linked to, with
    /// a short-lived credential the account's Worker signed for this machine and the
    /// device's session: `{account, session, machine, expiry}`. The connection closes once
    /// it expires unless it's renewed ([`NetworkRequest::RenewAccess`]).
    AccountAccess(String),
    /// Over Tailscale, a device of the same Tailscale user as the server's machine, let in
    /// with no code while Trust my Tailscale account is on; it's given a token.
    Tailnet { name: String, kind: DeviceKind },
    /// A pairing code or a link's secret, with what the device calls itself.
    Pair {
        code: String,
        name: String,
        kind: DeviceKind,
    },
    /// Another of the user's machines' servers, which an account is synced to, with the
    /// token it was given for it ([`crate::account_sync::PullAccess`]): answered with
    /// [`NetworkWelcome::SyncedLogin`], [`NetworkWelcome::SyncStopped`] or
    /// [`NetworkWelcome::Refused`], then closed. No protocol follows.
    SyncedLogin {
        token: String,
        pull: crate::account_sync::SyncPull,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum NetworkWelcome {
    /// Let in: the ordinary handshake follows. `token` is the new device's, after pairing.
    Accepted {
        device: DeviceId,
        token: Option<String>,
    },
    /// The connection closes after it.
    Refused(String),
    /// The answer to [`NetworkHello::Identify`]; another hello follows.
    Server(ServerIdentity),
    /// The latest login, for [`NetworkHello::SyncedLogin`].
    SyncedLogin(Box<crate::account_sync::SyncedLogin>),
    /// The token no longer syncs anything: the source stopped syncing the account there,
    /// or was asked to ([`crate::account_sync::SyncPull::Stop`]).
    SyncStopped,
}

/// Who a server on the network is, before a device is let in: what Bonjour's record says too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerIdentity {
    /// [`crate::MachineInfo::id`].
    pub machine_id: String,
    /// Its host name.
    pub name: String,
    /// The agentZ version it runs.
    pub version: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_codes() {
        assert_eq!(
            pairing_link("192.168.1.40:7400", "abc"),
            "https://agent.1lc.uz/pair#192.168.1.40:7400/abc"
        );
        assert_eq!(spaced_code("482913"), "482 913");
        assert_eq!(spaced_code("48291"), "48291");
    }
}
