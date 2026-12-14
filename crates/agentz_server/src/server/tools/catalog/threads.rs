//! The catalog's threads and spaces: the thread menu's actions through `Request::*` —
//! snooze, order, titles, forks, edits, agent and branch switches, checkpoints, retries —
//! and the Workspaces view's `SpaceRequest`s. Deleting threads, stopping them and answering
//! their permissions stay the user's own, by the policy.

use collections::HashMap;

use serde_json::{Map, Value, json};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::PromptPart;
use agentz_protocol::accounts::AccountChoice;
use agentz_protocol::agents::AgentId;
use agentz_protocol::diff::DiffScope;
use agentz_protocol::layout::{NavDirection, PaneId};
use agentz_protocol::setup::{AppCall, ThreadCall};
use agentz_protocol::spaces::{SpaceId, SpaceRequest, TabId};
use agentz_protocol::{ConnectionId, Request, Response};
use projects::{ThreadId, ThreadSection, order_key};

use super::{
    CatalogAction, Failure, Server, Tool, Undo, arg, bare, failure, invalid, request, request_then,
    via_app,
};

/// The threads tools' [`CatalogAction`], or `None` for another area's.
pub(super) fn action(
    server: &Server,
    tool: &Tool,
    arguments: &Map<String, Value>,
) -> Option<Result<CatalogAction, Failure>> {
    match tool.name {
        "agentz_thread_snooze" => Some(thread_snooze(server, arguments)),
        "agentz_thread_wake" => Some(thread_wake(server, arguments)),
        "agentz_thread_reorder" => Some(thread_reorder(server, arguments)),
        "agentz_thread_regenerate_title" => Some(thread_regenerate_title(server, arguments)),
        "agentz_thread_fork" => Some(thread_fork(server, arguments)),
        "agentz_thread_fork_subchat" => Some(thread_fork_subchat(server, arguments)),
        "agentz_thread_merge_back" => Some(thread_merge_back(server, arguments)),
        "agentz_thread_edit" => Some(thread_edit(server, arguments)),
        "agentz_thread_switch_agent" => Some(thread_switch_agent(server, arguments)),
        "agentz_thread_config" => Some(thread_config(server, arguments)),
        "agentz_thread_mode" => Some(thread_mode(server, arguments)),
        "agentz_thread_restore" => Some(thread_restore(server, arguments)),
        "agentz_thread_undo_revert" => Some(thread_undo_revert(server, arguments)),
        "agentz_thread_switch_branch" => Some(thread_switch_branch(server, arguments)),
        "agentz_thread_commit" => Some(thread_commit(server, arguments)),
        "agentz_thread_continue_at_reset" => Some(thread_continue_at_reset(server, arguments)),
        "agentz_thread_retry" => Some(thread_retry(server, arguments)),
        "agentz_thread_retry_session" => Some(thread_retry_session(server, arguments)),
        "agentz_thread_reload" => Some(thread_reload(server, arguments)),
        "agentz_thread_open_in_editor" => Some(thread_open_in_editor(server, arguments)),
        "agentz_thread_mark_unread" => Some(thread_mark_unread(server, arguments)),
        "agentz_space_rename" => Some(space_rename(server, arguments)),
        "agentz_space_move" => Some(space_move(server, arguments)),
        "agentz_space_rename_tab" => Some(space_rename_tab(server, arguments)),
        "agentz_space_move_tab" => Some(space_move_tab(server, arguments)),
        "agentz_space_move_pane" => Some(space_move_pane(server, arguments)),
        "agentz_space_swap" => Some(space_swap(server, arguments)),
        "agentz_space_resize" => Some(space_resize(server, arguments)),
        _ => None,
    }
}

/// `threadId`'s thread, which must exist.
fn thread(server: &Server, arguments: &Map<String, Value>) -> Result<ThreadId, Failure> {
    let thread_id = arg::thread(arguments, "threadId")?;
    if server.projects.thread(thread_id).is_none() {
        return Err(invalid(format!("There's no thread {}.", thread_id.0)));
    }
    Ok(thread_id)
}

