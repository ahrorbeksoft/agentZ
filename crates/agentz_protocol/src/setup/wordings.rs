//! How each catalog tool's row reads ([`CATALOG_WORDINGS`]).

/// How one catalog tool's row reads, shared so every surface names the same action the same
/// way: "Installing Codex", "Installed Codex", "Deleted the skill review". The subject is the
/// first argument of `subject` that names a thing, never a secret-named field; without one, the
/// verb names the thing by itself, less a last word that leads up to the subject ("to").
#[derive(Clone, Debug)]
pub struct CatalogWording {
    /// The verb as an order, when the call failed ("Install").
    pub base: &'static str,
    /// The verb while it runs ("Installing").
    pub present: &'static str,
    /// The verb once it's done ("Installed").
    pub past: &'static str,
    /// The arguments naming what it acts on, in preference order (a name first, then an id).
    pub subject: &'static [&'static str],
    /// In place of the subject when the call names none, for a verb that doesn't say what it
    /// acts on.
    pub stand_in: Option<&'static str>,
}

macro_rules! worded {
    (@stand_in) => { None };
    (@stand_in $stand_in:literal) => { Some($stand_in) };
    ($(($name:literal, $base:literal, $present:literal, $past:literal, [$($subject:literal),*] $(, $stand_in:literal)?)),* $(,)?) => {
        &[$((
            $name,
            CatalogWording {
                base: $base,
                present: $present,
                past: $past,
                subject: &[$($subject),*],
                stand_in: worded!(@stand_in $($stand_in)?),
            },
        )),*]
    };
}

