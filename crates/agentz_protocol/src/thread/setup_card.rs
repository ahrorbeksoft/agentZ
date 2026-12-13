//! A card the server raises on a thread for the user to answer: a confirmation for a change a
//! catalog tool asked to make, or a sign-in step (`design/agent-control-everything`). Cards
//! reach the clients with the thread's state, as elicitations do.

use std::time::SystemTime;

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
    Confirm { title: String, lines: Vec<String> },
    /// Signing the account in here. `started` once the card became its account's login
    /// session.
    Login {
        agent_id: AgentId,
        account: AccountId,
        name: String,
        started: bool,
    },
    /// An MCP server that needs the user to sign in in a browser (`design/mcp-auth`), with the
    /// page's URL and why a failed step failed.
    McpSignIn {
        server: String,
        url: String,
        started: bool,
        error: Option<String>,
    },
}

/// The user's answer to a card; which fit its kind is the server's to check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SetupAnswer {
    Allow,
    Deny,
    NotNow,
    SignIn,
    Cancel,
    TryAgain,
}
