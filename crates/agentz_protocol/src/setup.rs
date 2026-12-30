//! What a server's setup catalog asks the app for ([`AppCall`]), and the log of the
//! changes agents made ([`Activity`]) — `design/agent-control-everything`.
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

mod wordings;

pub use wordings::{CATALOG_WORDINGS, CatalogWording, catalog_wording};

/// The catalog tools that ask in a card before they change anything
/// (`design/agent-control-everything`'s `Asks` tier), which the user may let change without
/// asking ([`crate::Request::SetAlwaysAllowedTools`]). A server test keeps it equal to the
/// catalog's.
pub const ASKING_TOOLS: [&str; 29] = [
    "agentz_agent_uninstall",
    "agentz_agent_custom_remove",
    "agentz_account_use_limit_reset",
    "agentz_account_log_out",
    "agentz_account_remove",
    "agentz_skill_delete",
    "agentz_mcp_server_delete",
    "agentz_account_sync",
    "agentz_account_sync_remove",
    "agentz_account_sync_route",
    "agentz_account_sync_now",
    "agentz_account_long_lived_login",
    "agentz_account_exit",
    "agentz_network_set",
    "agentz_device_revoke",
    "agentz_machine_revoke",
    "agentz_machine_add",
    "agentz_machine_edit",
    "agentz_machine_remove",
    "agentz_machine_keep_running",
    "agentz_machine_restart",
    "agentz_storage_clear",
    "agentz_workspace_remove",
    "agentz_thread_restore",
    "agentz_artifact_delete",
    "agentz_queue_remove",
    "agentz_skill_github_add",
    "agentz_instructions_set",
    "agentz_account_pause",
];

/// The `AppSettings` keys a catalog call may read and write, exactly the app's whitelist
/// — so the `agentz_settings_get`/`_set` schemas can name them. Never `machines` (SSH
/// targets) or `shared` (raw shared values, which [`SharedCall`] covers).
pub const APP_SETTING_KEYS: [&str; 33] = [
    "theme_mode",
    "light_theme",
    "dark_theme",
    "accent_color",
    "text_size",
    "reduce_motion",
    "sound_volume",
    "play_sound_when_finished",
    "play_sound_when_input_needed",
    "notify_when_unfocused",
    "notify_only_when_needed",
    "download_updates",
    "project_grouping",
    "last_combined_grouping",
    "project_grouping_overrides",
    "show_repository_owner",
    "scope",
    "use_modifier_to_send",
    "show_thinking",
    "working_group",
    "snooze_options",
    "keep_snoozed",
    "chats",
    "artifact_auto_open",
    "usage_window",
    "is_sidebar_hidden",
    "last_editor",
    "favorite_models",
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
    /// it).
    SetSetting { key: String, value: Value },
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

/// What the log calls the thread a connected app did something to. The app puts its title there
/// as it shows it: a title can be what the connected app typed, which is no business of a log.
pub const A_THREAD: &str = "a thread";

/// One change an agent or a connected app made, for the Activity log.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    pub id: u64,
    pub at: SystemTime,
    /// The thread that made it (the asking thread, even for a change made on another
    /// machine). For a connected app's, the thread it did it to, if it was one.
    #[serde(default)]
    pub thread_id: Option<ThreadId>,
    pub thread_title: String,
    pub agent: String,
    /// The connected app that did it, by the name it gave itself, in place of an agent.
    #[serde(default)]
    pub app: Option<String>,
    /// The catalog tool that ran.
    pub tool: String,
    /// What it did, one line ("Deleted the skill \"review\"").
    pub summary: String,
    /// The user confirmed it in a card first.
    pub allowed: bool,
    /// The machine it changed.
    pub machine: String,
    /// Where in Settings what it changed shows, for the link beside it.
    #[serde(default)]
    pub place: Option<SettingsPlace>,
}

/// Where in Settings a catalog change shows, so the agent's row and the Activity page link
/// to the setting it changed (`design/agent-control-everything` topic 14, without undo).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettingsPlace {
    General,
    Appearance,
    Notifications,
    Threads,
    Subthreads,
    ThreadTitles,
    Artifacts,
    Agents,
    /// One agent's page: its accounts, defaults and sync.
    Agent(AgentId),
    Skills,
    McpServers,
    Machines,
    Sharing,
    Storage,
}

