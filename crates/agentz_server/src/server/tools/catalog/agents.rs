//! The catalog's agents: what Settings's Agents page does through `Request::*` — the
//! registry's install, update and uninstall, custom agents, and the sessions an agent
//! keeps to import as threads.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use agentz_protocol::agents::{
    AgentCommand, AgentId, AgentSession, AgentSessions, CustomAgentChange, InstallState,
};
use agentz_protocol::{Request, Response};

use super::super::pages::with_page;
use super::{
    CatalogAction, Failure, Server, Start, Tool, agent, answered, arg, bare, failure, invalid,
    request, shown_args,
};
use crate::server::custom_agents::DID_NOT_START;

/// The agents tools' [`CatalogAction`], or `None` for another area's.
pub(super) fn action(
    server: &Server,
    tool: &Tool,
    arguments: &Map<String, Value>,
) -> Option<Result<CatalogAction, Failure>> {
    match tool.name {
        "agentz_agent_list" => Some(agent_list()),
        "agentz_agent_install" => Some(agent_install(server, arguments)),
        "agentz_agent_update" => Some(agent_update(server, arguments)),
        "agentz_agent_uninstall" => Some(agent_uninstall(server, arguments)),
        "agentz_agent_registry_refresh" => Some(registry_refresh()),
        "agentz_agent_custom_save" => Some(custom_agent_save(server, arguments)),
        "agentz_agent_custom_remove" => Some(custom_agent_remove(server, arguments)),
        "agentz_agent_sessions_list" => Some(agent_sessions_list(server, arguments)),
        "agentz_agent_sessions_import" => Some(agent_sessions_import(server, arguments)),
        _ => None,
    }
}

fn agent_list() -> Result<CatalogAction, Failure> {
    let start: Start = Box::new(move |server, finish| {
        let mut agents: Vec<Value> = server
            .registry
            .agents()
            .iter()
            .map(|agent| {
                json!({
                    "agentId": agent.id().to_string(),
                    "name": agent.name().to_string(),
                    "description": agent.description().to_string(),
                    "installed": server.registry.install_state(agent.id()).is_installed(),
                    "updateAvailable": matches!(
                        server.registry.install_state(agent.id()),
                        InstallState::Installed { update_available: true, .. }
                    ),
                })
            })
            .collect();
        for (agent_id, custom) in &server.custom_agents {
            let env = custom_agent_env(server, agent_id, &custom.command);
            agents.push(json!({
                "agentId": agent_id.to_string(),
                "name": custom.name.to_string(),
                "custom": true,
                "command": custom.command.path.display().to_string(),
                "args": shown_args(custom.command.args.iter().map(String::as_str)),
                "env": env.keys().collect::<Vec<_>>(),
            }));
        }
        finish(server, Ok(json!({"agents": agents})));
    });
    Ok(bare(String::new(), Vec::new(), String::new(), start))
}

/// A custom agent's Environment: its settings', over what a hand-written `custom.json` gives
/// its command.
fn custom_agent_env(
    server: &Server,
    agent_id: &AgentId,
    command: &AgentCommand,
) -> BTreeMap<String, String> {
    let mut env: BTreeMap<String, String> = command.env.clone().into_iter().collect();
    env.extend(server.account_settings(agent_id, None).env);
    env
}

fn agent_install(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    if server.custom_agents.contains_key(&agent_id) {
        return Err(invalid(format!("{agent_id} is a custom agent already.")));
    }
    // An installed agent's install is an update.
    if server.registry.install_state(&agent_id).is_installed() {
        return Err(invalid(format!(
            "{agent_id} is installed already; update it with agentz_agent_update."
        )));
    }
    let name = server.agent_name(&agent_id);
    let target = format!("agentz_agent_install:{agent_id}");
    let result = json!({"installing": agent_id.to_string()});
    let action = bare(
        format!("Install {name}"),
        vec![
            format!(
                "{name}'s binary comes from its own source — npm, a release or a download — as its registry entry installs it."
            ),
            "Its first session can log you in with the account you pick.".to_string(),
        ],
        target,
        // The install finishes in the background; the result says it started.
        request(Request::InstallAgent(agent_id), result),
    );
    Ok(action)
}

fn agent_update(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    match server.registry.install_state(&agent_id) {
        state if state.is_installing() => {
            return Err(invalid(format!("{agent_id} is installing already.")));
        }
        InstallState::Installed { .. } => {}
        InstallState::NotInstalled => {
            return Err(invalid(format!(
                "{agent_id} isn't installed; install it with agentz_agent_install."
            )));
        }
        state => {
            return Err(invalid(format!(
                "{agent_id} can't be updated while it's {state:?}."
            )));
        }
    }
    let result = json!({"updating": agent_id.to_string()});
    Ok(bare(
        format!("Update {}", server.agent_name(&agent_id)),
        Vec::new(),
        format!("agentz_agent_update:{agent_id}"),
        // Installing an installed agent gets its newest version; it finishes in the
        // background, so the result says it started.
        request(Request::InstallAgent(agent_id), result),
    ))
}

