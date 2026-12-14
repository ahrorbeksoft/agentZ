//! The catalog's agents: what Settings's Agents page does through `Request::*` — the
//! registry's install, update and uninstall, custom agents, and the sessions an agent
//! keeps to import as threads.

use serde_json::{Map, Value, json};

use agentz_protocol::agents::{
    AgentId, AgentSession, AgentSessions, CustomAgentChange, InstallState,
};
use agentz_protocol::{Request, Response};

use super::{
    CatalogAction, Failure, Server, Start, Tool, Undo, arg, bare, failure, invalid, request,
    request_then,
};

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
        "agentz_registry_refresh" => Some(registry_refresh()),
        "agentz_custom_agent_save" => Some(custom_agent_save(server, arguments)),
        "agentz_custom_agent_remove" => Some(custom_agent_remove(server, arguments)),
        "agentz_agent_sessions_list" => Some(agent_sessions_list(server, arguments)),
        "agentz_agent_sessions_import" => Some(agent_sessions_import(server, arguments)),
        _ => None,
    }
}

/// The registry or custom agent `agentId` names.
fn agent(server: &Server, arguments: &Map<String, Value>) -> Result<AgentId, Failure> {
    let agent_id = AgentId::new(arg::text(arguments, "agentId"));
    if server.registry.agent(&agent_id).is_some() || server.custom_agents.contains_key(&agent_id) {
        Ok(agent_id)
    } else {
        Err(invalid(format!("There's no agent {agent_id}.")))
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
                    "installed": matches!(server.registry.install_state(agent.id()), InstallState::Installed { .. }),
                    "updateAvailable": matches!(
                        server.registry.install_state(agent.id()),
                        InstallState::Installed { update_available: true, .. }
                    ),
                })
            })
            .collect();
        for (agent_id, custom) in &server.custom_agents {
            agents.push(json!({
                "agentId": agent_id.to_string(),
                "name": custom.name.to_string(),
                "custom": true,
                "command": custom.command.path.display().to_string(),
            }));
        }
        finish(server, Ok(json!({"agents": agents})));
    });
    Ok(bare(
        String::new(),
        Vec::new(),
        String::new(),
        start,
        Undo::None,
    ))
}

fn agent_install(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    if server.custom_agents.contains_key(&agent_id) {
        return Err(invalid(format!("{agent_id} is a custom agent already.")));
    }
    // An installed agent's install is an update — its undo can't be an uninstall.
    if matches!(
        server.registry.install_state(&agent_id),
        InstallState::Installed { .. }
    ) {
        return Err(invalid(format!(
            "{agent_id} is installed already; update it with agentz_agent_update."
        )));
    }
    let name = agent_id.to_string();
    let mut action = bare(
        format!("Install the agent {name}"),
        vec![
            format!(
                "{name}'s binary comes from its own source — npm, a release or a download — as its registry entry installs it."
            ),
            "Its first session can log you in with the account you pick.".to_string(),
        ],
        format!("agentz_agent_install:{name}"),
        // The install finishes in the background; the result says it started.
        request(Request::InstallAgent(agent_id), json!({"installing": name})),
        Undo::Call {
            name: "agentz_agent_uninstall",
            arguments: Map::from_iter([("agentId".to_string(), json!(name))]),
        },
    );
    action.undo_key = Some(format!("agent:{name}"));
    Ok(action)
}