impl SettingsPlace {
    /// Its name as Settings' navigation shows it, for the link and the agent's result. One
    /// agent's page goes by the agent's name, which `agent_name` looks up.
    pub fn label(&self, agent_name: impl FnOnce(&AgentId) -> String) -> String {
        let section = match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Notifications => "Notifications",
            Self::Threads => "Threads",
            Self::Subthreads => "Subthreads",
            Self::ThreadTitles => "Thread titles",
            Self::Artifacts => "Artifacts",
            Self::Agents => "Agents",
            Self::Agent(agent_id) => {
                return format!("Settings › Agents › {}", agent_name(agent_id));
            }
            Self::Skills => "Skills",
            Self::McpServers => "MCP Servers",
            Self::Machines => "Machines",
            Self::Sharing => "Sharing",
            Self::Storage => "Storage",
        };
        format!("Settings › {section}")
    }
}

/// Where in Settings the catalog tool `tool` changes something, called with `arguments`;
/// `None` for reads and for what has no page there (a thread's own state).
pub fn settings_place(
    tool: &str,
    arguments: &serde_json::Map<String, Value>,
) -> Option<SettingsPlace> {
    let text = |key: &str| arguments.get(key).and_then(Value::as_str);
    let agent = || text("agentId").map(|id| SettingsPlace::Agent(AgentId::new(id)));
    Some(match tool {
        "agentz_agent_install" | "agentz_agent_update" => agent()?,
        // A new custom agent has no id until it's saved.
        "agentz_agent_custom_save" => agent().unwrap_or(SettingsPlace::Agents),
        "agentz_agent_uninstall"
        | "agentz_agent_registry_refresh"
        | "agentz_agent_custom_remove" => SettingsPlace::Agents,
        "agentz_agent_sessions_import" => agent()?,
        "agentz_settings_use_shared" => match text("section") {
            Some("skills") => SettingsPlace::Skills,
            Some("mcp_servers") => SettingsPlace::McpServers,
            Some("thread_titles") => SettingsPlace::ThreadTitles,
            Some("cleanup_rules") => SettingsPlace::Storage,
            _ => return None,
        },
        tool if tool.starts_with("agentz_account_") && !tool.ends_with("_list") => agent()?,
        tool if tool.starts_with("agentz_skill_")
            && !tool.ends_with("_list")
            && tool != "agentz_skill_find" =>
        {
            SettingsPlace::Skills
        }
        tool if tool.starts_with("agentz_mcp_server_") && tool != "agentz_mcp_server_list" => {
            SettingsPlace::McpServers
        }
        "agentz_network_set"
        | "agentz_device_pair"
        | "agentz_device_revoke"
        | "agentz_machine_revoke" => SettingsPlace::Sharing,
        tool if tool.starts_with("agentz_machine_") && tool != "agentz_machine_list" => {
            SettingsPlace::Machines
        }
        "agentz_storage_cleanup_rules"
        | "agentz_storage_clean_up"
        | "agentz_storage_clean_build_output"
        | "agentz_storage_clear" => SettingsPlace::Storage,
        "agentz_thread_order" => SettingsPlace::Threads,
        "agentz_settings_title_generation" => SettingsPlace::ThreadTitles,
        "agentz_settings_terminal_shell" => SettingsPlace::General,
        "agentz_settings_set" => setting_key_place(text("key")?)?,
        _ => return None,
    })
}

/// The page a setting is on; `None` for one that no page has, as the sidebar being hidden.
fn setting_key_place(key: &str) -> Option<SettingsPlace> {
    Some(match key {
        "theme_mode" | "light_theme" | "dark_theme" | "accent_color" | "text_size"
        | "reduce_motion" => SettingsPlace::Appearance,
        "sound_volume"
        | "play_sound_when_finished"
        | "play_sound_when_input_needed"
        | "notify_when_unfocused"
        | "notify_only_when_needed" => SettingsPlace::Notifications,
        "native_subagents" | "subthread_limit" => SettingsPlace::Subthreads,
        "artifact_auto_open" | "design_settings" => SettingsPlace::Artifacts,
        "model_preferences" | "favorite_models" => SettingsPlace::Agents,
        "thread_order"
        | "show_thinking"
        | "working_group"
        | "snooze_options"
        | "keep_snoozed"
        | "chats"
        | "auto_archive"
        | "usage_window"
        | "use_modifier_to_send" => SettingsPlace::Threads,
        "download_updates"
        | "project_grouping"
        | "last_combined_grouping"
        | "project_grouping_overrides"
        | "show_repository_owner"
        | "terminal_shell"
        | "acp_v2"
        | "prompt_suggestions"
        | "continue_after_restarts" => SettingsPlace::General,
        "title_generation" => SettingsPlace::ThreadTitles,
        "cleanup_rules" => SettingsPlace::Storage,
        _ => return None,
    })
}
