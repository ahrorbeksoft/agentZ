//! What a server's setup catalog asks the app for ([`AppCall`]), who asked ([`ToolOrigin`]),
//! and the log of the changes agents made ([`Activity`]) — `design/agent-control-everything`.
//!
//! The flow: a catalog action the server can't do itself sends [`crate::Event::AppCall`] to
//! the app, which answers [`crate::Request::AppCallResult`]. A change meant for another
//! machine goes as [`AppCall::Remote`]: the app turns it into [`crate::Request::RunApprovedTool`]
//! on that machine's server, which was already approved where the user asked — never relayed
//! on.

use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use projects::ThreadId;

use crate::accounts::AccountId;
use crate::agents::AgentId;
use crate::skills::SkillFile;
use crate::storage::CleanupRules;

/// The `AppSettings` keys a catalog call may read and write, exactly the app's whitelist
/// — so the `agentz_settings_get`/`_set` schemas can name them. Never `machines` (SSH
/// targets) or `shared` (raw shared values, which [`SharedCall`] covers).
pub const APP_SETTING_KEYS: [&str; 44] = [
    "theme_mode",
    "light_theme",
    "dark_theme",
    "accent_color",
    "window_background",
    "background_picture",
    "soften_background_picture",
    "background_picture_opacity",
    "text_size",
    "reduce_motion",
    "sound_volume",
    "play_sound_when_finished",
    "play_sound_when_input_needed",
    "notify_when_unfocused",
    "download_updates",
    "project_grouping",
    "last_combined_grouping",
    "project_grouping_overrides",
    "show_repository_owner",
    "scope",
    "use_modifier_to_send",
    "show_thinking",
    "working_group",
    "chats",
    "auto_archive",
    "native_subagents",
    "subthread_open_target",
    "subthread_limit",
    "prompt_suggestions",
    "continue_after_restarts",
    "artifact_auto_open",
    "usage_window",
    "design_defaults",
    "project_design_defaults",
    "saved_layouts",
    "is_sidebar_hidden",
    "last_editor",
    "favorite_models",
    "model_preferences",
    "usage_filters",
    "stats_filters",
    "thread_panel_order",
    "thread_panel_items",
    "thread_panel_parts",
];

/// Work a catalog tool needs the app for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AppCall {
    /// Reads one whitelisted `AppSettings` key, by its snake_case field name.
    GetSetting { key: String },
    /// Writes one whitelisted `AppSettings` key (`null` is a value when the field takes
    /// it). Writes answer with the previous value for the log's undo; `expected`, when
    /// given, is the value the write being undone produced — the app refuses the write
    /// when the setting has moved on since.
    SetSetting {
        key: String,
        value: Value,
        expected: Option<Value>,
    },
    /// A Machines page action.
    Machine(MachineCall),
    /// One of Shared's values (Settings › Shared), which `Machines::sync_servers` then
    /// pushes to the machines that follow it.
    Shared(SharedCall),
    /// A catalog tool run on another machine's server, approved where it was asked. The
    /// app sends the machine's server [`crate::Request::RunApprovedTool`].
    Remote {
        machine: String,
        name: String,
        arguments: Value,
    },
    /// Account sync and Network exits, which reach more than one machine.
    Sync(SyncCall),
    /// A thread's app-side state — its entry in the asking machine's viewed file.
    Threads(ThreadCall),
}

/// What the app does to a thread's app-side state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ThreadCall {
    /// Mark Unread on a finished thread: the asking machine's project store drops its
    /// viewed mark.
    MarkUnread { thread_id: ThreadId },
}

/// What Machines can do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum MachineCall {
    /// The machines the app knows: name, label, SSH target (host only, no credentials),
    /// Enabled and connected — never secrets.
    List,
    /// Adds an SSH machine (`user@host[:port]`), labeled or by its host name; `on` is its
    /// Enabled switch.
    Add {
        ssh_target: String,
        label: Option<String>,
        on: bool,
    },
    /// Edits a machine's label, SSH target, or Enabled switch, by its label.
    Edit {
        machine: String,
        label: Option<String>,
        ssh_target: Option<String>,
        enabled: Option<bool>,
    },
    /// Removes the machine, which also pulls its synced logins.
    Remove { machine: String },
    /// Retries the machine's connection.
    Retry { machine: String },
    /// Keep running: the machine's `agentz-server` service.
    KeepRunning { machine: String, on: bool },
    /// Update Server on the machine.
    UpdateServer { machine: String },
    /// Update Server on every machine.
    UpdateAll,
    /// Restart the machine's server; its turns stop and continue after it.
    Restart { machine: String },
}

