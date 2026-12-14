//! MCP sign-in sync (design/mcp-auth topics 10-12): a sign-in made on one machine (its
//! **owner**) serves the user's other machines whose server of the same name answers at
//! the same URL. The owner alone holds the refresh token and renews; every other machine
//! keeps a **copy** — the access token only — pushed by the app while it's open
//! ([`McpSyncRequest::Export`], then [`McpSyncRequest::Store`]) and pulled over the
//! owner's network listener while it's closed
//! ([`crate::network::NetworkHello::SyncedLogin`] with
//! [`crate::account_sync::SyncPull::McpSignIn`]).
//!
//! A copy carries no way to renew itself: no refresh token, no client secret, no usable
//! endpoint — only the owner mints a new access token.

use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::account_sync::PullAccess;

/// A sign-in's access token for one target machine: everything a copy needs to act as
/// the grant on a machine that isn't the sign-in's owner, and how that machine asks the
/// owner for the next one (`pull`, `None` in a pull's own answer — it came over it).
/// No refresh token, no client secret, no endpoint ever leaves the owner.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct McpCopy {
    /// The MCP server's name, as `mcp_servers` knows it on both machines.
    pub server: String,
    /// The server's address the grant was made for — a copy never applies to another.
    pub url: String,
    /// [`crate::MachineInfo::id`] of the owner's server.
    pub machine_id: String,
    /// The owner's host name, for the row's "Signed in through …".
    pub machine_name: String,
    /// [`crate::MachineInfo::id`] of the machine this copy is for — a Store naming
    /// another is refused.
    pub target_id: String,
    /// When the owner signed in.
    pub signed_in_at: SystemTime,
    /// When the owner last renewed — the copy's revision is
    /// `renewed_at.unwrap_or(signed_in_at)` (`pull` asks for "newer than this").
    #[serde(default)]
    pub renewed_at: Option<SystemTime>,
    /// When the access token runs out.
    #[serde(default)]
    pub expires_at: Option<SystemTime>,
    /// The access granted.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// The authorization server the grant came from, for the row.
    pub issuer: String,
    /// How agentZ registered with it, for the row (`"client-metadata"`, `"dcr"`,
    /// `"configured"`).
    pub registration: String,
    /// The current access token — the only secret a copy holds.
    pub access_token: String,
    /// How this machine pulls the next copy (`pull` is `None` in a pull's answer).
    pub pull: Option<PullAccess>,
}

impl McpCopy {
    /// The revision this copy is: the owner's last renewal, or its sign-in. A pull or
    /// push whose revision isn't newer must not overwrite what a target already holds.
    pub fn revision(&self) -> SystemTime {
        self.renewed_at.unwrap_or(self.signed_in_at)
    }
}

impl std::fmt::Debug for McpCopy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpCopy")
            .field("server", &self.server)
            .field("url", &self.url)
            .field("machine_id", &self.machine_id)
            .field("machine_name", &self.machine_name)
            .field("target_id", &self.target_id)
            .field("signed_in_at", &self.signed_in_at)
            .field("renewed_at", &self.renewed_at)
            .field("expires_at", &self.expires_at)
            .field("scopes", &self.scopes)
            .field("issuer", &self.issuer)
            .field("registration", &self.registration)
            .field("access_token", &"[redacted]")
            .field(
                "pull",
                &self
                    .pull
                    .as_ref()
                    .map(|pull| (pull.fingerprint.as_str(), pull.addresses.len())),
            )
            .finish()
    }
}

/// [`crate::Request::McpSync`]: the app playing courier between two of its machines.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum McpSyncRequest {
    /// On the owner: the copy for `target_id`, answered [`crate::Response::McpCopy`].
    /// `rejected_revision` names the copy revision the target's upstream refused —
    /// while it still is the owner's revision, the owner renews first (the token the
    /// copy holds is dead); an older one asks for no renewal, so an expired-token push
    /// doesn't renew a sign-in that already moved on.
    Export {
        server: String,
        url: String,
        target_id: String,
        target_name: String,
        rejected_revision: Option<SystemTime>,
    },
    /// On a target: keeps a copy the app pushed. Refused when it isn't for this machine
    /// (`target_id`), when it names this machine's own sign-in, when no server `server`
    /// answers at `url` here or one with its own `Authorization` header does, when its
    /// revision isn't newer than the copy already held, or when a sign-in of this
    /// machine's own stands or is under way.
    Store(Box<McpCopy>),
    /// On a target: the owner stopped sharing the sign-in — its copy goes (pushed by
    /// the app while it's open; over a pull the same word arrives as
    /// [`crate::network::NetworkWelcome::SyncStopped`]).
    SourceStopped {
        server: String,
        url: String,
        machine_id: String,
    },
    /// On the owner: this machine uses the sign-in no longer — its pull token dies and
    /// `used_by` forgets it. The app sends it when the target's server changed, went
    /// away, or got a sign-in of its own.
    RemoveTarget {
        server: String,
        url: String,
        target_id: String,
    },
}