/// A thread's name for the card and the log.
fn thread_title(server: &Server, thread_id: ThreadId) -> String {
    server
        .projects
        .thread(thread_id)
        .map(|thread| thread.title.clone())
        .unwrap_or_else(|| thread_id.0.to_string())
}

fn thread_snooze(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let title = thread_title(server, thread_id);
    let until_text = arg::text(arguments, "until");
    let until: jiff::Timestamp = until_text
        .parse()
        .map_err(|_| invalid("until must be RFC 3339, such as \"2026-03-01T09:00:00Z\"."))?;
    let until: std::time::SystemTime = until.into();
    if until <= std::time::SystemTime::now() {
        return Err(invalid("until is in the past."));
    }
    Ok(bare(
        format!("Snooze the thread \"{title}\" until {until_text}"),
        vec!["It leaves the list until then.".to_string()],
        format!("agentz_thread_snooze:{thread_id:?}"),
        request(
            Request::SnoozeThread { thread_id, until },
            json!({"snoozed": thread_id.0}),
        ),
        Undo::Call {
            name: "agentz_thread_wake",
            arguments: Map::from_iter([("threadId".to_string(), json!(thread_id.0))]),
        },
    ))
}

fn thread_wake(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let title = thread_title(server, thread_id);
    Ok(bare(
        format!("Wake the thread \"{title}\""),
        Vec::new(),
        format!("agentz_thread_wake:{thread_id:?}"),
        request(Request::WakeThread(thread_id), json!({"woke": thread_id.0})),
        Undo::None,
    ))
}

/// The thread's order key and creation time `order_key::compare` sorts by in `section`.
fn placement(
    thread: &projects::Thread,
    section: ThreadSection,
) -> (Option<&str>, Option<std::time::SystemTime>) {
    let created = thread.created_at.or(thread.last_activity_at);
    match section {
        ThreadSection::Pinned => (thread.pin_order_key.as_deref(), thread.pinned_at),
        ThreadSection::Active => (thread.active_order_key.as_deref(), created),
    }
}

fn thread_reorder(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let section = match arg::text(arguments, "section").as_str() {
        "pinned" => ThreadSection::Pinned,
        "active" => ThreadSection::Active,
        other => return Err(invalid(format!("section can't be {other}."))),
    };
    // threadIds is the order to end in; the order keys it takes are derived here, the same
    // way a drag's are.
    let ids: Vec<ThreadId> = arguments
        .get("threadIds")
        .and_then(Value::as_array)
        .map(|ids| ids.iter().filter_map(Value::as_u64).map(ThreadId).collect())
        .unwrap_or_default();
    if ids.is_empty() {
        return Err(invalid("threadIds can't be empty."));
    }
    for id in &ids {
        let Some(thread) = server.projects.thread(*id) else {
            return Err(invalid(format!("There's no thread {}.", id.0)));
        };
        let in_section = match section {
            ThreadSection::Pinned => thread.is_pinned(),
            ThreadSection::Active => !thread.is_pinned(),
        };
        if !thread.can_arrange() || thread.archived_at.is_some() || !in_section {
            return Err(invalid(format!(
                "Thread {} isn't among the {section:?} threads.",
                id.0
            )));
        }
    }
    // The section's threads as they order now.
    let keyless_first = section == ThreadSection::Active;
    let mut threads: Vec<&projects::Thread> = server
        .projects
        .threads()
        .iter()
        .filter(|thread| {
            thread.can_arrange()
                && thread.archived_at.is_none()
                && match section {
                    ThreadSection::Pinned => thread.is_pinned(),
                    ThreadSection::Active => !thread.is_pinned(),
                }
        })
        .collect();
    threads.sort_by(|a, b| {
        order_key::compare(placement(a, section), placement(b, section), keyless_first)
    });
    let mut order: Vec<ThreadId> = threads.iter().map(|thread| thread.id).collect();
    // Every key the section holds — the ones beside the moved thread keep plan_reorder from
    // colliding with them.
    let mut keys: HashMap<ThreadId, String> = threads
        .iter()
        .filter_map(|thread| {
            placement(thread, section)
                .0
                .map(|key| (thread.id, key.to_string()))
        })
        .collect();
    // Move each listed thread into its place, collecting the keys the moves need.
    let mut writes: HashMap<ThreadId, String> = HashMap::default();
    for (index, id) in ids.iter().copied().enumerate() {
        if order.get(index) == Some(&id) {
            continue;
        }
        order.retain(|other| *other != id);
        order.insert(index.min(order.len()), id);
        for (written, key) in order_key::plan_reorder(&order, &keys, id) {
            keys.insert(written, key.clone());
            writes.insert(written, key);
        }
    }
    let keys: Vec<(ThreadId, String)> = writes.into_iter().collect();
    Ok(bare(
        format!("Reorder {} {section:?} threads", ids.len()),
        Vec::new(),
        format!("agentz_thread_reorder:{section:?}"),
        request(
            Request::ReorderThreads { section, keys },
            json!({"reordered": true}),
        ),
        Undo::None,
    ))
}