/// What Shared holds. Each read names exactly the value it returns — a read of one never
/// hands the caller the others (raw `shared.mcp_servers`, with its secrets, is never sent).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SharedCall {
    /// Shared's skills: each one's name, description and kept-off count.
    ListSkills,
    /// Shared's MCP servers, each as [`crate::mcp_servers::mcp_summary`] shows it — never
    /// command args, env or header values, or more than a URL's host.
    ListMcpServers,
    GetTitleGeneration,
    GetCleanupRules,
    /// A new shared skill: its folder under the app's shared skills, and its name.
    CreateSkill {
        name: String,
        description: String,
        body: String,
    },
    /// A shared skill from files (a folder's, base64'd like [`SkillFile`]).
    AddSkill {
        files: Vec<SkillFile>,
    },
    DeleteSkill {
        name: String,
    },
    /// Adds or replaces a shared MCP server; `replacing` renames an existing one. The app
    /// merges the edit over the shared server of the name
    /// ([`crate::mcp_servers::McpServerEdit::merged`]): an unchanged endpoint keeps the
    /// stored args, env and headers the edit leaves out.
    SaveMcpServer {
        replacing: Option<String>,
        edit: crate::mcp_servers::McpServerEdit,
    },
    DeleteMcpServer {
        name: String,
    },
    SetMcpServerEnabled {
        name: String,
        enabled: bool,
    },
    /// Shared's title generation, field by field; a field the patch leaves out keeps what
    /// Shared has.
    SetTitleGeneration(crate::title_generation::TitleGenerationPatch),
    SetCleanupRules(CleanupRules),
    /// A machine's own/Shared switch for a `SharedSection` name
    /// (`thread_titles`, `cleanup_rules`, `skills`, `mcp_servers`).
    UseShared {
        machine: String,
        section: String,
        on: bool,
    },
}

/// The account-sync and exit flows that span machines; `machine` names them as [`Peers`]
/// does (their labels).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SyncCall {
    /// Sync the account to `machine`, then push its login there.
    AddTarget {
        agent_id: AgentId,
        account: AccountId,
        machine: String,
        route_through_source: bool,
    },
    /// Stop syncing it to `machine`, and pull the synced login off it.
    RemoveTarget {
        agent_id: AgentId,
        account: AccountId,
        machine: String,
    },
    /// The target's route switch: its traffic through the source's exit.
    SetRoute {
        agent_id: AgentId,
        account: AccountId,
        machine: String,
        on: bool,
    },
    /// Sends the account's login to `machine` again (or every target when `None`).
    SyncNow {
        agent_id: AgentId,
        account: AccountId,
        machine: Option<String>,
    },
    /// The account's Network exit: the machine it goes out through, `None` for direct.
    SetExit {
        agent_id: AgentId,
        account: AccountId,
        exit: Option<String>,
    },
    /// Sharing's Revoke: `machine`'s synced logins are pulled and its exit here closes.
    RevokeMachine { machine: String },
}

/// Where a catalog call came from, for the card another machine's user would see and the
/// activity log.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolOrigin {
    /// The machine the asking thread's server runs on.
    pub machine: String,
    /// The asking thread on that machine; `None` for reads with no credential.
    pub thread_id: Option<ThreadId>,
    /// Its title.
    pub title: String,
    /// The agent running there.
    pub agent: String,
}

/// One change an agent made, for the Activity log. The private inverse the undo takes is
/// kept beside it, never in this shared shape.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    pub id: u64,
    pub at: SystemTime,
    /// The thread that made it (the asking thread, even for a change made on another
    /// machine).
    pub thread_id: ThreadId,
    pub thread_title: String,
    pub agent: String,
    /// The catalog tool that ran.
    pub tool: String,
    /// What it did, one line ("Deleted the skill \"review\"").
    pub summary: String,
    /// The user confirmed it in a card first.
    pub allowed: bool,
    /// Its undo still works: not undone, and the change had an inverse to keep.
    pub can_undo: bool,
    /// The machine it changed.
    pub machine: String,
}
