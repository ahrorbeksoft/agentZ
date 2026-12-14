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
    /// The card's "Not now": the tool call's wait on `server`'s sign-in ends without it,
    /// the card stays (its Sign in still works) and a later sign-in tells the agent.
    NotNow {
        thread_id: projects::ThreadId,
        server: String,
        tool_call_id: String,
    },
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
            Self::NotNow {
                thread_id,
                server,
                tool_call_id,
            } => f
                .debug_struct("NotNow")
                .field("thread_id", thread_id)
                .field("server", server)
                .field("tool_call_id", tool_call_id)
                .finish(),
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
    /// `via`'s machine id — the app picks the owner by id, the row shows the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_id: Option<String>,
    /// The machines using this machine's sign-in ("used by …").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used_by: Vec<String>,
    /// `used_by`'s machine ids — the app tells the owner to forget one that's gone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used_by_ids: Vec<String>,
    /// The copy on this machine needs a fresh access token its own pull can't get
    /// (the owner listens nowhere it can reach): the app pushes one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub renewal_requested: bool,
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
            via_id: None,
            used_by: Vec::new(),
            used_by_ids: Vec::new(),
            renewal_requested: false,
        }
    }
}

/// A thread's card asking the user to sign an MCP server in (design/mcp-auth topics
/// 3+4): a view of the sign-in's shared status, anchored in the conversation after the
/// tool call that needs it. Nothing secret ever lands on it — `url` is [`display_url`]'s.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpSignInCard {
    /// The entry it shows after: the tool call's, or the conversation's end.
    pub entry: usize,
    /// The MCP server's name, as `mcp_servers` knows it.
    pub server: String,
    /// Its address as it shows, sanitized by [`display_url`].
    pub url: String,
    /// The tool call waiting on the sign-in, when one is — `None` for a mid-thread
    /// notice that holds nothing (a call that already failed for want of it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_by: Option<String>,
    /// The turn the card belongs to; a mid-thread notice shows once per (turn, server).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_started_at: Option<SystemTime>,
    /// A tool call holds on the user's answer — attention, as a pending question's.
    pub waiting: bool,
    /// The sign-in finished; the card settles to "Signed in to …".
    pub signed_in: bool,
    /// The call was answered "agentZ will tell you when they do" — the sign-in owes it
    /// one message, cleared once it's sent.
    #[serde(default)]
    pub notify_on_sign_in: bool,
    /// sha256 hex of the server's exact address, stamped by the server — a save that
    /// changed even only its query ends the cards and waits that hold it.
    #[serde(default)]
    pub url_fingerprint: String,
}

/// A server's address as a card shows it: the query, fragment and credentials a
/// configuration's URL could carry never leave the server in one. What doesn't parse
/// shows nothing.
pub fn display_url(server_url: &str) -> String {
    let Ok(url) = url::Url::parse(server_url) else {
        return String::new();
    };
    let mut display = format!("{}://", url.scheme());
    if let Some(host) = url.host_str() {
        display.push_str(host);
    }
    if let Some(port) = url.port() {
        display.push_str(&format!(":{port}"));
    }
    display.push_str(url.path());
    display
}