fn thread_regenerate_title(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let title = thread_title(server, thread_id);
    Ok(bare(
        format!("Regenerate the thread \"{title}\"'s title"),
        vec![
            "Its title is made again from its conversation, even over one you gave it.".to_string(),
        ],
        format!("agentz_thread_regenerate_title:{thread_id:?}"),
        request(
            Request::RegenerateTitle(thread_id),
            json!({"regenerated": true}),
        ),
        Undo::None,
    ))
}

fn thread_fork(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let entry = arg::int(arguments, "entry") as usize;
    let title = thread_title(server, thread_id);
    Ok(bare(
        format!("Fork the thread \"{title}\" at {entry}"),
        vec![
            "A new thread gets the conversation up to there and goes on in the same folder."
                .to_string(),
        ],
        format!("agentz_thread_fork:{thread_id:?}:{entry}"),
        request_then(
            Request::ForkThread { thread_id, entry },
            move |server, result, finish| {
                finish(
                    server,
                    match result {
                        Ok(Response::ThreadCreated(fork)) => Ok(json!({"fork": fork.0})),
                        Ok(_) => Err(failure("orchestration_error", "unexpected response")),
                        Err(error) => Err(failure("orchestration_error", error.to_string())),
                    },
                );
            },
        ),
        Undo::None,
    ))
}

fn thread_fork_subchat(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let prompt = arg::opt_text(arguments, "prompt");
    let draft = arg::opt_text(arguments, "draft");
    let title = thread_title(server, thread_id);
    Ok(bare(
        format!("Fork the thread \"{title}\" into a subchat"),
        Vec::new(),
        format!("agentz_thread_fork_subchat:{thread_id:?}"),
        request_then(
            Request::ForkSubchat {
                thread_id,
                prompt,
                draft,
            },
            move |server, result, finish| {
                finish(
                    server,
                    match result {
                        Ok(Response::ThreadCreated(fork)) => Ok(json!({"subchat": fork.0})),
                        Ok(_) => Err(failure("orchestration_error", "unexpected response")),
                        Err(error) => Err(failure("orchestration_error", error.to_string())),
                    },
                );
            },
        ),
        Undo::None,
    ))
}

fn thread_merge_back(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let title = thread_title(server, thread_id);
    Ok(bare(
        format!("Merge the fork \"{title}\" back"),
        vec!["What happened in it since waits in the thread it was forked from.".to_string()],
        format!("agentz_thread_merge_back:{thread_id:?}"),
        request(Request::MergeBack(thread_id), json!({"merged": true})),
        Undo::None,
    ))
}