/// The wording of every catalog tool, by its name. A test in `agentz_server` holds this in
/// step with the catalog's definitions.
pub static CATALOG_WORDINGS: &[(&str, CatalogWording)] = worded![
    // Agents.
    (
        "agentz_agent_list",
        "List agents",
        "Listing agents",
        "Listed agents",
        []
    ),
    (
        "agentz_agent_install",
        "Install",
        "Installing",
        "Installed",
        ["agentId"],
        "an agent"
    ),
    (
        "agentz_agent_update",
        "Update",
        "Updating",
        "Updated",
        ["agentId"],
        "the agent"
    ),
    (
        "agentz_agent_uninstall",
        "Uninstall",
        "Uninstalling",
        "Uninstalled",
        ["agentId"],
        "the agent"
    ),
    (
        "agentz_agent_registry_refresh",
        "Refresh the registry",
        "Refreshing the registry",
        "Refreshed the registry",
        []
    ),
    (
        "agentz_agent_custom_save",
        "Save the custom agent",
        "Saving the custom agent",
        "Saved the custom agent",
        ["name", "agentId"]
    ),
    (
        "agentz_agent_custom_remove",
        "Remove the custom agent",
        "Removing the custom agent",
        "Removed the custom agent",
        ["agentId"]
    ),
    (
        "agentz_agent_sessions_list",
        "List sessions",
        "Listing sessions",
        "Listed sessions",
        ["agentId"]
    ),
    (
        "agentz_agent_sessions_import",
        "Import sessions",
        "Importing sessions",
        "Imported sessions",
        ["agentId"]
    ),
    // Accounts.
    (
        "agentz_account_list",
        "List accounts",
        "Listing accounts",
        "Listed accounts",
        []
    ),
    (
        "agentz_account_add",
        "Add an account",
        "Adding an account",
        "Added an account",
        ["agentId"]
    ),
    (
        "agentz_account_rename",
        "Rename the account to",
        "Renaming the account to",
        "Renamed the account to",
        ["name"]
    ),
    (
        "agentz_account_make_default",
        "Make the account default",
        "Making the account default",
        "Made the account default",
        []
    ),
    (
        "agentz_account_color",
        "Recolor the account",
        "Recoloring the account",
        "Recolored the account",
        []
    ),
    (
        "agentz_account_at_limit",
        "Change what happens at the account's limit",
        "Changing what happens at the account's limit",
        "Changed what happens at the account's limit",
        []
    ),
    (
        "agentz_account_copy_settings",
        "Copy the account's settings",
        "Copying the account's settings",
        "Copied the account's settings",
        []
    ),
    (
        "agentz_account_refresh_usage",
        "Refresh the usage",
        "Refreshing the usage",
        "Refreshed the usage",
        []
    ),
    (
        "agentz_account_use_limit_reset",
        "Use the limit reset",
        "Using the limit reset",
        "Used the limit reset",
        []
    ),
    (
        "agentz_account_log_out",
        "Log the account out",
        "Logging the account out",
        "Logged the account out",
        []
    ),
    (
        "agentz_account_remove",
        "Remove the account",
        "Removing the account",
        "Removed the account",
        []
    ),
    (
        "agentz_account_defaults",
        "Change the account's defaults",
        "Changing the account's defaults",
        "Changed the account's defaults",
        []
    ),
    (
        "agentz_account_models",
        "Change the account's models",
        "Changing the account's models",
        "Changed the account's models",
        []
    ),
    (
        "agentz_account_env",
        "Change the environment",
        "Changing the environment",
        "Changed the environment",
        []
    ),
    (
        "agentz_account_use_shared",
        "Switch the shared setting",
        "Switching the shared setting",
        "Switched the shared setting",
        ["section"]
    ),
    (
        "agentz_account_login",
        "Ask for a sign-in",
        "Asking for a sign-in",
        "Asked for a sign-in",
        ["agentId"]
    ),
    (
        "agentz_account_long_lived_login",
        "Ask for the long-lived login",
        "Asking for the long-lived login",
        "Asked for the long-lived login",
        ["agentId"]
    ),
    (
        "agentz_account_exit",
        "Change the account's exit",
        "Changing the account's exit",
        "Changed the account's exit",
        ["exit"]
    ),
    (
        "agentz_account_sync",
        "Sync the account",
        "Syncing the account",
        "Synced the account",
        ["machine"]
    ),
    (
        "agentz_account_sync_remove",
        "Stop syncing the account",
        "Stopping syncing the account",
        "Stopped syncing the account",
        ["machine"]
    ),
    (
        "agentz_account_sync_route",
        "Change the sync route",
        "Changing the sync route",
        "Changed the sync route",
        ["machine"]
    ),
    (
        "agentz_account_sync_now",
        "Sync the account now",
        "Syncing the account now",
        "Synced the account now",
        ["machine"]
    ),
    // Skills.
    (
        "agentz_skill_list",
        "List skills",
        "Listing skills",
        "Listed skills",
        []
    ),
    (
        "agentz_skill_create",
        "Create the skill",
        "Creating the skill",
        "Created the skill",
        ["name"]
    ),
    (
        "agentz_skill_add_folder",
        "Add the skill's files",
        "Adding the skill's files",
        "Added the skill's files",
        []
    ),
    (
        "agentz_skill_delete",
        "Delete the skill",
        "Deleting the skill",
        "Deleted the skill",
        ["name"]
    ),
    (
        "agentz_skill_keep_off",
        "Change the skill's keep-off",
        "Changing the skill's keep-off",
        "Changed the skill's keep-off",
        ["name"]
    ),
    // MCP servers.
    (
        "agentz_mcp_server_list",
        "List MCP servers",
        "Listing MCP servers",
        "Listed MCP servers",
        []
    ),
    (
        "agentz_mcp_server_save",
        "Save the MCP server",
        "Saving the MCP server",
        "Saved the MCP server",
        ["name"]
    ),
    (
        "agentz_mcp_server_enable",
        "Change the MCP server",
        "Changing the MCP server",
        "Changed the MCP server",
        ["name"]
    ),
    (
        "agentz_mcp_server_delete",
        "Delete the MCP server",
        "Deleting the MCP server",
        "Deleted the MCP server",
        ["name"]
    ),
    (
        "agentz_mcp_server_keep_off",
        "Change the MCP server's keep-off",
        "Changing the MCP server's keep-off",
        "Changed the MCP server's keep-off",
        ["name"]
    ),
    (
        "agentz_mcp_server_sign_in",
        "Ask to sign in to the MCP server",
        "Asking to sign in to the MCP server",
        "Asked to sign in to the MCP server",
        ["name"]
    ),
    (
        "agentz_settings_use_shared",
        "Switch Shared's section",
        "Switching Shared's section",
        "Switched Shared's section",
        ["section"]
    ),
    // Machines, devices and network.
    (
        "agentz_network_status",
        "Read the network status",
        "Reading the network status",
        "Read the network status",
        []
    ),
    (
        "agentz_network_set",
        "Change the Sharing switches",
        "Changing the Sharing switches",
        "Changed the Sharing switches",
        []
    ),
    (
        "agentz_device_pair",
        "Ask to pair a device",
        "Asking to pair a device",
        "Asked to pair a device",
        []
    ),
    (
        "agentz_thread_move",
        "Ask to move this thread",
        "Asking to move this thread",
        "Asked to move this thread",
        [],
        "this thread"
    ),
    (
        "agentz_device_revoke",
        "Revoke the device",
        "Revoking the device",
        "Revoked the device",
        []
    ),
    (
        "agentz_machine_list",
        "List machines",
        "Listing machines",
        "Listed machines",
        []
    ),
    (
        "agentz_machine_add",
        "Add the machine",
        "Adding the machine",
        "Added the machine",
        ["label", "target"]
    ),
    (
        "agentz_machine_edit",
        "Edit the machine",
        "Editing the machine",
        "Edited the machine",
        ["machine"]
    ),
    (
        "agentz_machine_remove",
        "Remove the machine",
        "Removing the machine",
        "Removed the machine",
        ["machine"]
    ),
    (
        "agentz_machine_retry",
        "Retry the machine",
        "Retrying the machine",
        "Retried the machine",
        ["machine"]
    ),
    (
        "agentz_machine_keep_running",
        "Change Keep running",
        "Changing Keep running",
        "Changed Keep running",
        ["machine"]
    ),
    (
        "agentz_machine_update_server",
        "Update the machine's server",
        "Updating the machine's server",
        "Updated the machine's server",
        ["machine"]
    ),
    (
        "agentz_machine_update_all",
        "Update every server",
        "Updating every server",
        "Updated every server",
        []
    ),
    (
        "agentz_machine_restart",
        "Restart the machine's server",
        "Restarting the machine's server",
        "Restarted the machine's server",
        ["machine"]
    ),
    (
        "agentz_machine_icon",
        "Change the machine's icon",
        "Changing the machine's icon",
        "Changed the machine's icon",
        ["machine"]
    ),
    (
        "agentz_machine_revoke",
        "Revoke the machine",
        "Revoking the machine",
        "Revoked the machine",
        ["machine"]
    ),
    // Storage.
    (
        "agentz_storage_status",
        "Read the storage status",
        "Reading the storage status",
        "Read the storage status",
        []
    ),
    (
        "agentz_storage_cleanup_rules",
        "Change the cleanup rules",
        "Changing the cleanup rules",
        "Changed the cleanup rules",
        []
    ),
    (
        "agentz_storage_clean_up",
        "Clean up now",
        "Cleaning up now",
        "Cleaned up",
        []
    ),
    (
        "agentz_storage_clean_build_output",
        "Clean the build output",
        "Cleaning the build output",
        "Cleaned the build output",
        ["path"]
    ),
    (
        "agentz_storage_clear",
        "Clear the stored data",
        "Clearing the stored data",
        "Cleared the stored data",
        []
    ),
    // Projects and workspaces.
    (
        "agentz_project_rename",
        "Rename the project to",
        "Renaming the project to",
        "Renamed the project to",
        ["name"]
    ),
    (
        "agentz_project_icon",
        "Change the project's icon",
        "Changing the project's icon",
        "Changed the project's icon",
        []
    ),
    (
        "agentz_workspace_remove",
        "Remove the workspace",
        "Removing the workspace",
        "Removed the workspace",
        []
    ),
    // Threads.
    (
        "agentz_thread_order",
        "Change the thread order",
        "Changing the thread order",
        "Changed the thread order",
        []
    ),
    (
        "agentz_thread_snooze",
        "Snooze the thread",
        "Snoozing the thread",
        "Snoozed the thread",
        []
    ),
    (
        "agentz_thread_wake",
        "Wake the thread",
        "Waking the thread",
        "Woke the thread",
        []
    ),
    (
        "agentz_thread_reorder",
        "Reorder the threads",
        "Reordering the threads",
        "Reordered the threads",
        []
    ),
    (
        "agentz_thread_regenerate_title",
        "Regenerate the title",
        "Regenerating the title",
        "Regenerated the title",
        []
    ),
    (
        "agentz_thread_fork",
        "Fork the thread",
        "Forking the thread",
        "Forked the thread",
        []
    ),
    (
        "agentz_thread_fork_subchat",
        "Fork a subchat",
        "Forking a subchat",
        "Forked a subchat",
        []
    ),
    (
        "agentz_thread_merge_back",
        "Merge the thread back",
        "Merging the thread back",
        "Merged the thread back",
        []
    ),
    (
        "agentz_thread_edit",
        "Edit the thread",
        "Editing the thread",
        "Edited the thread",
        []
    ),
    (
        "agentz_thread_switch_agent",
        "Switch the agent",
        "Switching the agent",
        "Switched the agent",
        ["agentId"]
    ),
    (
        "agentz_thread_config",
        "Change the thread's config",
        "Changing the thread's config",
        "Changed the thread's config",
        []
    ),
    (
        "agentz_thread_mode",
        "Change the mode",
        "Changing the mode",
        "Changed the mode",
        ["modeId"]
    ),
    (
        "agentz_thread_restore",
        "Revert the changes",
        "Reverting the changes",
        "Reverted the changes",
        []
    ),
    (
        "agentz_thread_undo_revert",
        "Undo the revert",
        "Undoing the revert",
        "Undid the revert",
        []
    ),
    (
        "agentz_thread_switch_branch",
        "Switch the branch to",
        "Switching the branch to",
        "Switched the branch to",
        ["branch"]
    ),
    (
        "agentz_thread_commit",
        "Commit the changes",
        "Committing the changes",
        "Committed the changes",
        []
    ),
    (
        "agentz_thread_continue_at_reset",
        "Continue at the reset",
        "Continuing at the reset",
        "Continued at the reset",
        []
    ),
    (
        "agentz_thread_retry",
        "Retry the turn",
        "Retrying the turn",
        "Retried the turn",
        []
    ),
    (
        "agentz_thread_retry_session",
        "Retry the session",
        "Retrying the session",
        "Retried the session",
        []
    ),
    (
        "agentz_thread_mark_unread",
        "Mark the thread unread",
        "Marking the thread unread",
        "Marked the thread unread",
        []
    ),
    (
        "agentz_thread_reload",
        "Reload the thread",
        "Reloading the thread",
        "Reloaded the thread",
        []
    ),
    (
        "agentz_thread_open_in_editor",
        "Open the thread's folder in",
        "Opening the thread's folder in",
        "Opened the thread's folder in",
        ["editor"]
    ),
    // Usage, artifacts and settings.
    (
        "agentz_usage_stats",
        "Read the usage",
        "Reading the usage",
        "Read the usage",
        []
    ),
    (
        "agentz_usage_model_price",
        "Set the price of",
        "Setting the price of",
        "Set the price of",
        ["model"]
    ),
    (
        "agentz_artifact_delete",
        "Delete the artifact",
        "Deleting the artifact",
        "Deleted the artifact",
        []
    ),
    (
        "agentz_settings_get",
        "Read the setting",
        "Reading the setting",
        "Read the setting",
        ["key"]
    ),
    (
        "agentz_settings_set",
        "Change the setting",
        "Changing the setting",
        "Changed the setting",
        ["key"]
    ),
    (
        "agentz_settings_terminal_shell",
        "Change the terminal shell",
        "Changing the terminal shell",
        "Changed the terminal shell",
        ["shell"]
    ),
    (
        "agentz_settings_title_generation",
        "Change title generation",
        "Changing title generation",
        "Changed title generation",
        []
    ),
    // Activity.
    (
        "agentz_activity_list",
        "List the activity",
        "Listing the activity",
        "Listed the activity",
        []
    ),
    // Work under way, projects and skills from elsewhere.
    (
        "agentz_message_search",
        "Search the messages for",
        "Searching the messages for",
        "Searched the messages for",
        ["query"]
    ),
    (
        "agentz_queue_list",
        "List the queued messages",
        "Listing the queued messages",
        "Listed the queued messages",
        []
    ),
    (
        "agentz_queue_send_now",
        "Send a queued message now",
        "Sending a queued message now",
        "Sent a queued message",
        []
    ),
    (
        "agentz_queue_remove",
        "Delete a queued message",
        "Deleting a queued message",
        "Deleted a queued message",
        []
    ),
    (
        "agentz_workspace_setup",
        "Make the workspace again",
        "Making the workspace again",
        "Made the workspace again",
        []
    ),
    (
        "agentz_terminal_restart",
        "Restart the terminal",
        "Restarting the terminal",
        "Restarted the terminal",
        []
    ),
    (
        "agentz_terminal_stop",
        "Stop the terminal",
        "Stopping the terminal",
        "Stopped the terminal",
        []
    ),
    (
        "agentz_local_server_list",
        "List local servers",
        "Listing local servers",
        "Listed local servers",
        []
    ),
    (
        "agentz_local_server_stop",
        "Stop the local server",
        "Stopping the local server",
        "Stopped the local server",
        []
    ),
    (
        "agentz_project_clone",
        "Clone",
        "Cloning",
        "Cloned",
        ["url"]
    ),
    (
        "agentz_project_skill_list",
        "List the project's skills",
        "Listing the project's skills",
        "Listed the project's skills",
        []
    ),
    (
        "agentz_project_skills_share",
        "Share the project's skills",
        "Sharing the project's skills",
        "Changed who gets the project's skills",
        []
    ),
    (
        "agentz_project_skill_keep_off",
        "Change the project's skill",
        "Changing the project's skill",
        "Changed the project's skill",
        ["name"]
    ),
    (
        "agentz_skill_find",
        "Find skills",
        "Finding skills",
        "Found skills",
        []
    ),
    (
        "agentz_skill_adopt",
        "Add the skill",
        "Adding the skill",
        "Added the skill",
        ["path"]
    ),
    (
        "agentz_skill_github_list",
        "List the skills in",
        "Listing the skills in",
        "Listed the skills in",
        ["repository"]
    ),
    (
        "agentz_skill_github_add",
        "Add skills from",
        "Adding skills from",
        "Added skills from",
        ["repository"]
    ),
    (
        "agentz_instructions_get",
        "Read the instructions",
        "Reading the instructions",
        "Read the instructions",
        []
    ),
    (
        "agentz_instructions_set",
        "Change the instructions",
        "Changing the instructions",
        "Changed the instructions",
        []
    ),
    (
        "agentz_account_pause",
        "Pause or turn on the account",
        "Changing the account",
        "Changed the account",
        []
    ),
];

/// [`CATALOG_WORDINGS`]'s entry for `name`, `None` for a tool that isn't the catalog's.
pub fn catalog_wording(name: &str) -> Option<&'static CatalogWording> {
    CATALOG_WORDINGS
        .iter()
        .find(|(tool, _)| *tool == name)
        .map(|(_, wording)| wording)
}
