//! What one of the setup catalog's calls did, said from its arguments where its tool's own
//! words ([`agentz_protocol::setup::CATALOG_WORDINGS`]) don't tell: which thread, on or off,
//! one thing or the other. And how much one that looks something up found.

use agentz_protocol::agents::AgentId;
use projects::ThreadId;
use serde_json::Value;

use super::json_words::words_of_key;
use super::row_parts::{Subject, Verbs, counted};
use super::{text_in, thread_id_in};

pub(super) struct SetupWords {
    pub verbs: Verbs,
    pub subject: Option<Subject>,
    pub object: Option<(String, Subject)>,
}

fn said(base: &str, present: &str, past: &str, subject: Subject) -> SetupWords {
    SetupWords {
        verbs: Verbs {
            base: base.to_string(),
            present: present.to_string(),
            past: past.to_string(),
        },
        subject: Some(subject),
        object: None,
    }
}

impl SetupWords {
    /// With what follows the subject: "to `main`", "again".
    fn and(mut self, joint: &str, object: Subject) -> Self {
        self.object = Some((joint.to_string(), object));
        self
    }
}

/// `None` where the tool's own words say it all.
pub(super) fn setup_words(
    tool: &str,
    arguments: &Value,
    output: Option<&Value>,
    title_of: &dyn Fn(ThreadId) -> Option<String>,
    agent_name: &dyn Fn(&AgentId) -> Option<String>,
) -> Option<SetupWords> {
    let text = |key: &str| text_in(arguments.get(key));
    let is_on = |key: &str| arguments.get(key).and_then(Value::as_bool);
    // The thread it's about, by its title.
    let thread = || {
        thread_id_in(arguments.get("threadId"))
            .and_then(title_of)
            .map_or_else(|| Subject::plain("a thread"), Subject::title)
    };
    let terminal = || {
        thread_id_in(arguments.get("threadId"))
            .and_then(title_of)
            .map_or_else(|| Subject::plain("a terminal"), Subject::title)
    };
    let agent = |key: &str| {
        text(key).map(|id| {
            let name = agent_name(&AgentId::new(id.clone())).unwrap_or(id);
            Subject::title(name)
        })
    };
    // An account by its agent, as calls name it by number.
    let account = || {
        let agent = text("agentId")
            .map(|id| agent_name(&AgentId::new(id.clone())).unwrap_or(id))
            .unwrap_or_else(|| "an agent".to_string());
        Subject::plain(&format!("{agent}'s account"))
    };
    let named =
        |unnamed: &str| text("name").map_or_else(|| Subject::plain(unnamed), Subject::title);
    let again = Subject::plain("again");
    // What only the answer names: calls give a project, a device or an artifact by its id.
    let answered = |key: &str| output.and_then(|output| text_in(output.get(key)));
    let project =
        || answered("projectName").map_or_else(|| Subject::plain("the project"), Subject::title);
    let machine = || text("machine").map_or_else(|| Subject::plain("a machine"), Subject::title);

    Some(match tool.strip_prefix("agentz_")? {
        "thread_snooze" => {
            let said = said("Snooze", "Snoozing", "Snoozed", thread());
            match text("until").and_then(|until| when(&until)) {
                Some(until) => said.and("until", Subject::plain(&until)),
                None => said,
            }
        }
        "thread_wake" => said("Wake", "Waking", "Woke", thread()),
        "thread_regenerate_title" => said(
            "Make a new title for",
            "Making a new title for",
            "Made a new title for",
            thread(),
        ),
        "thread_fork" => said("Fork", "Forking", "Forked", thread()),
        "thread_fork_subchat" => said(
            "Open a subchat beside",
            "Opening a subchat beside",
            "Opened a subchat beside",
            thread(),
        ),
        "thread_merge_back" => said(
            "Bring back the answer of",
            "Bringing back the answer of",
            "Brought back the answer of",
            thread(),
        ),
        "thread_edit" => said(
            "Edit a message in",
            "Editing a message in",
            "Edited a message in",
            thread(),
        ),
        "thread_switch_agent" => {
            said("Switch", "Switching", "Switched", thread()).and("to", agent("agentId")?)
        }
        "thread_mode" => said("Switch", "Switching", "Switched", thread())
            .and("to", Subject::title(text("modeId")?)),
        "thread_switch_branch" => said("Switch", "Switching", "Switched", thread())
            .and("to", Subject::code(text("branch")?)),
        "thread_config" => {
            let option = words_of_key(&text("configId")?).to_lowercase();
            let said = said(
                &format!("Change the {option} of"),
                &format!("Changing the {option} of"),
                &format!("Changed the {option} of"),
                thread(),
            );
            match text("value") {
                Some(value) => said.and("to", Subject::title(value)),
                None => said,
            }
        }
        "thread_restore" => said(
            "Revert the changes of",
            "Reverting the changes of",
            "Reverted the changes of",
            thread(),
        ),
        "thread_undo_revert" => said(
            "Undo the revert in",
            "Undoing the revert in",
            "Undid the revert in",
            thread(),
        ),
        "thread_commit" => match is_on("push") {
            Some(true) => said(
                "Commit and push the changes of",
                "Committing and pushing the changes of",
                "Committed and pushed the changes of",
                thread(),
            ),
            _ => said(
                "Commit the changes of",
                "Committing the changes of",
                "Committed the changes of",
                thread(),
            ),
        },
        "thread_continue_at_reset" => match is_on("on") {
            Some(false) => said(
                "Leave to stop at the limit:",
                "Leaving to stop at the limit:",
                "Won't go on by itself:",
                thread(),
            ),
            _ => said(
                "Go on once the limit resets:",
                "Setting to go on once the limit resets:",
                "Goes on once the limit resets:",
                thread(),
            ),
        },
        "thread_retry" => said(
            "Retry the last turn of",
            "Retrying the last turn of",
            "Retried the last turn of",
            thread(),
        ),
        "thread_retry_session" | "thread_reload" => {
            said("Reload", "Reloading", "Reloaded", thread())
        }
        "thread_mark_unread" => {
            said("Mark", "Marking", "Marked", thread()).and("as", Subject::plain("unread"))
        }
        "thread_open_in_editor" => {
            said("Open", "Opening", "Opened", thread()).and("in", Subject::title(text("editor")?))
        }
        "thread_order" => {
            let order = match text("order")?.as_str() {
                "created" => "when they were made",
                _ => "their last activity",
            };
            said(
                "Sort the threads by",
                "Sorting the threads by",
                "Sorted the threads by",
                Subject::plain(order),
            )
        }
        "queue_list" => said(
            "List the messages waiting in",
            "Listing the messages waiting in",
            "Listed the messages waiting in",
            thread(),
        ),
        "queue_send_now" => said(
            "Send a waiting message now in",
            "Sending a waiting message now in",
            "Sent a waiting message now in",
            thread(),
        ),
        "queue_remove" => said(
            "Delete a waiting message in",
            "Deleting a waiting message in",
            "Deleted a waiting message in",
            thread(),
        ),
        "workspace_setup" => match text("action")?.as_str() {
            "use_local" => said("Move", "Moving", "Moved", thread())
                .and("to", Subject::plain("the project's folder")),
            _ => said(
                "Make the workspace of",
                "Making the workspace of",
                "Made the workspace of",
                thread(),
            )
            .and("", again),
        },
        "terminal_restart" => said("Restart", "Restarting", "Restarted", terminal()),
        "terminal_stop" => said("Stop", "Stopping", "Stopped", terminal()),
        "local_server_stop" => {
            let port = arguments.get("port").and_then(Value::as_u64)?;
            said(
                "Stop the server on",
                "Stopping the server on",
                "Stopped the server on",
                Subject::plain(&format!("port {port}")),
            )
        }
        "account_pause" => match is_on("paused")? {
            true => said("Pause", "Pausing", "Paused", account()),
            false => said("Turn on", "Turning on", "Turned on", account()).and("", again),
        },
        "account_make_default" => {
            said("Use", "Using", "Uses", account()).and("for", Subject::plain("new threads"))
        }
        "account_at_limit" => {
            let then = match text("atLimit")?.as_str() {
                "stop" => "stop at its limit",
                _ => "go on once its limit resets",
            };
            said("Set", "Setting", "Set", account()).and("to", Subject::plain(then))
        }
        "account_defaults" => {
            let option = words_of_key(&text("configId")?).to_lowercase();
            let said = said(
                &format!("Change the default {option} of"),
                &format!("Changing the default {option} of"),
                &format!("Changed the default {option} of"),
                account(),
            );
            match text("value") {
                Some(value) => said.and("to", Subject::title(value)),
                None => said,
            }
        }
        "account_color" => said("Recolor", "Recoloring", "Recolored", account()),
        "account_models" => said(
            "Change the models of",
            "Changing the models of",
            "Changed the models of",
            account(),
        ),
        "account_env" => said(
            "Change the environment of",
            "Changing the environment of",
            "Changed the environment of",
            account(),
        ),
        "account_refresh_usage" => said(
            "Refresh the usage of",
            "Refreshing the usage of",
            "Refreshed the usage of",
            match text("agentId") {
                Some(_) => account(),
                None => Subject::plain("every account"),
            },
        ),
        "account_use_limit_reset" => said(
            "Use a limit reset of",
            "Using a limit reset of",
            "Used a limit reset of",
            account(),
        ),
        "account_log_out" => said("Log out", "Logging out", "Logged out", account()),
        "account_remove" => said("Remove", "Removing", "Removed", account()),
        "skill_keep_off" | "project_skill_keep_off" => match is_on("keptOff")? {
            true => said(
                "Turn off the skill",
                "Turning off the skill",
                "Turned off the skill",
                named("a skill"),
            ),
            false => said(
                "Turn on the skill",
                "Turning on the skill",
                "Turned on the skill",
                named("a skill"),
            ),
        }
        .and(
            "for",
            match tool {
                "agentz_skill_keep_off" => account(),
                _ => project(),
            },
        ),
        "project_skills_share" => {
            let (base, present, past) = match is_on("on")? {
                true => ("Give", "Giving", "Gave"),
                false => ("Stop giving", "Stopping giving", "Stopped giving"),
            };
            said(base, present, past, Subject::plain("every agent")).and("the skills of", project())
        }
        "mcp_server_enable" | "mcp_server_keep_off" => {
            let turns_on = match tool {
                "agentz_mcp_server_enable" => is_on("enabled")?,
                _ => !is_on("keptOff")?,
            };
            let said = match turns_on {
                true => said(
                    "Turn on the MCP server",
                    "Turning on the MCP server",
                    "Turned on the MCP server",
                    named("a server"),
                ),
                false => said(
                    "Turn off the MCP server",
                    "Turning off the MCP server",
                    "Turned off the MCP server",
                    named("a server"),
                ),
            };
            match tool {
                "agentz_mcp_server_enable" => said,
                _ => said.and("for", account()),
            }
        }
        "machine_keep_running" => {
            let machine = machine();
            match is_on("on")? {
                true => said(
                    "Keep the server running on",
                    "Setting the server to keep running on",
                    "Keeps the server running on",
                    machine,
                ),
                false => said(
                    "Stop keeping the server running on",
                    "Stopping keeping the server running on",
                    "Stopped keeping the server running on",
                    machine,
                ),
            }
        }
        // Which one: a folder's name is its branch's.
        "workspace_remove" => {
            let path = text("path")?;
            let kind = match path.contains("/pastures/") {
                true => "pasture",
                false => "worktree",
            };
            // Kept, as it has work that would be lost.
            let past = match output.and_then(|output| output.get("removed")) {
                Some(Value::Bool(false)) => "Kept",
                _ => "Removed",
            };
            said(
                &format!("Remove the {kind}"),
                &format!("Removing the {kind}"),
                &format!("{past} the {kind}"),
                Subject::code(last_part(&path)),
            )
        }
        "artifact_delete" => said(
            "Delete the artifact",
            "Deleting the artifact",
            "Deleted the artifact",
            Subject::title(answered("title")?),
        ),
        "device_revoke" => said(
            "Remove the device",
            "Removing the device",
            "Removed the device",
            Subject::title(answered("name")?),
        ),
        "storage_clear" => said(
            "Clear",
            "Clearing",
            "Cleared",
            Subject::plain(match text("cache")?.as_str() {
                "node" => "the downloaded Node.js",
                "server_log" => "the server's log",
                _ => "the registry cache",
            }),
        ),
        "storage_clean_build_output" => said(
            "Clear the build output in",
            "Clearing the build output in",
            "Cleared the build output in",
            Subject::code(last_part(&text("path")?)),
        ),
        "project_icon" => said(
            "Change the icon of",
            "Changing the icon of",
            "Changed the icon of",
            project(),
        ),
        "project_skill_list" => said(
            "List the skills of",
            "Listing the skills of",
            "Listed the skills of",
            project(),
        ),
        "agent_sessions_list" => said(
            "List the sessions of",
            "Listing the sessions of",
            "Listed the sessions of",
            agent("agentId")?,
        ),
        "agent_sessions_import" => {
            let count = arguments
                .get("sessionIds")
                .and_then(Value::as_array)
                .map(Vec::len)?;
            let sessions = counted(count, "session", "sessions");
            said(
                &format!("Import {sessions} of"),
                &format!("Importing {sessions} of"),
                &format!("Imported {sessions} of"),
                agent("agentId")?,
            )
        }
        "account_rename" => said("Rename", "Renaming", "Renamed", account())
            .and("to", Subject::title(text("name")?)),
        "account_copy_settings" => said(
            "Copy settings into",
            "Copying settings into",
            "Copied settings into",
            account(),
        ),
        "account_sync" | "account_sync_now" => {
            said("Sync", "Syncing", "Synced", account()).and("to", machine())
        }
        "account_sync_remove" => said(
            "Stop syncing",
            "Stopping syncing",
            "Stopped syncing",
            account(),
        )
        .and("to", machine()),
        "account_exit" => match text("exit") {
            Some(exit) => said("Connect", "Connecting", "Connected", account())
                .and("through", Subject::title(exit)),
            None => said("Connect", "Connecting", "Connected", account())
                .and("", Subject::plain("directly")),
        },
        "thread_move" => said(
            "Ask to move this thread to",
            "Asking to move this thread to",
            "Asked to move this thread to",
            machine(),
        ),
        "settings_title_generation" => match is_on("enabled")? {
            true => said(
                "Turn on",
                "Turning on",
                "Turned on",
                Subject::plain("thread titles"),
            ),
            false => said(
                "Turn off",
                "Turning off",
                "Turned off",
                Subject::plain("thread titles"),
            ),
        },
        "network_set" => match is_on("httpsExit")? {
            true => said(
                "Turn on",
                "Turning on",
                "Turned on",
                Subject::plain("the HTTPS exit"),
            ),
            false => said(
                "Turn off",
                "Turning off",
                "Turned off",
                Subject::plain("the HTTPS exit"),
            ),
        },
        "settings_get" => said(
            "Read the setting",
            "Reading the setting",
            "Read the setting",
            Subject::title(words_of_key(&text("key")?)),
        ),
        "settings_set" => {
            let said = said(
                "Change the setting",
                "Changing the setting",
                "Changed the setting",
                Subject::title(words_of_key(&text("key")?)),
            );
            match value_words(arguments.get("value")) {
                Some(value) => said.and("to", Subject::title(value)),
                None => said,
            }
        }
        "skill_adopt" => said(
            "Add the skill",
            "Adding the skill",
            "Added the skill",
            Subject::title(last_part(&text("path")?)),
        ),
        "project_clone" => said(
            "Clone",
            "Cloning",
            "Cloned",
            Subject::title(last_part(text("url")?.trim_end_matches(".git"))),
        )
        .and("into", Subject::code(text("path")?)),
        _ => return None,
    })
}

