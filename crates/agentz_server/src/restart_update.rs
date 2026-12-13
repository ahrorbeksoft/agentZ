//! Updating a server that can't hand off live (round topic 8 A in `design/windows/`, t3code's
//! restart and `RestartContinuation`): Windows has no way to pass its pipes and consoles to
//! another process. Update Server there stops the server as a restart does, noting the turns
//! it cuts short, then starts the new binary at the same path; the new server continues those
//! turns ("Continue where you left off"), brings agent CLIs in terminals back with their
//! sessions and starts plain shells fresh. When the new binary doesn't start, the one before
//! is put back ([`crate::previous_binary`]) and started, and the update says why.
//!
//! The server records the restart ([`Restart`]) and stops; the binary's `run` then tells the
//! clients that asked it's restarting ([`RestartAnswer::Restarting`]), closes every local
//! connection with its socket, and starts the new server. A Windows named pipe can't be
//! created again while any instance of it is open, the server's end of a client's connection
//! included, so no client can stay to hear how it went: the binary records that ([`RestartOutcome`]) for
//! `agentz-server update` to read once it has hung up.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

/// Set (to anything) for a server to update by restarting even where it could hand off, so
/// the restart is built and tested on Unix. Its children inherit it, so the server it starts
/// restarts too.
pub const NO_HAND_OFF_VARIABLE: &str = "AGENTZ_NO_HAND_OFF";

/// Whether [`NO_HAND_OFF_VARIABLE`] is set.
pub fn hand_off_disabled() -> bool {
    std::env::var_os(NO_HAND_OFF_VARIABLE).is_some()
}

/// What a client that asked for the update hears.
#[derive(Clone, Debug, PartialEq)]
pub enum RestartAnswer {
    /// Nothing was done: restarting would stop these threads' turns and this many terminals,
    /// and the client didn't say to stop them.
    WouldRestart { turns: Vec<String>, terminals: u32 },
    /// The server stopped and starts the new binary now, once the connection is closed:
    /// [`read_outcome`] says how it went.
    Restarting,
    /// Nothing was done, and why.
    Failed(String),
}

pub(crate) type RestartReply = Box<dyn FnOnce(RestartAnswer) + Send>;

/// A restart the server stopped for: the binary to start in its place.
pub struct Restart {
    /// The binary to start: the one at the server's path, or the one the client named (the
    /// app's own, for This Mac).
    pub executable: PathBuf,
    /// The server's own binary, started again (put back first, when `executable` is the
    /// same path) when `executable` doesn't start.
    pub own: PathBuf,
    pub(crate) replies: Vec<RestartReply>,
}

impl Restart {
    /// Tells the clients that asked that the server restarts now.
    pub fn answer_restarting(&mut self) {
        for reply in self.replies.drain(..) {
            reply(RestartAnswer::Restarting);
        }
    }
}

/// How a restart went, recorded by the binary that carried it out, since the clients that
/// asked have hung up by then.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RestartOutcome {
    /// The server that stopped to restart.
    pub from_pid: u32,
    /// The server that runs now, if any: the new one, or the one before put back.
    pub pid: Option<u32>,
    /// Why the new server didn't start, and what runs instead; `None` when it did.
    pub failure: Option<String>,
}

fn outcome_path(data_dir: &Path) -> PathBuf {
    data_dir.join("server").join("restart.json")
}

/// Records how the restart of the server `outcome.from_pid` went, aside and renamed into
/// place, so a reader never finds it half-written.
pub fn write_outcome(data_dir: &Path, outcome: &RestartOutcome) -> Result<()> {
    let path = outcome_path(data_dir);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    let written = path.with_extension(format!("json.{}", std::process::id()));
    std::fs::write(&written, serde_json::to_vec(outcome)?)
        .and_then(|()| std::fs::rename(&written, &path))
        .with_context(|| format!("writing {}", path.display()))
}

/// How the restart of the server `from_pid` went, once its binary has recorded it.
pub fn read_outcome(data_dir: &Path, from_pid: u32) -> Option<RestartOutcome> {
    let text = std::fs::read(outcome_path(data_dir)).ok()?;
    let outcome: RestartOutcome = serde_json::from_slice(&text).ok()?;
    (outcome.from_pid == from_pid).then_some(outcome)
}

/// Where the server leaves the restart for its binary's `run`, which outlives the server.
pub(crate) type RestartSlot = Arc<Mutex<Option<Restart>>>;
