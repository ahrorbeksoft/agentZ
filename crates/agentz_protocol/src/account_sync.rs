//! Account sync (design/account-sync): an account logged in on one machine (its source) run on
//! the user's other machines (its targets) with the same login, never shared with anyone else.
//! Each target keeps its own account, with its own folder for sessions, skills, MCP servers and
//! Stats; only the login comes from the source.
//!
//! What's copied depends on the agent ([`LoginCopy`]): Claude's long-lived token
//! (`claude setup-token`), Devin's `credentials.toml`, Codex's `auth.json` with its refresh
//! token blanked (only the source renews it), or an API key. Antigravity's login never leaves
//! its machine.
//!
//! While the app is open it pushes a new login from the source's server to each target's
//! ([`AccountSyncRequest::Export`], then [`AccountSyncRequest::Store`]). While it's closed, a
//! target's server asks the source's for the latest over the source's network listener
//! ([`crate::network::NetworkHello::SyncedLogin`]), with the token it was given.

use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::accounts::{AccountId, AccountStatus, StatusRead};
use crate::agents::AgentId;

/// A machine an account syncs to, as the source keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyncTarget {
    /// [`crate::MachineInfo::id`] of the target's server.
    pub machine_id: String,
    /// What the app called it when it was picked, for where the app doesn't know it.
    pub machine_name: String,
    /// The picker's "Route AI traffic through <source>": whether the synced account's agent
    /// sends its vendor's requests out through the source. It's carried to the target
    /// ([`SyncedFrom::route_through_source`]), where the account's network exit takes it.
    #[serde(default)]
    pub route_through_source: bool,
    /// When the target last took the login: pushed by the app or pulled by its server.
    #[serde(default)]
    pub last_synced: Option<SystemTime>,
}

/// Where a synced account's login comes from, as the target keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyncedFrom {
    /// [`crate::MachineInfo::id`] of the source's server.
    pub machine_id: String,
    /// The source's host name, for where the app doesn't know the machine.
    pub machine_name: String,
    /// The account on the source.
    pub account: AccountId,
    /// The source's [`crate::accounts::Account::credential_revision`] last taken.
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub last_synced: Option<SystemTime>,
    /// Why the last sync failed, until one works.
    #[serde(default)]
    pub error: Option<String>,
    /// The source stopped syncing it here (Stop syncing or Revoke there): its login is gone
    /// and nothing more is asked of the source.
    #[serde(default)]
    pub stopped: bool,
    /// Who the account is, from the source's last read: Claude's long-lived login doesn't
    /// report its email, name or plan.
    #[serde(default)]
    pub identity: SyncedIdentity,
    /// [`SyncTarget::route_through_source`], as the source last sent it.
    #[serde(default)]
    pub route_through_source: bool,
}

/// Claude's long-lived login for an account's other machines, made on its source by
/// `claude setup-token` in a terminal ([`crate::terminal::TerminalKey::LongLivedLogin`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LongLivedLogin {
    /// None being made: made already, or not asked for.
    #[default]
    Idle,
    /// Its terminal runs, waiting for the user's approval in the browser.
    Running,
    /// Its terminal ended without a token, saying why.
    Failed(String),
}

/// An account's email, name and plan, as its source read them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncedIdentity {
    pub email: Option<String>,
    pub name: Option<String>,
    pub plan: Option<String>,
}

impl SyncedIdentity {
    pub fn of(status: &AccountStatus) -> Self {
        Self {
            email: status.email.clone(),
            name: status.name.clone(),
            plan: status.plan.clone(),
        }
    }

    /// Fills in what a read on the target left out.
    pub fn fill(&self, status: &mut AccountStatus) {
        if status.email.is_none() {
            status.email = self.email.clone();
        }
        if status.name.is_none() {
            status.name = self.name.clone();
        }
        if status.plan.is_none() {
            status.plan = self.plan.clone();
        }
    }
}

/// Which of an agent's accounts can sync, for the card's "Synced to" row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoginSyncSupport {
    /// Never: Antigravity's login stays on its machine.
    #[default]
    Never,
    /// Only an account that logs in with an API key agentZ keeps.
    KeyAccounts,
    /// Every account.
    Always,
}

impl LoginSyncSupport {
    pub fn syncs(self, logs_in_with_key: bool) -> bool {
        match self {
            LoginSyncSupport::Never => false,
            LoginSyncSupport::KeyAccounts => logs_in_with_key,
            LoginSyncSupport::Always => true,
        }
    }
}

/// The login a target is sent.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoginCopy {
    /// Claude's long-lived token, run on the target in its description's variable
    /// (`CLAUDE_CODE_OAUTH_TOKEN`).
    Token(String),
    /// Files by their path in the account's folder, as the target writes them: Devin's
    /// `credentials.toml`, Codex's `auth.json` with `tokens.refresh_token` set to `""`.
    Files(Vec<SyncedFile>),
    /// An API key, kept as the target's key login.
    Key(String),
}

