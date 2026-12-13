//! Updating a server that can't hand off live (round topic 8 A in `design/windows/`, t3code's
//! restart and `RestartContinuation`): Windows has no way to pass its pipes and consoles to
//! another process. Update Server there stops the server as a restart does, noting the turns
//! it cuts short, then starts the new binary at the same path; the new server continues those
//! turns ("Continue where you left off"), brings agent CLIs in terminals back with their
//! sessions and starts plain shells fresh. When the new binary doesn't start, the one before
//! is put back ([`crate::previous_binary`]) and started, and the update says why.
//!
//! The server records the restart ([`Restart`]) and stops; the binary's `run` then starts the
//! new server once this one has let go of its socket, and answers the clients that asked.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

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
    /// The new server listens on the socket now.
    Restarted,
    /// The new server didn't start; why, and what runs now.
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
    /// Tells the clients that asked how it went.
    pub fn answer(self, answer: RestartAnswer) {
        for reply in self.replies {
            reply(answer.clone());
        }
    }
}

/// Where the server leaves the restart for its binary's `run`, which outlives the server.
pub(crate) type RestartSlot = Arc<Mutex<Option<Restart>>>;
