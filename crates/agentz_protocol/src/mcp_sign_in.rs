//! Signing in to an MCP server once, on a machine, so every agent that gets the server
//! uses the machine's sign-in (design/mcp-auth). The grants themselves never leave the
//! server: clients see only [`McpSignInStatus`], beside each server in
//! [`Event::McpServers`](crate::Event::McpServers).

use std::time::SystemTime;

use serde::{Deserialize, Serialize};

/// What a client can ask of the server's MCP sign-ins: [`Request::McpSignIn`].
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub enum McpSignInRequest {
    /// Starts signing `server` in: the server binds `127.0.0.1:0/callback`, discovers and
    /// registers, then answers [`Response::McpSignInStarted`](crate::Response) with the page
    /// to open. `client_secret` is the secret the user was asked for once the server needed a
    /// client they register with it themselves ([`McpSignInState::ClientNeeded`]); it is kept
    /// privately with the grant the sign-in makes, never in the server's configuration.
    Start {
        server: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_secret: Option<String>,
    },
    /// Finishes the sign-in with the whole address the browser landed on, pasted where
    /// nothing could listen for it (the web app). The loopback listener's callbacks go
    /// through the same checks.
    Complete {
        server: String,
        callback_url: String,
    },
    /// Drops a sign-in still waiting for its browser step.
    Cancel { server: String },
    /// Forgets the sign-in, revoking its refresh token where the issuer offers it.
    LogOut { server: String },
}

// The callback address carries the code and state, and `client_secret` is one: Debug names
// only the variant and the server, so a logged request never holds a secret.
impl std::fmt::Debug for McpSignInRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Start { server, .. } => f
                .debug_struct("Start")
                .field("server", server)
                .field("client_secret", &"[redacted]")
                .finish(),
            Self::Complete { server, .. } => f
                .debug_struct("Complete")
                .field("server", server)
                .field("callback_url", &"[redacted]")
                .finish(),
            Self::Cancel { server } => f.debug_tuple("Cancel").field(server).finish(),
            Self::LogOut { server } => f.debug_tuple("LogOut").field(server).finish(),
        }
    }
}

/// Where a server's sign-in stands, as its row shows it (topic 1's tag).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum McpSignInState {
    /// The server asks for a sign-in and the machine holds none.
    NeedsSignIn,
    /// A sign-in is waiting for its browser step.
    Authenticating,
    SignedIn,
    /// The grant ended (its refresh token was refused); sign in again.
    Expired,
    /// The server needs a client registered with it by hand: its Client ID, and if it asks,
    /// its secret, submitted on the next [`McpSignInRequest::Start`].
    ClientNeeded,
    /// The last attempt or probe failed; the reason, without addresses or bodies.
    Error(String),
}

/// What a signed-in server's row and Configure form can say. Nothing here is a secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpSignInStatus {
    pub state: McpSignInState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_in_at: Option<SystemTime>,
    /// When the grant last renewed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renewed_at: Option<SystemTime>,
    /// When the access token runs out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<SystemTime>,
    /// The access granted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
    /// The authorization server the grant came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    /// How agentZ registered with the issuer: its client metadata document
    /// (`"client-metadata"`), dynamic registration (`"dcr"`), or a client the user added
    /// (`"configured"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registration: Option<String>,
    /// The machine the sign-in lives on, when it isn't this one ("Signed in through …").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    /// The machines using this machine's sign-in ("used by …").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used_by: Vec<String>,
}

impl McpSignInStatus {
    pub fn new(state: McpSignInState) -> Self {
        Self {
            state,
            signed_in_at: None,
            renewed_at: None,
            expires_at: None,
            scopes: Vec::new(),
            issuer: None,
            registration: None,
            via: None,
            used_by: Vec::new(),
        }
    }
}