fn thread_edit(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let entry = arg::int(arguments, "entry") as usize;
    let prompt = arg::text(arguments, "prompt");
    let put_files_back = arg::boolean(arguments, "putFilesBack");
    let title = thread_title(server, thread_id);
    let mut action = bare(
        format!("Edit the thread \"{title}\"'s message {entry}"),
        vec![
            "The message is replaced and the conversation from there on goes again.".to_string(),
            if put_files_back {
                "The folder's files go back to what they were at the message — uncommitted changes go.".to_string()
            } else {
                String::new()
            },
        ]
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect(),
        format!("agentz_thread_edit:{thread_id:?}:{entry}"),
        request(
            Request::EditMessage {
                thread_id,
                entry,
                prompt: vec![PromptPart::Text(prompt)],
                put_files_back,
            },
            json!({"edited": true}),
        ),
        Undo::None,
    );
    // Putting files back discards uncommitted work — always confirmed.
    action.must_ask = put_files_back;
    Ok(action)
}

fn thread_switch_agent(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let agent_id = AgentId::new(arg::text(arguments, "agentId"));
    if server.registry.agent(&agent_id).is_none() && !server.custom_agents.contains_key(&agent_id) {
        return Err(invalid(format!("There's no agent {agent_id}.")));
    }
    let account = arg::account(arguments, "account")?;
    let title = thread_title(server, thread_id);
    Ok(bare(
        format!("Switch the thread \"{title}\" to {agent_id}"),
        vec![
            "The next message starts a session on it, bringing what that hasn't seen.".to_string(),
        ],
        format!("agentz_thread_switch_agent:{thread_id:?}:{agent_id}"),
        request(
            Request::SwitchAgent {
                thread_id,
                agent_id,
                account: AccountChoice::of(account),
                config_options: Vec::new(),
            },
            json!({"switched": true}),
        ),
        Undo::None,
    ))
}

/// Whether `option` — a select the agent advertised — lists `value` as a choice.
fn option_offers(option: &acp::SessionConfigOption, value: &str) -> bool {
    let acp::SessionConfigKind::Select(select) = &option.kind else {
        // A kind without listed choices takes what it takes.
        return true;
    };
    let value = acp::SessionConfigValueId::new(value);
    match &select.options {
        acp::SessionConfigSelectOptions::Ungrouped(choices) => {
            choices.iter().any(|choice| choice.value == value)
        }
        acp::SessionConfigSelectOptions::Grouped(groups) => groups
            .iter()
            .flat_map(|group| &group.options)
            .any(|choice| choice.value == value),
        _ => true,
    }
}

fn thread_config(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let config_id = arg::text(arguments, "configId");
    let value = arguments.get("value").cloned().unwrap_or(Value::Null);
    let value_text = value.as_str().unwrap_or_default().to_string();
    // Only a value the running agent itself lists goes — never an invented option.
    let options = server
        .threads
        .get(&thread_id)
        .map(|thread| &thread.state.config_options);
    match options {
        Some(options) if !options.is_empty() => {
            let option = options
                .iter()
                .find(|option| option.id.0.as_ref() == config_id)
                .ok_or_else(|| invalid(format!("The agent has no config option {config_id}.")))?;
            if !option_offers(option, &value_text) {
                return Err(invalid(format!("{config_id} can't be {value_text}.")));
            }
        }
        Some(_) => return Err(invalid("The agent hasn't listed config options yet.")),
        None => return Err(invalid("The thread's agent isn't running.")),
    }
    let title = thread_title(server, thread_id);
    Ok(bare(
        format!("Set the thread \"{title}\"'s {config_id}"),
        Vec::new(),
        format!("agentz_thread_config:{thread_id:?}:{config_id}"),
        request(
            Request::SetConfigOption {
                connection: ConnectionId::Thread(thread_id),
                config_id: acp::SessionConfigId::new(config_id.clone()),
                value: acp::SessionConfigOptionValue::value_id(value_text),
            },
            json!({"set": config_id}),
        ),
        Undo::None,
    ))
}

