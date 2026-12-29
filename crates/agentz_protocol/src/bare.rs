//! The bare protocol: what a client can still ask a server whose protocol version differs
//! from its own (t3code's outdated-host path, round topic 9 A in `design/updates/`), which is
//! to update. A connection whose [`crate::ClientHello`] asks for it (`bare`), or whose
//! protocol versions differ, carries only these frames after the handshake.
//!
//! Like the handshake, these never change: a newer client must be able to update an older
//! server with them. Fields keep their names and meaning; a new one needs a serde default.

use serde::{Deserialize, Serialize};

/// A server's answer to a bare request: what it did, or why it didn't.
pub type BareResult = std::result::Result<BareResponse, UpdateFailure>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BareClientMessage {
    pub id: u64,
    pub request: BareRequest,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BareRequest {
    /// Downloads this machine's `agentz-server-<rust target>.gz` from the release of
    /// `version` (the newest with none), checks it against the release's `SHA256SUMS`, renames
    /// it over the server's binary and hands off to it, as [`BareRequest::HandOff`] does.
    /// Steps come as [`BareServerMessage::Progress`].
    UpdateTo {
        version: Option<String>,
        stop_running_turns: bool,
    },
    /// A part of a server binary the client sends when the server can't reach the release:
    /// the parts in order, from `offset` 0. The last one checks the whole against `sha256`
    /// and installs it over the server's binary, ready for [`BareRequest::HandOff`].
    UploadServer {
        offset: u64,
        total: u64,
        sha256: String,
        /// The part's bytes, in base64.
        data: String,
    },
    /// Hands the terminals and agents to the binary installed at the server's path now, and
    /// exits (`Request::HandOff`). A server that can't hand off restarts into it instead
    /// ([`BareResponse::Restarting`]), only with `stop_running_turns`, since that stops its
    /// turns and terminals ([`BareResponse::WouldRestart`]).
    HandOff { stop_running_turns: bool },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BareServerMessage {
    /// Where the request `id` is.
    Progress { id: u64, step: UpdateStep },
    Response {
        id: u64,
        result: Result<BareResponse, UpdateFailure>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BareResponse {
    /// The new server took over and listens on the socket now; this one exits.
    HandedOff,
    /// The server can't hand off, so it stopped and starts the new binary at its path once the
    /// connection is closed (a Windows pipe can't be made again while one is open). The new
    /// server continues the turns it cut short; the restart notes how it went in the data
    /// directory (`agentz_server::restart_update::read_outcome`), and a client sees which
    /// server answers once it's back.
    Restarting,
    /// Nothing was done: the server can't hand off, so updating restarts it, which stops these
    /// threads' turns (continued once it's back) and this many terminals (agent CLIs come back
    /// with their sessions, shells start fresh). Asked again with `stop_running_turns`, it
    /// restarts.
    WouldRestart { turns: Vec<String>, terminals: u32 },
    /// Nothing was done: turns that can't be handed over run in these threads.
    TurnsRunning(Vec<String>),
    /// [`BareRequest::UpdateTo`] found the server runs that version already.
    AlreadyCurrent(String),
    /// [`BareRequest::UploadServer`] took a part; with the last, the binary is installed.
    Uploaded { received: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateStep {
    /// Reading the release.
    Checking,
    Downloading {
        received: u64,
        total: Option<u64>,
    },
    Verifying,
    Installing,
    HandingOff,
    /// Stopping and starting the new binary, for a server that can't hand off.
    Restarting,
}

/// Why an update didn't happen. The server keeps running the old binary, unless it's `stopping`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateFailure {
    pub stage: UpdateStage,
    pub message: String,
    /// The server was on its way out as it was asked, stopped or handed off to another: ask
    /// whichever runs next, if any does.
    #[serde(default)]
    pub stopping: bool,
}

impl std::fmt::Display for UpdateFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for UpdateFailure {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateStage {
    /// The release couldn't be read or downloaded: the client may send the binary instead.
    Download,
    /// The download didn't match `SHA256SUMS`, or they don't name it.
    Checksum,
    /// It couldn't be put in place (permissions, a full disk).
    Install,
    /// The new server didn't take over, and the old one keeps its terminals and agents.
    HandOff,
    /// The new server didn't start after a restart: the binary before was put back and
    /// started again, and continues the turns.
    Restart,
}
