//! A card the server raises on a thread for the user to answer: a confirmation for a change a
//! catalog tool asked to make, or a sign-in step (`design/agent-control-everything`). Cards
//! reach the clients with the thread's state, as elicitations do.

use std::time::SystemTime;

use projects::MovedMachine;
use serde::{Deserialize, Serialize};

use crate::accounts::AccountId;
use crate::agents::AgentId;

/// One card. The first answer wins: `outcome` folds the card to a line once set
/// ([`crate::Request::AnswerSetupCard`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetupCard {
    /// The id its answer names it by, unique per server run.
    pub id: u64,
    /// The entry the card is shown after.
    pub after_entry: usize,
    /// The machine it acts on, so a card naming another machine says so.
    pub machine: String,
    /// The message of the user's that led to it, its first line.
    pub because: String,
    pub raised_at: SystemTime,
    pub kind: SetupKind,
    /// What the user chose, folded to a line ("You allowed it", "Not answered", …), `None`
    /// while the card is open.
    #[serde(default)]
    pub outcome: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SetupKind {
    /// The change a catalog tool asked to make, with what it changes, a line each.
    /// `can_always_allow` is whether Always Allow would let it run without asking next time:
    /// not for a change relayed from another machine, nor one that always asks.
    Confirm {
        title: String,
        lines: Vec<String>,
        #[serde(default)]
        can_always_allow: bool,
    },
    /// Signing the account in here. `session` is the login session the card became once the
    /// user asked to sign in, which a client subscribes to as `ConnectionId::LoginSession`;
    /// `error` is why the last try failed, while it stays open for another.
    Login {
        agent_id: AgentId,
        account: AccountId,
        name: String,
        account_name: String,
        session: Option<u64>,
        error: Option<String>,
    },
    /// An MCP server that needs the user to sign in in a browser (`design/mcp-auth`), with the
    /// page's URL and why a failed step failed.
    McpSignIn {
        server: String,
        url: String,
        started: bool,
        error: Option<String>,
    },
    /// Pairing a device or a browser (`browsers`). The code and QR go only to the answering
    /// app — they never sit in the card itself, the transcript or the activity log.
    Pairing {
        browsers: bool,
        started: bool,
        error: Option<String>,
    },
    /// Moving the thread to another machine (`design/december-29/move-thread.md`), answered by
    /// [`crate::thread_move::MoveRequest::Accept`] or Not Now. `machine` is the one the agent
    /// named; `prompt` is what it goes on with there, whole and as it's sent.
    Move {
        machine: Option<MovedMachine>,
        prompt: Option<String>,
    },
}

impl SetupKind {
    /// Whether the agent hears how the card ended. After a no to a move there's nothing left for
    /// it to do, and hearing it would start a turn.
    pub fn tells_agent(&self) -> bool {
        !matches!(self, Self::Move { .. })
    }

    /// Whether the card asks for a yes, as an agent's permission request does: a change to
    /// allow, a pairing, or a move. The sign-ins ask for something the user does.
    pub fn asks_approval(&self) -> bool {
        match self {
            Self::Confirm { .. } | Self::Pairing { .. } | Self::Move { .. } => true,
            Self::Login { .. } | Self::McpSignIn { .. } => false,
        }
    }
}

/// The user's answer to a card; which fit its kind is the server's to check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SetupAnswer {
    Allow,
    /// Allow, and let the tool change without asking from now on, on this machine.
    AlwaysAllow,
    Deny,
    NotNow,
    SignIn,
    Cancel,
    TryAgain,
}