fn thread_mode(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let mode = arg::text(arguments, "modeId");
    // Only a mode the running agent itself offers goes.
    let Some(agent_thread) = server.threads.get(&thread_id) else {
        return Err(invalid("The thread's agent isn't running."));
    };
    let mode_id = acp::SessionModeId::new(mode.clone());
    let offered = agent_thread
        .state
        .modes
        .as_ref()
        .is_some_and(|modes| modes.available_modes.iter().any(|m| m.id == mode_id))
        || agent_thread.state.config_options.iter().any(|option| {
            option.category.as_ref() == Some(&acp::SessionConfigOptionCategory::Mode)
                && option_offers(option, &mode)
        });
    if !offered {
        return Err(invalid(format!("The agent offers no mode {mode}.")));
    }
    let title = thread_title(server, thread_id);
    Ok(bare(
        format!("Set the thread \"{title}\"'s mode to {mode}"),
        vec!["What the agent may do changes for its next message.".to_string()],
        format!("agentz_thread_mode:{thread_id:?}"),
        request(
            Request::SetMode {
                connection: ConnectionId::Thread(thread_id),
                mode_id,
            },
            json!({"mode": mode}),
        ),
        Undo::None,
    ))
}

/// `scope` as a `DiffScope`: "latest_turn" (default), "all", "turn" (`turn` gives which),
/// "working_tree", "branch", "against_base".
fn scope(arguments: &Map<String, Value>) -> Result<DiffScope, Failure> {
    match arg::text(arguments, "scope").as_str() {
        "" | "latest_turn" => Ok(DiffScope::LatestTurn),
        "all" => Ok(DiffScope::All),
        "turn" => Ok(DiffScope::Turn(arg::int(arguments, "turn") as u32)),
        "working_tree" => Ok(DiffScope::WorkingTree),
        "branch" => Ok(DiffScope::Branch),
        "against_base" => Ok(DiffScope::AgainstBase),
        other => Err(invalid(format!("scope can't be {other}."))),
    }
}

fn thread_restore(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let scope = scope(arguments)?;
    let title = thread_title(server, thread_id);
    let mut undo_args = Map::from_iter([
        ("threadId".to_string(), json!(thread_id.0)),
        (
            "scope".to_string(),
            arguments.get("scope").cloned().unwrap_or(Value::Null),
        ),
    ]);
    if let Some(turn) = arguments.get("turn") {
        undo_args.insert("turn".to_string(), turn.clone());
    }
    Ok(bare(
        format!("Restore the thread \"{title}\"'s checkpoint"),
        vec!["The folder's files go back to it; Undo Revert takes that back.".to_string()],
        format!("agentz_thread_restore:{thread_id:?}"),
        request(
            Request::RestoreCheckpoint { thread_id, scope },
            json!({"restored": true}),
        ),
        Undo::Call {
            name: "agentz_thread_undo_revert",
            arguments: undo_args,
        },
    ))
}

fn thread_undo_revert(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let scope = scope(arguments)?;
    let title = thread_title(server, thread_id);
    Ok(bare(
        format!("Undo the thread \"{title}\"'s last revert"),
        Vec::new(),
        format!("agentz_thread_undo_revert:{thread_id:?}"),
        request(
            Request::UndoRevert { thread_id, scope },
            json!({"reverted": true}),
        ),
        Undo::None,
    ))
}

fn thread_switch_branch(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let branch = arg::text(arguments, "branch");
    let create = arg::boolean(arguments, "create");
    let title = thread_title(server, thread_id);
    Ok(bare(
        format!("Switch the thread \"{title}\" to branch {branch}"),
        Vec::new(),
        format!("agentz_thread_switch_branch:{thread_id:?}:{branch}"),
        request(
            Request::SwitchBranch {
                thread_id,
                branch: branch.clone(),
                create,
            },
            json!({"branch": branch}),
        ),
        Undo::None,
    ))
}

