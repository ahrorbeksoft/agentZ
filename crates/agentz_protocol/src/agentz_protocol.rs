//! What `agentz-server` and its clients (the app, and later the MCP bridge and CLI) say to each
//! other, and how it's framed.
//!
//! - **Framing:** each message is JSON behind a little-endian `u32` length, as in herdr's wire
//!   protocol. It runs over any byte stream: a unix socket, or SSH's stdio through `proxy`.
//! - **Handshake:** the client sends a [`ClientHello`], the server answers with a
//!   [`ServerWelcome`].
//! - **Messages:** [`Request`]s carry ids and get one [`Response`] each. Subscriptions start
//!   with a snapshot in the response, then [`Event`]s follow.
//! - **Compatibility:** the app and its servers update together, so enums refuse variants they
//!   don't know, but for the few a saved file can hold. A change the other side would refuse
//!   raises [`PROTOCOL_VERSION`]; peers whose versions differ then speak only the [`bare`]
//!   protocol, which updates the server. What a server can't do on its platform is missing from
//!   its [`ServerWelcome::capabilities`].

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
pub mod sign_in_page;
pub mod skills;
pub mod storage;
pub mod terminal;
pub mod terminal_keys;
pub mod thread;
pub mod thread_move;
pub mod title_generation;
mod tool_calls;
pub mod usage_stats;
pub mod withheld;
pub mod workspace;

pub use framing::{
    MAX_FRAME_SIZE, MessageReader, MessageWriter, TooLarge, UnknownMessage, compression,
    read_frame, read_message, read_message_within, write_message,
};
pub use machine::{MachineIcon, MachineInfo, MachineKind};
pub use messages::{
    ClientHello, ClientKind, ClientMessage, ConnectionId, ErrorResponse, Event, ProjectsRevision,
    Response, ServerMessage, ServerWelcome, SessionSnapshot,
};
pub use prompts::{
    DirectoryEntry, DirectoryListing, FileEntry, FileListing, FileStatus, GitFileStatus,
    PromptPart, is_secret_name, parse_secret_uri, prompt_markdown, secret_reference, secret_uri,
};
pub use request::{AgentSettingsChange, FilesOf, Request};
pub use tool_calls::{
    PeerCheckout, PeerCheckouts, PeerMachine, Peers, RELAYED_COMMAND, RelayToolCall,
    TOOL_TOKEN_VARIABLE, ToolCaller, ToolResult,
};

/// Threads are named by it throughout the protocol, so clients that don't otherwise use
/// `projects` can too.
pub use projects::ThreadId;

/// Raised by hand when frames change in a way the other side would refuse (a request, response
/// or event it doesn't know, a field changed or removed). A client and server whose versions
/// differ can only update the server, over the [`bare`] protocol, which never changes.
pub const PROTOCOL_VERSION: u32 = 7;

/// [`ServerWelcome::capabilities`]: the server can hand its terminals to the binary installed
/// now and exit ([`Request::HandOff`]), so updating it keeps them running.
pub const CAPABILITY_HAND_OFF: &str = "hand_off";

/// How many delegated tasks a thread runs at once until the user picks another number
/// ([`Request::SetSubthreadLimit`]).
pub const DEFAULT_SUBTHREAD_LIMIT: u32 = 4;
