//! The Agent HTTPS exit (design/account-sync, topics 4, 5, 6, 9, 10 and 11): a machine can let
//! your other machines' agents reach their vendors through its own internet connection.
//!
//! - **The exit**, on the machine traffic leaves from: an authenticated HTTP `CONNECT` proxy in
//!   its server, on the addresses This network and Tailscale listen on, that tunnels only to
//!   [`EXIT_HOSTS`] on port 443 and copies bytes both ways, with no TLS ended. Each machine
//!   that may use it has a credential of its own ([`ExitGrant`]), which Revoke withdraws.
//! - **The route**, on the machine an account runs on: an account's Network exit
//!   ([`NetworkExit`]) has its server run a loopback proxy that sends the hosts on the list
//!   through that exit and everything else straight out, given to the account's agent, logins
//!   and usage reads as `HTTPS_PROXY` and the like.
//!
//! Servers don't talk to each other: the app, connected to both, asks the exit's server for a
//! grant ([`crate::network::NetworkRequest::GrantExit`]) and gives it to the account's
//! ([`crate::Request::SetNetworkExit`]).

use serde::{Deserialize, Serialize};

/// The first port the exit tries; it takes the next free one when that's taken.
pub const DEFAULT_EXIT_PORT: u16 = 7401;

/// The only port the exit tunnels to.
pub const EXIT_PORT: u16 = 443;

/// The header a route names the account it tunnels for in, so the exit's Sharing can list the
/// accounts going through it.
pub const ACCOUNT_HEADER: &str = "X-Agentz-Account";

/// Each agent's vendor hosts, the ones tested with its CLI (`design/account-sync/spec.md`,
/// round topic 9 A), with Claude's telemetry host among Claude's (topic 10 B). `*.` takes the
/// domain's subdomains.
pub const EXIT_HOSTS: &[(&str, &[&str])] = &[
    (
        "Claude",
        &[
            "api.anthropic.com",
            "*.anthropic.com",
            "claude.ai",
            "*.claude.ai",
            "platform.claude.com",
            "http-intake.logs.us5.datadoghq.com",
        ],
    ),
    (
        "Codex",
        &[
            "chatgpt.com",
            "*.chatgpt.com",
            "auth.openai.com",
            "api.openai.com",
            "*.openai.com",
        ],
    ),
    (
        "Devin",
        &[
            "server.codeium.com",
            "*.codeium.com",
            "api.devin.ai",
            "app.devin.ai",
            "static.devin.ai",
            "*.devin.ai",
        ],
    ),
    (
        "Antigravity",
        &[
            "aicode.googleapis.com",
            "daily-cloudcode-pa.googleapis.com",
            "oauth2.googleapis.com",
            "www.googleapis.com",
            "play.googleapis.com",
            "*.googleapis.com",
            "accounts.google.com",
            "lh3.googleusercontent.com",
        ],
    ),
];

/// Whether the exit tunnels to `host`: one of [`EXIT_HOSTS`], any agent's.
pub fn exits_through(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    EXIT_HOSTS
        .iter()
        .flat_map(|(_, hosts)| hosts.iter())
        .any(|pattern| match pattern.strip_prefix("*.") {
            Some(domain) => host
                .strip_suffix(domain)
                .is_some_and(|rest| rest.len() > 1 && rest.ends_with('.')),
            None => host == *pattern,
        })
}

/// The exit's part of a machine's [`crate::network::NetworkStatus`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExitStatus {
    /// Where it listens, while it does: each address with its port and route.
    pub listening: Vec<ExitAddress>,
    /// Why it couldn't listen.
    pub error: Option<String>,
    /// The machines that may use it, the most recently used first.
    pub machines: Vec<ExitMachine>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExitAddress {
    /// `host:port`.
    pub address: String,
    pub route: crate::network::DeviceRoute,
}

/// A machine given a credential for the exit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExitMachine {
    /// [`crate::MachineInfo::id`].
    pub machine_id: String,
    pub name: String,
    /// Milliseconds since the Unix epoch.
    pub granted_at: u64,
    /// When it last tunneled through.
    pub last_used: Option<u64>,
    /// The accounts that went through it, as the route named them, the most recent first.
    pub accounts: Vec<ExitAccount>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExitAccount {
    /// "Claude Agent · Work".
    pub label: String,
    pub last_used: u64,
}

/// What lets a machine use another's exit, given once to the app, which hands it to that
/// machine's server.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExitGrant {
    /// The exit's machine: [`crate::MachineInfo::id`] and its name.
    pub machine_id: String,
    pub machine_name: String,
    /// Where it listens, `host:port`, tried in order: the tailnet's first.
    pub addresses: Vec<String>,
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for ExitGrant {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ExitGrant")
            .field("machine_id", &self.machine_id)
            .field("machine_name", &self.machine_name)
            .field("addresses", &self.addresses)
            .field("username", &self.username)
            .finish_non_exhaustive()
    }
}

/// An account's Network exit other than Direct: the machine its vendor traffic leaves from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkExit {
    pub machine_id: String,
    pub machine_name: String,
}

/// What a turn fails with, and the card says, while the exit can't be reached (topic 11 A).
pub fn unreachable_message(machine_name: &str) -> String {
    format!("{machine_name}’s exit isn’t reachable")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_vendors_hosts_exit() {
        for host in [
            "api.anthropic.com",
            "statsig.anthropic.com",
            "claude.ai",
            "http-intake.logs.us5.datadoghq.com",
            "chatgpt.com",
            "ab.chatgpt.com",
            "server.codeium.com",
            "API.Devin.AI",
            "oauth2.googleapis.com",
            "accounts.google.com",
        ] {
            assert!(exits_through(host), "{host}");
        }
        for host in [
            "github.com",
            "crates.io",
            "anthropic.com.evil.dev",
            "evilanthropic.com",
            ".anthropic.com",
            "googleapis.com",
            "datadoghq.com",
            "registry.npmjs.org",
        ] {
            assert!(!exits_through(host), "{host}");
        }
    }
}