fn thread_commit(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let message = arg::text(arguments, "message");
    let push = arg::boolean(arguments, "push");
    let title = thread_title(server, thread_id);
    let mut action = bare(
        format!("Commit the thread \"{title}\"'s changes"),
        vec![if push {
            "Everything changed is committed and the branch is pushed.".to_string()
        } else {
            "Everything changed, untracked files included, is committed.".to_string()
        }],
        format!("agentz_thread_commit:{thread_id:?}"),
        request_then(
            Request::GitCommit {
                thread_id,
                message,
                push,
            },
            move |server, result, finish| {
                finish(
                    server,
                    match result {
                        Ok(Response::GitCommitted { sha, pushed }) => {
                            Ok(json!({"sha": sha, "pushed": pushed}))
                        }
                        Ok(_) => Err(failure("orchestration_error", "unexpected response")),
                        Err(error) => Err(failure("orchestration_error", error.to_string())),
                    },
                );
            },
        ),
        Undo::None,
    );
    // Pushing sends the work out — always confirmed.
    action.must_ask = push;
    Ok(action)
}

fn thread_continue_at_reset(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let on = arguments
        .get("on")
        .map(|value| value.as_bool().unwrap_or(true))
        .unwrap_or(true);
    let title = thread_title(server, thread_id);
    Ok(bare(
        format!(
            "{} \"{title}\" when its limit resets",
            if on { "Continue" } else { "Stop continuing" }
        ),
        Vec::new(),
        format!("agentz_thread_continue_at_reset:{thread_id:?}"),
        request(
            Request::ContinueAtReset { thread_id, on },
            json!({"continuesAtReset": on}),
        ),
        Undo::Call {
            name: "agentz_thread_continue_at_reset",
            arguments: Map::from_iter([
                ("threadId".to_string(), json!(thread_id.0)),
                ("on".to_string(), json!(!on)),
            ]),
        },
    ))
}

fn thread_retry(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let title = thread_title(server, thread_id);
    Ok(bare(
        format!("Retry the thread \"{title}\"'s message"),
        Vec::new(),
        format!("agentz_thread_retry:{thread_id:?}"),
        request(
            Request::RetryMessage(ConnectionId::Thread(thread_id)),
            json!({"retried": true}),
        ),
        Undo::None,
    ))
}

fn thread_retry_session(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let title = thread_title(server, thread_id);
    Ok(bare(
        format!("Retry the thread \"{title}\"'s session"),
        vec!["Its session is asked to start again where it stopped.".to_string()],
        format!("agentz_thread_retry_session:{thread_id:?}"),
        request(
            Request::RetrySession(ConnectionId::Thread(thread_id)),
            json!({"retried": true}),
        ),
        Undo::None,
    ))
}

fn thread_reload(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let title = thread_title(server, thread_id);
    Ok(bare(
        format!("Reload the thread \"{title}\"'s session"),
        Vec::new(),
        format!("agentz_thread_reload:{thread_id:?}"),
        request(
            Request::Reload(ConnectionId::Thread(thread_id)),
            json!({"reloaded": true}),
        ),
        Undo::None,
    ))
}

fn thread_open_in_editor(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let editor = arg::text(arguments, "editor");
    let line = arg::opt_int(arguments, "line").map(|line| line as u32);
    let Some(folder) = server.projects.thread_folder(thread_id) else {
        return Err(invalid("The thread has no folder to open."));
    };
    Ok(bare(
        format!("Open the thread's folder in {editor}"),
        Vec::new(),
        format!("agentz_thread_open_in_editor:{thread_id:?}:{editor}"),
        request(
            Request::OpenInEditor {
                editor,
                path: folder,
                line,
            },
            json!({"opened": true}),
        ),
        Undo::None,
    ))
}

fn thread_mark_unread(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let thread_id = thread(server, arguments)?;
    let title = thread_title(server, thread_id);
    Ok(via_app(
        format!("Mark the thread \"{title}\" unread"),
        Vec::new(),
        format!("agentz_thread_mark_unread:{thread_id:?}"),
        AppCall::Threads(ThreadCall::MarkUnread { thread_id }),
        Some(thread_id),
    ))
}

