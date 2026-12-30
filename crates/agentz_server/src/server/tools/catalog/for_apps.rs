//! What of the catalog a connected app gets: its tools go by their tiers, and what asks the user
//! in a card, goes on to another machine or speaks as the user isn't an app's
//! (`tools/connected_apps.rs`).

use agentz_protocol::setup::A_THREAD;
use projects::{Thread, ThreadId};
use serde_json::{Map, Value};

use super::CALL_TOOL;
use super::definitions::{self, Tier, Tool};
use crate::server::names_thread;
use crate::server::tools::{AppCaller, AppLevel, Failure, failure, invalid};

/// The catalog's tools only the open agentZ app can do, which apps' calls don't reach: it's
/// the app that goes on to other machines. Others do on some of their arguments, and are
/// refused as their action turns out to be one ([`super::CatalogAction::via_app`]).
const OPEN_APPS_TOOLS: [&str; 6] = [
    "agentz_machine_list",
    "agentz_machine_retry",
    "agentz_machine_update_server",
    "agentz_machine_update_all",
    "agentz_settings_use_shared",
    "agentz_thread_mark_unread",
];

/// They say something in the user's own name, which an app never does: another message in place
/// of theirs, and "Continue." once a limit resets.
const AS_THE_USER: [&str; 2] = ["agentz_thread_edit", "agentz_thread_continue_at_reset"];

/// How much a connected app needs to be let do for this [`CALL_TOOL`] call. One that names no
/// tool is let through, to hear so.
pub(in crate::server::tools) fn app_level_needed(arguments: &Map<String, Value>) -> AppLevel {
    let tool = arguments
        .get("name")
        .and_then(Value::as_str)
        .and_then(|name| definitions::tool_named(name.trim()));
    match tool {
        Some(tool) if tool.tier != Tier::Read => AppLevel::Full,
        _ => AppLevel::Read,
    }
}

/// Whether an app of this level can run the tool, for the search.
pub(super) fn is_for_app(tool: &Tool, level: AppLevel) -> bool {
    !OPEN_APPS_TOOLS.contains(&tool.name)
        && !AS_THE_USER.contains(&tool.name)
        && match tool.tier {
            Tier::Read => true,
            Tier::Runs => level >= AppLevel::Full,
            Tier::Asks | Tier::Card => false,
        }
}

/// Why a connected app doesn't get this tool, whatever its arguments, or the one it names
/// another machine with.
pub(super) fn refuse_app(
    app: AppCaller,
    tool: &Tool,
    arguments: &Map<String, Value>,
) -> Result<(), Failure> {
    if arguments.contains_key("machine") {
        return Err(invalid(format!(
            "Pass machine to {CALL_TOOL}, beside name and arguments."
        )));
    }
    match tool.tier {
        Tier::Asks | Tier::Card => return Err(asks_in_a_card(tool.name)),
        Tier::Runs if app.level < AppLevel::Full => {
            return Err(failure(
                "capability_denied",
                format!("{} takes Full access.", tool.name),
            ));
        }
        Tier::Runs | Tier::Read => {}
    }
    if OPEN_APPS_TOOLS.contains(&tool.name) {
        return Err(only_the_open_app(tool.name));
    }
    if AS_THE_USER.contains(&tool.name) {
        return Err(failure(
            "capability_denied",
            "That speaks as the user. Say it with agentz_thread_send.",
        ));
    }
    // Its first message would be the user's, and passes what holds an app back.
    if tool.name == "agentz_thread_fork_subchat"
        && ["prompt", "draft"]
            .iter()
            .any(|words| arguments.contains_key(*words))
    {
        return Err(invalid(
            "Make it without prompt or draft, then send its first message with agentz_thread_send.",
        ));
    }
    Ok(())
}

pub(super) fn asks_in_a_card(what: &str) -> Failure {
    failure(
        "capability_denied",
        format!(
            "{what} asks the user in a card, and that takes a thread. Start one, or ask the \
             thread, and have its agent do it."
        ),
    )
}

pub(super) fn only_the_open_app(name: &str) -> Failure {
    failure(
        "capability_denied",
        format!("{name} is done by the open agentZ app, which connected apps don't reach."),
    )
}

/// Leaves the thread's title out of what the log says an app did, which it may have typed, and
/// answers the thread, which the log names by its id.
pub(super) fn without_title(
    threads: &[Thread],
    arguments: &Map<String, Value>,
    summary: &mut String,
) -> Option<ThreadId> {
    let thread = threads
        .iter()
        .find(|thread| names_thread(arguments, thread.id))?;
    for kind in ["thread", "fork"] {
        *summary = summary.replace(&format!("the {kind} \"{}\"", thread.title), A_THREAD);
    }
    *summary = summary.replace(&format!("\"{}\"", thread.title), A_THREAD);
    Some(thread.id)
}
