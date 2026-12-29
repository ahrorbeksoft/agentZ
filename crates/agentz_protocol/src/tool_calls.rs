//! Tool calls: who makes one, its answer, and relaying one to the app's other machines, which
//! the server knows as its [`Peers`].

use std::path::PathBuf;

use projects::ProjectId;
use serde::{Deserialize, Serialize};

use crate::ThreadId;
// Only the docs link to it.
#[cfg(doc)]
use crate::Request;

/// The machines an app reaches besides this server's, as it names them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Peers {
    /// What the app calls this server's machine.
    pub this_machine: String,
    /// The app runs on another device than this server: changes it makes for the server —
    /// like the app's own settings — are a remote's, which the user always confirms.
    #[serde(default)]
    pub is_remote: bool,
    pub machines: Vec<PeerMachine>,
    /// For each project here that the app combines with projects on other machines, those.
    pub checkouts: Vec<PeerCheckouts>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PeerMachine {
    pub name: String,
    /// Its server's machine id, once the app has connected to it: each app has its own names.
    pub id: Option<String>,
    /// Its host name, for an app that doesn't have it.
    pub host: Option<String>,
    pub online: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PeerCheckouts {
    pub project_id: ProjectId,
    pub checkouts: Vec<PeerCheckout>,
}

/// A project on another machine, by its folder there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PeerCheckout {
    pub machine: String,
    pub path: PathBuf,
}

/// A tool call for another machine: the client runs it there for the project at `path`
/// ([`ToolCaller::Relayed`]) and answers with [`Request::RelayToolResult`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RelayToolCall {
    pub relay_id: u64,
    pub machine: String,
    /// `None` when the project isn't there, for the tools that work without one: terminals at
    /// the machine's folders and adding a project.
    pub path: Option<PathBuf>,
    /// From a chat, which reads every project's threads there ([`ToolCaller::RelayedChat`]).
    #[serde(default)]
    pub from_chat: bool,
    pub name: String,
    pub arguments: serde_json::Value,
}

/// The argument the calling machine's server gives a relayed `agentz_command_run`: the command's
/// key, which [`crate::Request::StopRelayedCommand`] names. Not one agents are offered.
pub const RELAYED_COMMAND: &str = "relayedCommand";

/// The environment variable that carries a session's tool credential to its agent's shell, for
/// `agentz-server call` run there to pass as [`ToolCaller::Session`]. The bridge and
/// MCP-over-ACP carry the same credential their own way.
pub const TOOL_TOKEN_VARIABLE: &str = "AGENTZ_TOOL_TOKEN";

/// Who is calling a tool, which decides the project it may manage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToolCaller {
    /// The credential the agent's session was given: the MCP bridge's `AGENTZ_MCP_TOKEN`, the
    /// server id of its MCP-over-ACP server, or the shell's [`TOOL_TOKEN_VARIABLE`].
    Session(String),
    /// A thread, as the CLI knows it from `AGENTZ_THREAD_ID`.
    Thread(ThreadId),
    /// A directory inside a project, as the CLI run elsewhere knows it.
    Directory(PathBuf),
    /// A project's checkout, for a call another machine's server relayed through the app
    /// ([`RelayToolCall`]), or no project for one that needs none. It runs here only:
    /// relaying it on would let two machines pass a call back and forth forever.
    Relayed(Option<PathBuf>),
    /// A chat's call relayed from another machine ([`RelayToolCall::from_chat`]): it reads any
    /// project's threads, diffs and workspaces here, and changes nothing. Not relayed on either.
    RelayedChat,
}

/// A tool's answer: its result, or for a failure `{"code", "message"}` with t3code's failure
/// codes. The MCP bridge wraps it as a `tools/call` result.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolResult {
    pub value: serde_json::Value,
    pub is_error: bool,
}
