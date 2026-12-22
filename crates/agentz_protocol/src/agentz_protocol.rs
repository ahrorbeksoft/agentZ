//! What `agentz-server` and its clients (the app, and later the MCP bridge and CLI) say to each
//! other, and how it's framed.
//!
//! - **Framing:** each message is JSON behind a little-endian `u32` length, as in herdr's wire
//!   protocol. It runs over any byte stream: a unix socket, or SSH's stdio through `proxy`.
//! - **Handshake:** the client sends a [`ClientHello`], the server answers with a
//!   [`ServerWelcome`].
//! - **Messages:** [`Request`]s carry ids and get one [`Response`] each. Subscriptions start
//!   with a snapshot in the response, then [`Event`]s follow.
//! - **Compatibility:** the app and its servers update together, so the envelope and hot
//!   payload enums refuse variants they don't know. New fields need serde defaults, and clients
//!   turn off features the server's [`ServerWelcome::capabilities`] don't list (herdr's and
//!   t3code's rule). A change the other side would refuse raises [`PROTOCOL_VERSION`]; peers
//!   whose versions differ then speak only the [`bare`] protocol, which updates the server.

pub mod account_sync;
pub mod accounts;
pub mod agents;
pub mod artifacts;
pub mod attachments;
pub mod bare;
pub mod browser_files;
pub mod diff;
pub mod editors;
mod framing;
pub mod https_exit;
pub mod instructions;
pub mod layout;
pub mod mac_permissions;
mod machine;
pub mod machine_load;
pub mod mcp_servers;
pub mod mcp_sign_in;
pub mod message_search;
mod messages;
pub mod models;
pub mod network;
mod prompts;
mod request;
pub mod server_status;
pub mod setup;
pub mod skills;
pub mod spaces;
pub mod storage;
pub mod terminal;
pub mod terminal_keys;
pub mod thread;
pub mod title_generation;
mod tool_calls;
pub mod usage_stats;
pub mod workspace;

pub use framing::{
    MAX_FRAME_SIZE, MessageReader, MessageWriter, compression, read_frame, read_message,
    write_message,
};
pub use machine::{MachineIcon, MachineInfo, MachineKind};
pub use messages::{
    ClientHello, ClientKind, ClientMessage, ConnectionId, ErrorResponse, Event, ProjectsRevision,
    Response, ServerMessage, ServerWelcome, SessionSnapshot, TaskDetails,
};
pub use prompts::{
    DirectoryEntry, DirectoryListing, FileEntry, FileListing, FileStatus, GitFileStatus,
    PromptPart, is_secret_name, parse_secret_uri, secret_reference, secret_uri,
};
pub use request::{AgentSettingsChange, FilesOf, Request};
pub use tool_calls::{
    PeerCheckout, PeerCheckouts, PeerMachine, Peers, RelayToolCall, TOOL_TOKEN_VARIABLE,
    ToolCaller, ToolResult,
};

/// Threads are named by it throughout the protocol, so clients that don't otherwise use
/// `projects` can too.
pub use projects::ThreadId;

/// Raised by hand when frames change in a way the other side would refuse (a request, response
/// or event it doesn't know, a field changed or removed). A client and server whose versions
/// differ can only update the server, over the [`bare`] protocol, which never changes.
pub const PROTOCOL_VERSION: u32 = 5;

/// [`ServerWelcome::capabilities`]: the server answers [`Request::ThreadDiff`].
pub const CAPABILITY_THREAD_DIFF: &str = "thread_diff";
/// [`ServerWelcome::capabilities`]: threads can work in worktrees and pastures
/// ([`Request::ProjectGit`], [`Request::RemoveWorkspace`] and the rest).
pub const CAPABILITY_WORKSPACES: &str = "workspaces";
/// [`ServerWelcome::capabilities`]: the server runs terminals ([`Request::SubscribeTerminal`]
/// and the rest), and terminal threads.
pub const CAPABILITY_TERMINALS: &str = "terminals";
/// [`ServerWelcome::capabilities`]: the server lists folders ([`Request::BrowseDirectories`]),
/// so projects can be added on its machine.
pub const CAPABILITY_BROWSE_DIRECTORIES: &str = "browse_directories";
/// [`ServerWelcome::capabilities`]: agents can reach the app's other machines through it
/// ([`Request::SetPeers`], [`Event::RelayToolCall`]).
pub const CAPABILITY_RELAY: &str = "relay";
/// [`ServerWelcome::capabilities`]: the server keeps Workspace mode's spaces
/// ([`Request::Spaces`], [`SessionSnapshot::spaces`]) and runs their pane terminals.
pub const CAPABILITY_SPACES: &str = "spaces";
/// [`ServerWelcome::capabilities`]: the server detects its machine's kind and keeps the icon
/// chosen for it ([`SessionSnapshot::machine_icon`], [`Request::SetMachineIcon`]).
pub const CAPABILITY_MACHINE_ICON: &str = "machine_icon";
/// [`ServerWelcome::capabilities`]: a thread's drawer holds several terminals
/// ([`terminal::TerminalKey::DrawerTerminal`], [`Request::DrawerTerminals`]).
pub const CAPABILITY_DRAWER_TERMINALS: &str = "drawer_terminals";
/// [`ServerWelcome::capabilities`]: the server can hand its terminals to the binary installed
/// now and exit ([`Request::HandOff`]), so updating it keeps them running.
pub const CAPABILITY_HAND_OFF: &str = "hand_off";
/// [`ServerWelcome::capabilities`]: the server lists agents' sessions and imports them as
/// threads ([`Request::ListAgentSessions`], [`Request::ImportAgentSessions`]).
pub const CAPABILITY_IMPORT_SESSIONS: &str = "import_sessions";
/// [`ServerWelcome::capabilities`]: the server reads its agents' history for Stats
/// ([`Request::UsageStats`], [`Request::SetModelPrice`]). A machine without it is shown as
/// needing an update.
pub const CAPABILITY_USAGE_STATS: &str = "usage_stats";

/// How many delegated tasks a thread runs at once until the user picks another number
/// ([`Request::SetSubthreadLimit`]).
pub const DEFAULT_SUBTHREAD_LIMIT: u32 = 4;
