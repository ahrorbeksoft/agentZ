//! What connected apps may call (`server/connected_apps.rs`), decided here on every call,
//! whatever the account's Worker sent: a tool that isn't in [`TOOLS`] doesn't exist for them.
//! They're the tools agents have, by the same names, but for two kinds: what asks the user in
//! a card, and what belongs to a calling thread ([`INSIDE`]), as an app has none. The setup
//! catalog's tools go by their tiers (`tools/catalog.rs`): `Read` at both levels, `Runs` at
//! full access, and what asks never.
//!
//! The Worker keeps the tools' definitions as a file, so the list is there with every machine
//! asleep; they're made in [`definitions`], and a test there fails while the file is another.

#[cfg(test)]
mod definitions;

use projects::{ConnectedAppId, ProjectId};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{Arguments, Caller, Failure, Server, catalog, failure, invalid};
use crate::server::{ClientId, MAX_APP_WAIT};

/// How much the user let an app do. The Worker has the same ids in its own table
/// (`site/web/worker/apps_levels.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum AppLevel {
    /// Sees threads, changes and settings, and changes nothing.
    Read,
    /// Everything in [`TOOLS`].
    Full,
}

/// The app a call is from.
#[derive(Clone, Copy, Debug)]
pub(super) struct AppCaller {
    pub(super) id: ConnectedAppId,
    pub(super) level: AppLevel,
}

/// The tools an app may call, and how much it needs to be let do.
const TOOLS: [(&str, AppLevel); 26] = [
    ("agentz_agent_capabilities", AppLevel::Read),
    ("agentz_usage_limits", AppLevel::Read),
    ("agentz_project_list", AppLevel::Read),
    ("agentz_thread_list", AppLevel::Read),
    ("agentz_artifact_list", AppLevel::Read),
    ("agentz_thread_read", AppLevel::Read),
    ("agentz_thread_diff", AppLevel::Read),
    ("agentz_thread_wait", AppLevel::Read),
    ("agentz_workspace_list", AppLevel::Read),
    ("agentz_artifact_read", AppLevel::Read),
    ("agentz_thread_questions", AppLevel::Read),
    (catalog::SEARCH_TOOL, AppLevel::Read),
    (catalog::CALL_TOOL, AppLevel::Read),
    ("agentz_thread_launch", AppLevel::Full),
    ("agentz_thread_launch_many", AppLevel::Full),
    ("agentz_thread_send", AppLevel::Full),
    ("agentz_thread_interrupt", AppLevel::Full),
    ("agentz_thread_update", AppLevel::Full),
    ("agentz_thread_organize", AppLevel::Full),
    ("agentz_project_add", AppLevel::Full),
    ("agentz_command_run", AppLevel::Full),
    ("agentz_terminal_list", AppLevel::Full),
    ("agentz_terminal_start", AppLevel::Full),
    ("agentz_terminal_send", AppLevel::Full),
    ("agentz_terminal_read", AppLevel::Full),
    ("agentz_terminal_wait", AppLevel::Full),
];

/// Those that start or say something, which an app sending them twice mustn't do twice.
const ONCE: [&str; 3] = [
    "agentz_thread_launch",
    "agentz_thread_launch_many",
    "agentz_thread_send",
];

pub(in crate::server) const REQUEST_ID: &str = "clientRequestId";

/// The agents' tools that belong to a calling thread, and what an app does instead.
const INSIDE: [(&str, &str); 13] = [
    ("agentz_subthread_start", START_INSTEAD),
    ("agentz_subthread_start_many", START_INSTEAD),
    ("agentz_subthread_status", START_INSTEAD),
    ("agentz_subthread_cancel", START_INSTEAD),
    ("agentz_subthread_send", START_INSTEAD),
    ("agentz_workspace_status", ASK_INSTEAD),
    ("agentz_workspace_handoff", ASK_INSTEAD),
    ("agentz_workspace_sync", ASK_INSTEAD),
    ("agentz_workspace_bring_back", ASK_INSTEAD),
    (
        "agentz_background_wait",
        "Use agentz_thread_wait or agentz_terminal_wait.",
    ),
    (
        "agentz_secret_request",
        "Ask the thread that needs the secret to request it, and the user gives it in agentZ.",
    ),
    ("agentz_document_publish", ASK_INSTEAD),
    ("agentz_design_publish", ASK_INSTEAD),
];
const START_INSTEAD: &str =
    "Start a thread with agentz_thread_launch, then wait for it or read it.";