fn agent_uninstall(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    if server.custom_agents.contains_key(&agent_id) {
        return Err(invalid(format!(
            "{agent_id} is a custom agent; remove it with agentz_agent_custom_remove."
        )));
    }
    let state = server.registry.install_state(&agent_id);
    // The registry leaves an agent alone whose files are being replaced.
    if state.is_installing() {
        return Err(invalid(format!(
            "{agent_id} can't be uninstalled while it's installing."
        )));
    }
    if !state.is_installed() {
        return Err(invalid(format!("{agent_id} isn't installed.")));
    }
    let name = server.agent_name(&agent_id);
    let target = format!("agentz_agent_uninstall:{agent_id}");
    let result = json!({"uninstalled": agent_id.to_string()});
    let action = bare(
        format!("Uninstall {name}"),
        vec![format!(
            "{name}'s binary leaves this machine; its accounts, sessions and threads stay and it can be installed again."
        )],
        target,
        request(Request::UninstallAgent(agent_id), result),
    );
    Ok(action)
}

fn registry_refresh() -> Result<CatalogAction, Failure> {
    Ok(bare(
        "Refresh the agents' registry".to_string(),
        Vec::new(),
        "agentz_agent_registry_refresh".to_string(),
        request(
            Request::RefreshRegistry { if_stale: false },
            json!({"refreshed": true}),
        ),
    ))
}

fn custom_agent_save(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let name = arg::text(arguments, "name");
    let agent_id = arg::opt_text(arguments, "agentId").map(AgentId::new);
    // One that's changed keeps what the call leaves out: its arguments and its Environment.
    let stored = agent_id
        .as_ref()
        .and_then(|agent_id| server.custom_agents.get(agent_id).zip(Some(agent_id)));
    let updating = stored.is_some();
    let stored_command = stored.map(|(custom, _)| &custom.command);
    let mut env = stored.map_or_else(BTreeMap::new, |(custom, agent_id)| {
        custom_agent_env(server, agent_id, &custom.command)
    });
    let given = arguments.get("env").and_then(Value::as_object);
    for (key, value) in given.into_iter().flatten() {
        if let Some(value) = value.as_str() {
            env.insert(key.clone(), value.to_string());
        }
    }
    let keeps_variables = env
        .keys()
        .any(|key| given.is_none_or(|given| !given.contains_key(key)));
    let command = AgentCommand {
        path: arg::text(arguments, "command").into(),
        args: match arguments.get("args").and_then(Value::as_array) {
            Some(args) => args
                .iter()
                .filter_map(|arg| arg.as_str().map(String::from))
                .collect(),
            None => stored_command.map_or_else(Vec::new, |command| command.args.clone()),
        },
        env: env.into_iter().collect(),
        env_remove: stored_command.map_or_else(Vec::new, |command| command.env_remove.clone()),
    };
    let target = agent_id
        .as_ref()
        .map(|id| id.to_string())
        .unwrap_or_else(|| name.clone());
    let action = bare(
        format!("Save the custom agent {name}"),
        vec![if updating {
            format!("{name}'s command changes to {}", command.path.display())
        } else {
            format!("A custom agent {name} runs {}", command.path.display())
        }],
        format!("agentz_agent_custom_save:{target}"),
        Box::new(move |server: &mut Server, finish| {
            let change = CustomAgentChange {
                agent_id,
                name: name.clone(),
                command,
            };
            server.check_and_keep_agent(change, move |server, saved| {
                finish(
                    server,
                    match saved {
                        Ok(agent_id) => Ok(json!({"agentId": agent_id.to_string(), "saved": name})),
                        Err(error) => Err(failure(
                            "orchestration_error",
                            save_error(&error, keeps_variables),
                        )),
                    },
                );
            });
        }),
    );
    Ok(action)
}

/// Why a custom agent wasn't saved. What one that didn't start said is told only if the call
/// gave all its variables: it may have printed the others, which the caller never gets.
fn save_error(error: &anyhow::Error, keeps_variables: bool) -> String {
    // The outermost message is agentZ's own.
    let reason = error.to_string();
    if keeps_variables && reason == DID_NOT_START {
        format!(
            "{reason}, so nothing was changed. What it printed is left out, as it may hold the \
             variables the agent already had. Check the command and its args, or ask the user \
             to save it in Settings › Agents, which shows them why."
        )
    } else {
        format!("{error:#}")
    }
}

