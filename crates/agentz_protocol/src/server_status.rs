//! What `agentz-server status` and `agentz-server service status` report: the running server's
//! work, asked of it over its socket, and the boot service that keeps it running, which the app
//! reads as JSON for Settings' Keep running switch and a machine's dialog.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::ClientKind;

/// Since when the server runs and what runs in it ([`crate::Request::ServerStatus`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerStatus {
    /// When this server process started, in milliseconds since the Unix epoch.
    pub started_at: u64,
    /// Threads whose turns are in progress.
    pub turns: usize,
    /// Terminals whose processes still run.
    pub terminals: usize,
    /// Agent processes the server runs for its threads.
    pub agents: usize,
    pub clients: Vec<ConnectedClient>,
}

/// A client connected to the server, as its hello named it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConnectedClient {
    pub kind: ClientKind,
    pub version: String,
    pub machine: Option<String>,
    /// It runs on another computer than the server's: it came over the network (a paired
    /// device, Tailscale, Cloud Relay, the web app) or over SSH. A login it starts hands its
    /// page to the clients instead of opening a browser here.
    #[serde(default)]
    pub remote: bool,
}

/// The service manager a boot service is installed with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServiceManager {
    /// A systemd user unit, run from boot with lingering.
    Systemd,
    /// A launch agent, run from login.
    Launchd,
}

/// The boot service (`agentz-server service status --json`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServiceStatus {
    /// `None` where agentZ has no service to install.
    pub manager: Option<ServiceManager>,
    /// Whether the unit or launch agent file is there.
    pub installed: bool,
    /// The unit or launch agent file.
    pub file: Option<PathBuf>,
    /// Whether the service manager runs the service: its launcher is up.
    pub active: bool,
    /// Whether systemd starts it at boot (`is-enabled`); `None` for launchd.
    pub enabled: Option<bool>,
    /// Whether systemd runs this user's services with nobody logged in; `None` for launchd.
    pub linger: Option<bool>,
    /// The launcher's process and version, while one runs.
    pub launcher: Option<Launcher>,
    /// What's wrong with it, each with the command that fixes it.
    pub problems: Vec<Problem>,
}

/// A running `agentz-server service run`, as it notes itself in the data directory.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Launcher {
    pub pid: u32,
    pub version: String,
    /// The binary it runs from.
    pub executable: PathBuf,
}

/// A named problem (`not-running`, `linger-disabled`, …), as t3code's `service status` names
/// them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    pub name: String,
    pub text: String,
    /// The command that fixes it, run on the server's machine.
    pub fix: Option<String>,
}