/// `space`, `tab` or `pane` args' ids.
fn space_id(arguments: &Map<String, Value>) -> Result<SpaceId, Failure> {
    Ok(SpaceId(arg::int(arguments, "space")))
}

fn tab_id(arguments: &Map<String, Value>) -> Result<TabId, Failure> {
    Ok(TabId(arg::int(arguments, "tab")))
}

/// A space request's action.
fn space_action(summary: String, target: String, space_request: SpaceRequest) -> CatalogAction {
    bare(
        summary,
        Vec::new(),
        target,
        request(Request::Spaces(space_request), json!({"done": true})),
        Undo::None,
    )
}

fn space_rename(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let _ = server;
    let space = space_id(arguments)?;
    let name = arg::opt_text(arguments, "name");
    Ok(space_action(
        format!(
            "Rename the space to {}",
            name.as_deref().unwrap_or("its folder's name")
        ),
        format!("agentz_space_rename:{space:?}"),
        SpaceRequest::RenameSpace { space, name },
    ))
}

fn space_move(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let _ = server;
    let space = space_id(arguments)?;
    let index = arg::int(arguments, "index") as usize;
    Ok(space_action(
        format!("Move the space to {index}"),
        format!("agentz_space_move:{space:?}"),
        SpaceRequest::MoveSpace { space, index },
    ))
}

fn space_rename_tab(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let _ = server;
    let tab = tab_id(arguments)?;
    let name = arg::opt_text(arguments, "name");
    Ok(space_action(
        format!("Rename the tab to {}", name.as_deref().unwrap_or("its own")),
        format!("agentz_space_rename_tab:{tab:?}"),
        SpaceRequest::RenameTab { tab, name },
    ))
}

fn space_move_tab(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let _ = server;
    let tab = tab_id(arguments)?;
    let index = arg::int(arguments, "index") as usize;
    Ok(space_action(
        format!("Move the tab to {index}"),
        format!("agentz_space_move_tab:{tab:?}"),
        SpaceRequest::MoveTab { tab, index },
    ))
}

fn space_move_pane(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let _ = server;
    let pane = pane_id_key(arguments, "pane")?;
    let target = pane_id_key(arguments, "target")?;
    let edge = match arg::text(arguments, "edge").as_str() {
        "left" => NavDirection::Left,
        "right" => NavDirection::Right,
        "up" => NavDirection::Up,
        "down" => NavDirection::Down,
        other => return Err(invalid(format!("edge can't be {other}."))),
    };
    Ok(space_action(
        format!("Move the pane to the target's {edge:?}"),
        format!("agentz_space_move_pane:{pane:?}"),
        SpaceRequest::MovePane { pane, target, edge },
    ))
}

fn space_swap(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let _ = server;
    let a = pane_id_key(arguments, "pane")?;
    let b = pane_id_key(arguments, "other")?;
    Ok(space_action(
        "Swap two panes".to_string(),
        format!("agentz_space_swap:{a:?}:{b:?}"),
        SpaceRequest::SwapPanes(a, b),
    ))
}

/// `pane`, `other` or `target`'s pane id.
fn pane_id_key(arguments: &Map<String, Value>, key: &str) -> Result<PaneId, Failure> {
    Ok(PaneId(arg::int(arguments, key)))
}

fn space_resize(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let _ = server;
    let tab = tab_id(arguments)?;
    let path: Vec<bool> = arguments
        .get("path")
        .and_then(Value::as_array)
        .map(|path| {
            path.iter()
                .map(|part| part.as_bool().unwrap_or(false))
                .collect()
        })
        .unwrap_or_default();
    let ratio = arg::number(arguments, "ratio") as f32;
    if !(0.0..=1.0).contains(&ratio) {
        return Err(invalid("ratio is a share, 0 to 1."));
    }
    Ok(space_action(
        format!("Resize a split in the tab to {ratio}"),
        format!("agentz_space_resize:{tab:?}"),
        SpaceRequest::SetSplitRatio { tab, path, ratio },
    ))
}