fn custom_agent_remove(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = AgentId::new(arg::opt_text(arguments, "agentId").unwrap_or_default());
    let Some(custom) = server.custom_agents.get(&agent_id) else {
        return Err(invalid(format!("There's no custom agent {agent_id}.")));
    };
    let name = custom.name.to_string();
    let action = bare(
        format!("Remove the custom agent {name}"),
        vec![format!(
            "Threads stop being able to start {name}; they can be given another agent."
        )],
        format!("agentz_agent_custom_remove:{agent_id}"),
        request(
            Request::RemoveCustomAgent(agent_id.clone()),
            json!({"removed": name}),
        ),
        // Restoring it would log the command it ran — args and env.
    );
    Ok(action)
}

fn agent_sessions_list(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = arg::account(arguments, "account")?;
    let page = arg::page(arguments);
    let title_contains = arg::opt_text(arguments, "titleContains").map(|text| text.to_lowercase());
    Ok(bare(
        String::new(),
        Vec::new(),
        String::new(),
        answered(
            Request::ListAgentSessions { agent_id, account },
            move |_, response| match response {
                Response::AgentSessions(AgentSessions::Listed(mut sessions)) => {
                    if let Some(text) = &title_contains {
                        sessions.retain(|session| {
                            session
                                .title
                                .as_ref()
                                .is_some_and(|title| title.to_lowercase().contains(text))
                        });
                    }
                    sessions.sort_by_key(|session| std::cmp::Reverse(session.updated_at));
                    Some(with_page(
                        json!({}),
                        "sessions",
                        &sessions,
                        page,
                        session_row,
                    ))
                }
                Response::AgentSessions(AgentSessions::Unsupported) => {
                    Some(json!({"unsupported": true}))
                }
                Response::AgentSessions(AgentSessions::LoggedOut) => {
                    Some(json!({"loggedOut": true}))
                }
                _ => None,
            },
        ),
    ))
}

fn session_row(session: &AgentSession) -> Value {
    json!({
        "sessionId": session.session_id,
        "title": session.title,
        "cwd": session.cwd,
        "updatedAt": session
            .updated_at
            .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|age| age.as_secs()),
        "projectId": session.project_id.map(|id| id.0),
    })
}

fn agent_sessions_import(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = arg::account(arguments, "account")?;
    let session_ids: Vec<String> = arguments
        .get("sessionIds")
        .and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(|id| id.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    if session_ids.is_empty() {
        return Err(invalid("sessionIds can't be empty."));
    }
    let count = session_ids.len();
    let name = server.agent_name(&agent_id);
    let listed_name = name.clone();
    let target = format!("agentz_agent_sessions_import:{agent_id}");
    let archived = arg::boolean(arguments, "archived");
    // The sessions are listed again and matched by id: only what the agent itself says
    // it has is imported — no caller-invented session fields.
    let start: Start = Box::new(move |server, finish| {
        let list_agent_id = agent_id.clone();
        server.run_catalog_request(
            Request::ListAgentSessions { agent_id, account },
            move |server, listed| {
                let sessions = match listed {
                    Ok(Response::AgentSessions(AgentSessions::Listed(sessions))) => sessions,
                    Ok(Response::AgentSessions(AgentSessions::Unsupported)) => {
                        return finish(
                            server,
                            Err(failure(
                                "orchestration_error",
                                format!("{listed_name} doesn't list its sessions."),
                            )),
                        );
                    }
                    Ok(Response::AgentSessions(AgentSessions::LoggedOut)) => {
                        return finish(
                            server,
                            Err(failure(
                                "orchestration_error",
                                format!("{listed_name}'s account is logged out."),
                            )),
                        );
                    }
                    Ok(_) => {
                        return finish(
                            server,
                            Err(failure("orchestration_error", "unexpected response")),
                        );
                    }
                    Err(error) => {
                        return finish(
                            server,
                            Err(failure("orchestration_error", error.to_string())),
                        );
                    }
                };
                let chosen: Vec<AgentSession> = sessions
                    .into_iter()
                    .filter(|session| session_ids.contains(&session.session_id))
                    .collect();
                if chosen.is_empty() {
                    return finish(
                        server,
                        Err(invalid("None of those sessionIds listed; list them first.")),
                    );
                }
                server.run_catalog_request(
                    Request::ImportAgentSessions {
                        agent_id: list_agent_id,
                        account,
                        sessions: chosen,
                        archived,
                    },
                    move |server, result| {
                        finish(
                            server,
                            match result {
                                Ok(Response::ThreadsImported(thread_ids)) => Ok(json!({
                                    "imported": thread_ids.len(),
                                    "threads": thread_ids.iter().map(|id| id.0).collect::<Vec<_>>(),
                                })),
                                Ok(_) => Err(failure("orchestration_error", "unexpected response")),
                                Err(error) => {
                                    Err(failure("orchestration_error", error.to_string()))
                                }
                            },
                        );
                    },
                );
            },
        );
    });
    Ok(bare(
        format!("Import {count} {name} sessions"),
        vec![
            "A thread is added for each session, in the project its folder belongs to; sessions with a thread already, or no project, are left out.".to_string(),
        ],
        target,
        start,
        // Deleting the threads it made is the user's own action.
    ))
}