const ASK_INSTEAD: &str = "Ask a thread to do it with agentz_thread_send.";

/// How much a connected app needs to be let do for this call, or why no app gets it.
pub(in crate::server) fn level_needed(
    name: &str,
    arguments: &Map<String, Value>,
) -> Result<AppLevel, Failure> {
    if let Some((_, instead)) = INSIDE.iter().find(|(inside, _)| *inside == name) {
        return Err(failure(
            "capability_denied",
            format!("{name} belongs to an agent's own thread, and an app has none. {instead}"),
        ));
    }
    let Some((_, level)) = TOOLS.iter().find(|(tool, _)| *tool == name) else {
        return Err(invalid(format!(
            "There is no tool named {name} for connected apps. agentz_tool_search finds others, \
             run with agentz_tool_call."
        )));
    };
    match name {
        // Anything but looking at a question answers it.
        "agentz_thread_questions"
            if !matches!(
                arguments.get("action").and_then(Value::as_str),
                Some("list" | "read")
            ) =>
        {
            Ok(AppLevel::Full)
        }
        catalog::CALL_TOOL => Ok(catalog::app_level_needed(arguments)),
        _ => Ok(*level),
    }
}

/// Whether the call must bring a `clientRequestId`: sent twice, it would start or say twice.
pub(in crate::server) fn requires_request_id(name: &str) -> bool {
    ONCE.contains(&name)
}

impl Server {
    /// Runs a call an app may make ([`level_needed`]), answered to `client`.
    pub(in crate::server) fn run_app_tool(
        &mut self,
        client: ClientId,
        id: ConnectedAppId,
        level: AppLevel,
        name: String,
        arguments: Value,
    ) {
        let caller = Caller {
            project_id: None,
            thread_id: None,
            // An app's call never leaves the machine it came to, as one relayed here doesn't.
            relayed: true,
            named_project: false,
            from_cli: false,
            app: Some(AppCaller { id, level }),
        };
        self.call_tool_as(client, 0, caller, true, name, arguments);
    }

    /// The folder and project of an app's command or terminal, which names a folder or a
    /// thread, having none of its own.
    pub(super) fn app_folder(
        &self,
        caller: Caller,
        arguments: &Arguments,
    ) -> Result<(std::path::PathBuf, ProjectId), Failure> {
        let thread_id = arguments
            .thread_id("threadId")?
            .ok_or_else(|| invalid("Pass folder, or threadId for that thread's folder."))?;
        let thread_id = self.target(caller, Some(thread_id))?;
        let project_id = self
            .projects
            .thread(thread_id)
            .map(|thread| thread.project_id);
        self.projects
            .thread_folder(thread_id)
            .zip(project_id)
            .ok_or_else(|| failure("thread_not_found", "The thread was deleted."))
    }
}

/// Has a call that waits give up in time to be answered ([`MAX_APP_WAIT`]).
pub(in crate::server) fn cap_wait(name: &str, arguments: &mut Map<String, Value>) {
    if !matches!(
        name,
        "agentz_thread_wait" | "agentz_terminal_wait" | "agentz_command_run"
    ) {
        return;
    }
    let longest = MAX_APP_WAIT.as_millis() as f64;
    // What isn't a number is left for the tool to refuse.
    if arguments
        .get("timeoutMs")
        .is_none_or(|asked| asked.is_null() || asked.as_f64().is_some_and(|asked| asked > longest))
    {
        arguments.insert("timeoutMs".into(), json!(longest));
    }
}

#[cfg(test)]
mod tests {
    use agentz_protocol::mcp_servers::AGENTZ_TOOLS;

    use super::*;

    /// A new tool of the agents' has to be decided on: an app gets it, or hears what to use.
    #[test]
    fn every_tool_is_an_apps_or_stays_inside() {
        for (name, _) in AGENTZ_TOOLS {
            let inside = INSIDE.iter().any(|(inside, _)| *inside == name);
            let is_an_apps = TOOLS.iter().any(|(tool, _)| *tool == name);
            assert!(is_an_apps != inside, "{name}");
        }
    }
}