fn agent_update(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    match server.registry.install_state(&agent_id) {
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
    let name = agent_id.to_string();
    Ok(bare(
        format!("Update the agent {name}"),
        Vec::new(),
        format!("agentz_agent_update:{name}"),
        // Installing an installed agent gets its newest version; it finishes in the
        // background, so the result says it started.
        request(Request::InstallAgent(agent_id), json!({"updating": name})),
        Undo::None,
    ))
}

fn agent_uninstall(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    if server.custom_agents.contains_key(&agent_id) {
        return Err(invalid(format!(
            "{agent_id} is a custom agent; remove it with agentz_custom_agent_remove."
        )));
    }
    if !matches!(
        server.registry.install_state(&agent_id),
        InstallState::Installed { .. }
    ) {
        return Err(invalid(format!("{agent_id} isn't installed.")));
    }
    let name = agent_id.to_string();
    let mut action = bare(
        format!("Uninstall the agent {name}"),
        vec![format!(
            "{name}'s binary leaves this machine; its accounts, sessions and threads stay and it can be installed again."
        )],
        format!("agentz_agent_uninstall:{name}"),
        request(
            Request::UninstallAgent(agent_id),
            json!({"uninstalled": name}),
        ),
        Undo::Call {
            name: "agentz_agent_install",
            arguments: Map::from_iter([("agentId".to_string(), json!(name))]),
        },
    );
    // Installing again supersedes this undo, and this supersedes an install's.
    action.undo_key = Some(format!("agent:{name}"));
    Ok(action)
}

fn registry_refresh() -> Result<CatalogAction, Failure> {
    Ok(bare(
        "Refresh the agents' registry".to_string(),
        Vec::new(),
        "agentz_registry_refresh".to_string(),
        request(
            Request::RefreshRegistry { if_stale: false },
            json!({"refreshed": true}),
        ),
        Undo::None,
    ))
}

fn custom_agent_save(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let name = arg::text(arguments, "name");
    let agent_id = arg::opt_text(arguments, "agentId").map(AgentId::new);
    // `command` is a string, `args`/`env` its parts; `reject_secrets` already refused
    // secret-looking env values.
    let command = agentz_protocol::agents::AgentCommand {
        path: arg::text(arguments, "command").into(),
        args: arguments
            .get("args")
            .and_then(Value::as_array)
            .map(|args| {
                args.iter()
                    .filter_map(|arg| arg.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default(),
        env: arguments
            .get("env")
            .and_then(Value::as_object)
            .map(|env| {
                env.iter()
                    .filter_map(|(key, value)| {
                        value.as_str().map(|value| (key.clone(), value.to_string()))
                    })
                    .collect()
            })
            .unwrap_or_default(),
        env_remove: Vec::new(),
    };
    let updating = agent_id
        .as_ref()
        .is_some_and(|agent_id| server.custom_agents.contains_key(agent_id));
    // A new custom agent's undo removes it, once its id is in the result. An update gets
    // none: the inverse would write the previous command — args, env — into the log.
    let undo = if updating {
        Undo::None
    } else {
        Undo::FromResult(Box::new(|result| {
            result
                .get("agentId")
                .and_then(Value::as_str)
                .map(|agent_id| {
                    (
                        "agentz_custom_agent_remove" as &'static str,
                        Map::from_iter([("agentId".to_string(), json!(agent_id))]),
                    )
                })
        }))
    };
    let undo_target = agent_id
        .as_ref()
        .map(|id| id.to_string())
        .unwrap_or_else(|| name.clone());
    let mut action = bare(
        format!("Save the custom agent {name}"),
        vec![if updating {
            format!("{name}'s command changes to {}", command.path.display())
        } else {
            format!("A custom agent {name} runs {}", command.path.display())
        }],
        format!("agentz_custom_agent_save:{undo_target}"),
        request_then(
            Request::SaveCustomAgent(CustomAgentChange {
                agent_id,
                name: name.clone(),
                command,
            }),
            move |server, result, finish| {
                finish(
                    server,
                    match result {
                        Ok(Response::CustomAgentSaved(agent_id)) => {
                            Ok(json!({"agentId": agent_id.to_string(), "saved": name}))
                        }
                        Ok(_) => Err(failure("orchestration_error", "unexpected response")),
                        Err(error) => Err(failure("orchestration_error", error.to_string())),
                    },
                );
            },
        ),
        undo,
    );
    action.undo_key = Some(format!("custom-agent:{undo_target}"));
    Ok(action)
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
    let mut action = bare(
        format!("Remove the custom agent {name}"),
        vec![format!(
            "Threads stop being able to start {name}; they can be given another agent."
        )],
        format!("agentz_custom_agent_remove:{agent_id}"),
        request(
            Request::RemoveCustomAgent(agent_id.clone()),
            json!({"removed": name}),
        ),
        // Restoring it would log the command it ran — args and env.
        Undo::None,
    );
    action.undo_key = Some(format!("custom-agent:{agent_id}"));
    Ok(action)
}

fn agent_sessions_list(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = arg::account(arguments, "account")?;
    Ok(bare(
        String::new(),
        Vec::new(),
        String::new(),
        request_then(
            Request::ListAgentSessions { agent_id, account },
            |server, result, finish| {
                finish(
                    server,
                    match result {
                        Ok(Response::AgentSessions(AgentSessions::Listed(sessions))) => Ok(json!({
                            "sessions": sessions
                                .iter()
                                .map(|session| json!({
                                    "sessionId": session.session_id,
                                    "title": session.title,
                                    "cwd": session.cwd,
                                    "updatedAt": session
                                        .updated_at
                                        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
                                        .map(|age| age.as_secs()),
                                    "projectId": session.project_id.map(|id| id.0),
                                }))
                                .collect::<Vec<_>>(),
                        })),
                        Ok(Response::AgentSessions(AgentSessions::Unsupported)) => Ok(json!({
                            "unsupported": true,
                        })),
                        Ok(Response::AgentSessions(AgentSessions::LoggedOut)) => Ok(json!({
                            "loggedOut": true,
                        })),
                        Ok(_) => Err(failure("orchestration_error", "unexpected response")),
                        Err(error) => Err(failure("orchestration_error", error.to_string())),
                    },
                );
            },
        ),
        Undo::None,
    ))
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
    let name = agent_id.to_string();
    let listed_name = name.clone();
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
                    .filter(|session| {
                        session_ids
                            .iter()
                            .any(|id| session.session_id.to_string() == *id)
                    })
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
        format!("agentz_agent_sessions_import:{name}"),
        start,
        // Deleting the threads it made is the user's own action.
        Undo::None,
    ))
}
