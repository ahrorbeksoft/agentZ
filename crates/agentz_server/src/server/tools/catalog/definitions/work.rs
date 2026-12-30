//! The definitions of the catalog's work under way (`catalog/work.rs`), projects
//! (`catalog/project_setup.rs`) and skills found elsewhere (`catalog/found_skills.rs`).

use serde_json::{Value, json};

use super::{Tier, Tool, account, agent_id, boolean, str_enum, text, thread_id, tool};

fn project_id() -> Value {
    json!({
        "type": "integer",
        "minimum": 0,
        "description": "The project's number, as agentz_project_list gives it.",
    })
}

fn message_id() -> Value {
    json!({
        "type": "integer",
        "minimum": 0,
        "description": "The queued message's number, as agentz_queue_list gives it.",
    })
}

pub(super) fn tools() -> Vec<Tool> {
    vec![
        tool(
            "agentz_message_search",
            Tier::Read,
            "Find messages by their words, in every project's threads, the latest first. Read around one with agentz_thread_read and its position.",
            json!({
                "query": text(),
                "project": project_id(),
                "limit": {"type": "integer", "minimum": 1, "maximum": 50},
            }),
            &["query"],
        ),
        tool(
            "agentz_queue_list",
            Tier::Read,
            "List the user's messages waiting in a thread until its agent is free, the next one first.",
            json!({"threadId": thread_id()}),
            &["threadId"],
        ),
        tool(
            "agentz_queue_send_now",
            Tier::Runs,
            "Send a queued message at once, stopping the agent's turn for it.",
            json!({"threadId": thread_id(), "messageId": message_id()}),
            &["threadId", "messageId"],
        ),
        tool(
            "agentz_queue_remove",
            Tier::Asks,
            "Delete a queued message, unsent.",
            json!({"threadId": thread_id(), "messageId": message_id()}),
            &["threadId", "messageId"],
        ),
        tool(
            "agentz_workspace_setup",
            Tier::Runs,
            "Go on with a thread whose new worktree or pasture couldn't be made: retry makes it again, use_local works in the project's folder instead.",
            json!({"threadId": thread_id(), "action": str_enum(&["retry", "use_local"])}),
            &["threadId", "action"],
        ),
        tool(
            "agentz_terminal_restart",
            Tier::Runs,
            "Restart one of the user's terminals: what runs in it ends, and its command starts again.",
            json!({"threadId": thread_id()}),
            &["threadId"],
        ),
        tool(
            "agentz_terminal_stop",
            Tier::Runs,
            "End one of the user's terminals and what runs in it. Its thread stays.",
            json!({"threadId": thread_id()}),
            &["threadId"],
        ),
        tool(
            "agentz_local_server_list",
            Tier::Read,
            "List the local servers threads started, such as dev servers: each one's port and the thread it's from.",
            json!({}),
            &[],
        ),
        tool(
            "agentz_local_server_stop",
            Tier::Runs,
            "Stop a local server a thread started, by its port.",
            json!({"port": {"type": "integer", "minimum": 1, "maximum": 65535}}),
            &["port"],
        ),
        tool(
            "agentz_project_clone",
            Tier::Runs,
            "Clone a repository into a new folder and add it as a project. git is never asked for a login. A big one goes on after the call gave up: agentz_project_list has it once it's done.",
            json!({
                "url": {"type": "string", "maxLength": 2048},
                "path": {"type": "string", "maxLength": 4096, "description": "The new folder, an absolute path or one starting with ~."},
            }),
            &["url", "path"],
        ),
        tool(
            "agentz_project_skill_list",
            Tier::Read,
            "List the skills a project keeps in its own checkout: which agents load each, whether it's kept off, and whether every agent gets them.",
            json!({"project": project_id()}),
            &["project"],
        ),
        tool(
            "agentz_project_skills_share",
            Tier::Runs,
            "Give every installed agent the skills a project keeps, or stop.",
            json!({"project": project_id(), "on": boolean()}),
            &["project", "on"],
        ),
        tool(
            "agentz_project_skill_keep_off",
            Tier::Runs,
            "Keep one of a project's own skills off in its threads, or use it again.",
            json!({"project": project_id(), "name": text(), "keptOff": boolean()}),
            &["project", "name", "keptOff"],
        ),
        tool(
            "agentz_skill_find",
            Tier::Read,
            "Find the skills and commands in the installed agents' own folders that agentZ could take over.",
            json!({}),
            &[],
        ),
        tool(
            "agentz_skill_adopt",
            Tier::Runs,
            "Make a skill or command agentz_skill_find found one of agentZ's, copied, for every account.",
            json!({"path": {"type": "string", "maxLength": 4096, "description": "Exactly as agentz_skill_find gives it."}}),
            &["path"],
        ),
        tool(
            "agentz_skill_github_list",
            Tier::Read,
            "List the skills in a GitHub repository, with the commit to add them at.",
            json!({"repository": {"type": "string", "maxLength": 512, "description": "owner/name, or a github.com link to it or a folder in it."}}),
            &["repository"],
        ),
        tool(
            "agentz_skill_github_add",
            Tier::Asks,
            "Add skills from a GitHub repository, for every account.",
            json!({
                "repository": {"type": "string", "maxLength": 512},
                "commit": {"type": "string", "maxLength": 64, "description": "From agentz_skill_github_list."},
                "paths": {"type": "array", "items": {"type": "string", "maxLength": 1024}, "minItems": 1, "maxItems": 100, "description": "The skills' paths, from agentz_skill_github_list."},
            }),
            &["repository", "commit", "paths"],
        ),
        tool(
            "agentz_instructions_get",
            Tier::Read,
            "Read the instructions every agent gets, from Settings › Instructions.",
            json!({}),
            &[],
        ),
        tool(
            "agentz_instructions_set",
            Tier::Asks,
            "Replace the instructions every agent gets. Read them first: what you leave out is gone.",
            json!({
                "text": {"type": "string", "maxLength": 100_000},
                "alsoAgentsOwn": {"type": "boolean", "description": "Whether each agent's own instructions file is read too. As it was when left out."},
            }),
            &["text"],
        ),
        tool(
            "agentz_account_pause",
            Tier::Asks,
            "Pause an account, or turn it on again. Paused, its usage isn't read and new threads don't use it; threads on it keep it.",
            json!({"agentId": agent_id(), "account": account(true), "paused": boolean()}),
            &["agentId", "account", "paused"],
        ),
    ]
}