/// The last part of a path or an address, which names what's there.
fn last_part(path: &str) -> String {
    let path = path.trim_end_matches(['/', '\\']);
    let path = path.strip_suffix("/SKILL.md").unwrap_or(path);
    path.rsplit(['/', '\\', ':'])
        .next()
        .filter(|last| !last.is_empty())
        .unwrap_or(path)
        .to_string()
}

/// A setting's new value, if it's short enough to say.
fn value_words(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Bool(true) => Some("on".to_string()),
        Value::Bool(false) => Some("off".to_string()),
        Value::Number(number) => Some(number.to_string()),
        Value::String(text) if text.chars().count() <= 40 => Some(text.clone()),
        _ => None,
    }
}

/// A time as a snoozed thread's card has it, in the user's time zone.
fn when(until: &str) -> Option<String> {
    let until: jiff::Timestamp = until.parse().ok()?;
    let until = until.to_zoned(jiff::tz::TimeZone::system());
    Some(until.strftime("%b %-d, %H:%M").to_string())
}

/// What a call that looked something up found: "3 matches", "No matches".
pub(super) fn found(output: &Value) -> Option<String> {
    // Why a worktree was kept.
    if let Some(reason) = text_in(output.get("needsForce")) {
        let reason = reason.trim_end_matches('.');
        let mut characters = reason.chars();
        let first = characters.next()?;
        return Some(first.to_lowercase().collect::<String>() + characters.as_str());
    }
    let nouns = [
        ("matches", "match", "matches"),
        ("messages", "message", "messages"),
        ("servers", "server", "servers"),
        ("skills", "skill", "skills"),
        ("found", "skill or command", "skills and commands"),
        ("sessions", "session", "sessions"),
        ("agents", "agent", "agents"),
        ("machines", "machine", "machines"),
        ("entries", "change", "changes"),
        ("activity", "change", "changes"),
    ];
    let (count, one, many) = nouns.iter().find_map(|(key, one, many)| {
        let items = output.get(key).and_then(Value::as_array)?;
        Some((items.len(), one, many))
    })?;
    Some(match count {
        0 => format!("No {many}"),
        count => counted(count, one, many),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::OwnTool;
    use super::super::row_parts::CallState;
    use super::*;

    fn say(tool: &str, arguments: Value, output: Value) -> String {
        let call = json!({"name": tool, "arguments": arguments});
        let titles = |id: ThreadId| (id == ThreadId(7)).then(|| "Fix the cart".to_string());
        let names = |id: &AgentId| (&*id.0 == "codex-acp").then(|| "Codex".to_string());
        let sentence =
            OwnTool::ToolCall.sentence(&call, Some(&output), CallState::Done, &titles, &names);
        let mut words = vec![sentence.verb];
        words.extend(sentence.subject.map(|subject| subject.text));
        if let Some((joint, object)) = sentence.object {
            words.extend([joint, object.text]);
        }
        words.retain(|word| !word.is_empty());
        words.join(" ")
    }

    /// Each says which: "Removed the workspace" left the user to guess.
    #[test]
    fn a_setup_call_names_what_it_was_about() {
        let worktree = json!({"path": "/Users/a/.agentz/worktrees/shop/cart-fix"});
        let account = |more: Value| {
            let mut arguments = json!({"agentId": "codex-acp", "account": 2});
            for (key, value) in more.as_object().expect("an object") {
                arguments[key] = value.clone();
            }
            arguments
        };
        for (tool, arguments, output, expected) in [
            (
                "agentz_workspace_remove",
                worktree.clone(),
                json!({"removed": true}),
                "Removed the worktree cart-fix",
            ),
            (
                "agentz_workspace_remove",
                worktree,
                json!({"removed": false, "needsForce": "It has uncommitted changes."}),
                "Kept the worktree cart-fix",
            ),
            (
                "agentz_workspace_remove",
                json!({"path": "/Users/a/.agentz/pastures/shop/tea/"}),
                json!({"removed": true}),
                "Removed the pasture tea",
            ),
            (
                "agentz_thread_snooze",
                json!({"threadId": 7}),
                json!({}),
                "Snoozed Fix the cart",
            ),
            (
                "agentz_thread_wake",
                json!({"threadId": 8}),
                json!({}),
                "Woke a thread",
            ),
            (
                "agentz_thread_switch_branch",
                json!({"threadId": 7, "branch": "main"}),
                json!({}),
                "Switched Fix the cart to main",
            ),
            (
                "agentz_thread_commit",
                json!({"threadId": 7, "message": "x", "push": true}),
                json!({}),
                "Committed and pushed the changes of Fix the cart",
            ),
            (
                "agentz_account_pause",
                account(json!({"paused": true})),
                json!({}),
                "Paused Codex's account",
            ),
            (
                "agentz_account_pause",
                account(json!({"paused": false})),
                json!({}),
                "Turned on Codex's account again",
            ),
            (
                "agentz_account_sync",
                account(json!({"machine": "devbox"})),
                json!({}),
                "Synced Codex's account to devbox",
            ),
            (
                "agentz_mcp_server_enable",
                json!({"name": "linear", "enabled": false}),
                json!({}),
                "Turned off the MCP server linear",
            ),
            (
                "agentz_artifact_delete",
                json!({"id": "a1"}),
                json!({"deleted": true, "title": "Plan"}),
                "Deleted the artifact Plan",
            ),
            (
                "agentz_artifact_delete",
                json!({"id": "a1"}),
                json!({}),
                "Deleted the artifact",
            ),
            (
                "agentz_project_skill_keep_off",
                json!({"project": 3, "name": "brew", "keptOff": true}),
                json!({"projectName": "tea"}),
                "Turned off the skill brew for tea",
            ),
            (
                "agentz_project_skills_share",
                json!({"project": 3, "on": true}),
                json!({"projectName": "tea"}),
                "Gave every agent the skills of tea",
            ),
            (
                "agentz_project_clone",
                json!({"url": "https://github.com/a/tea.git", "path": "~/tea"}),
                json!({}),
                "Cloned tea into ~/tea",
            ),
            (
                "agentz_settings_set",
                json!({"key": "keep_snoozed", "value": true}),
                json!({}),
                "Changed the setting Keep snoozed to on",
            ),
            (
                "agentz_storage_clear",
                json!({"cache": "server_log"}),
                json!({}),
                "Cleared the server's log",
            ),
            (
                "agentz_local_server_stop",
                json!({"port": 3000}),
                json!({}),
                "Stopped the server on port 3000",
            ),
        ] {
            assert_eq!(say(tool, arguments, output), expected);
        }
    }

    #[test]
    fn a_look_up_says_how_much_it_found() {
        for (output, expected) in [
            (json!({"matches": [1, 2, 3]}), Some("3 matches")),
            (json!({"matches": []}), Some("No matches")),
            (json!({"messages": [1]}), Some("1 message")),
            (json!({"removed": true}), None),
        ] {
            assert_eq!(found(&output).as_deref(), expected);
        }
    }
}