/// Without the login itself: messages are logged where they weren't expected.
impl std::fmt::Debug for LoginCopy {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Token(_) => formatter.write_str("Token"),
            Self::Files(files) => {
                let paths = files.iter().map(|file| &file.path);
                formatter.write_str("Files")?;
                formatter.debug_set().entries(paths).finish()
            }
            Self::Key(_) => formatter.write_str("Key"),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedFile {
    pub path: String,
    pub contents: String,
}

impl std::fmt::Debug for SyncedFile {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SyncedFile")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

/// How a target's server reaches the source's for the latest login while the app is closed:
/// its network listener, checked as an app checks it, with the token it was given.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullAccess {
    pub token: String,
    /// The SHA-256 of the source's certificate, pinned.
    pub fingerprint: String,
    /// `host:port`, in the order they're tried. Empty while the source listens on neither
    /// this network nor Tailscale.
    pub addresses: Vec<String>,
}

impl std::fmt::Debug for PullAccess {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PullAccess")
            .field("fingerprint", &self.fingerprint)
            .field("addresses", &self.addresses)
            .finish_non_exhaustive()
    }
}

/// A source account's login, for one target.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyncedLogin {
    pub agent_id: AgentId,
    /// The source's machine id and host name, and its account.
    pub machine_id: String,
    pub machine_name: String,
    pub account: AccountId,
    /// [`crate::accounts::Account::credential_revision`].
    pub revision: u64,
    pub login: LoginCopy,
    pub identity: SyncedIdentity,
    /// The source's last read, which the target shows until it reads the account itself.
    pub status: Option<StatusRead>,
    pub route_through_source: bool,
    /// `None` in what a pull answers, which came over it.
    pub pull: Option<PullAccess>,
}

/// [`crate::Request::AccountSync`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AccountSyncRequest {
    /// On the source: syncs the account to the machine. Refused for Antigravity. Claude's
    /// first sync starts `claude setup-token` in the account's folder
    /// ([`crate::terminal::TerminalKey::LongLivedLogin`]), whose approval in the browser is the
    /// only step left to the user.
    AddTarget {
        agent_id: AgentId,
        account: AccountId,
        machine_id: String,
        machine_name: String,
        route_through_source: bool,
    },
    /// On the source: Stop syncing. Its token stops working; the app tells the target to drop
    /// the login, which a target that pulls learns too.
    RemoveTarget {
        agent_id: AgentId,
        account: AccountId,
        machine_id: String,
    },
    /// On the source: the picker's route switch for one target.
    SetRoute {
        agent_id: AgentId,
        account: AccountId,
        machine_id: String,
        on: bool,
    },
    /// On the source: Sharing's Revoke, every account synced to the machine, and its
    /// credential for the Agent HTTPS exit.
    RevokeMachine { machine_id: String },
    /// On the source: runs `claude setup-token` again, after one that failed or was closed.
    MakeLongLivedLogin {
        agent_id: AgentId,
        account: AccountId,
    },
    /// On the source: the login for the target, [`AccountSyncResponse::Login`]. Refused
    /// until there's one to send (Claude's long-lived token not made yet).
    Export {
        agent_id: AgentId,
        account: AccountId,
        machine_id: String,
    },
    /// On a target: keeps a login pushed by the app, adding the synced account the first
    /// time: [`AccountSyncResponse::Stored`].
    Store(Box<SyncedLogin>),
    /// On a target: asks the source's server for the latest login over the network (Sync
    /// Now while the app can't reach the source).
    Pull {
        agent_id: AgentId,
        account: AccountId,
    },
    /// On a target: the source stopped syncing these accounts here, so their logins go.
    SourceStopped {
        machine_id: String,
        /// The source's accounts of the agent; every one of them when `None`.
        agent_id: Option<AgentId>,
        account: Option<AccountId>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AccountSyncResponse {
    Login(Box<SyncedLogin>),
    /// The synced account on the target.
    Stored(AccountId),
}

/// What a target asks the source for over the network.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyncPull {
    /// The latest login. `renew` has Codex renew its login first, when it nears its end
    /// or the vendor refused the copy.
    Latest { renew: bool },
    /// Stop syncing here: Remove on the target. `release_exit` when the removed account was
    /// the target's last one going out through the source's Agent HTTPS exit, whose credential
    /// for the target then goes too.
    Stop { release_exit: bool },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synced_identity_fills_only_what_a_read_left_out() {
        let identity = SyncedIdentity {
            email: Some("dana@example.com".into()),
            name: Some("Dana".into()),
            plan: Some("Max".into()),
        };
        let mut status = AccountStatus {
            plan: Some("Pro".into()),
            ..AccountStatus::default()
        };
        identity.fill(&mut status);
        assert_eq!(status.email.as_deref(), Some("dana@example.com"));
        assert_eq!(status.name.as_deref(), Some("Dana"));
        assert_eq!(status.plan.as_deref(), Some("Pro"));
    }

    #[test]
    fn which_accounts_sync() {
        assert!(!LoginSyncSupport::Never.syncs(true));
        assert!(LoginSyncSupport::KeyAccounts.syncs(true));
        assert!(!LoginSyncSupport::KeyAccounts.syncs(false));
        assert!(LoginSyncSupport::Always.syncs(false));
    }
}
