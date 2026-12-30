//! The catalog's skills and MCP servers: what Settings's Skills and MCP Servers pages do
//! through `Request::*` — on this machine, or Shared's through the app when `scope` or
//! `machine` says `"shared"`.

use serde_json::{Map, Value, json};

use agentz_protocol::accounts::{AccountId, AgentAccount};
use agentz_protocol::agents::AgentId;
use agentz_protocol::mcp_servers::{McpServer, McpServerEdit, McpTransportEdit, mcp_summary};
use agentz_protocol::setup::{AppCall, SharedCall};
use agentz_protocol::skills::SkillFile;
use agentz_protocol::{Request, Response};

use super::accounts::account_label;
use super::{
    CatalogAction, Failure, Server, Start, Tool, agent, answered, arg, bare, failure, invalid,
    request, via_app,
};

/// The skills and MCP tools' [`CatalogAction`], or `None` for another area's.
pub(super) fn action(
    server: &Server,
    tool: &Tool,
    arguments: &Map<String, Value>,
) -> Option<Result<CatalogAction, Failure>> {
    match tool.name {
        "agentz_skill_list" => Some(skill_list(arguments)),
        "agentz_skill_create" => Some(skill_create(server, arguments)),
        "agentz_skill_add_folder" => Some(skill_add_folder(server, arguments)),
        "agentz_skill_delete" => Some(skill_delete(server, arguments)),
        "agentz_skill_keep_off" => Some(skill_keep_off(server, arguments)),
        "agentz_mcp_server_list" => Some(mcp_server_list(arguments)),
        "agentz_mcp_server_save" => Some(mcp_server_save(server, arguments)),
        "agentz_mcp_server_enable" => Some(mcp_server_enable(server, arguments)),
        "agentz_mcp_server_delete" => Some(mcp_server_delete(server, arguments)),
        "agentz_mcp_server_keep_off" => Some(mcp_server_keep_off(server, arguments)),
        "agentz_settings_use_shared" => Some(shared_use(arguments)),
        _ => None,
    }
}

/// `scope`, or `machine` `"shared"`, making the action Shared's, which the app does.
fn shared(arguments: &Map<String, Value>) -> bool {
    arg::text(arguments, "scope") == "shared" || arg::text(arguments, "machine") == "shared"
}

/// A Shared call's action: the app holds Shared's values.
fn shared_call(
    summary: String,
    lines: Vec<String>,
    target: String,
    call: SharedCall,
) -> CatalogAction {
    via_app(summary, lines, target, AppCall::Shared(call))
}

fn skill(name: &str, server: &Server) -> bool {
    server.skills.iter().any(|skill| skill.name == name)
}

fn skill_list(arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    if shared(arguments) {
        return Ok(shared_call(
            String::new(),
            Vec::new(),
            String::new(),
            SharedCall::ListSkills,
        ));
    }
    let start: Start = Box::new(move |server, finish| {
        let skills: Vec<Value> = server
            .skills
            .iter()
            .map(|skill| {
                json!({
                    "name": skill.name,
                    "description": skill.description,
                    "keptOff": skill
                        .kept_off
                        .iter()
                        .map(|kept| json!({
                            "agentId": kept.agent_id.to_string(),
                            "account": kept.account.map(|account| account.0),
                        }))
                        .collect::<Vec<_>>(),
                })
            })
            .collect();
        finish(server, Ok(json!({"skills": skills})));
    });
    Ok(bare(String::new(), Vec::new(), String::new(), start))
}

fn skill_create(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let name = arg::text(arguments, "name");
    let description = arg::text(arguments, "description");
    let body = arg::text(arguments, "body");
    if shared(arguments) {
        let action = shared_call(
            format!("Create Shared's skill {name}"),
            vec!["Every machine that follows Shared gets it.".to_string()],
            format!("agentz_skill_create:shared:{name}"),
            SharedCall::CreateSkill {
                name,
                description,
                body,
            },
        );
        return Ok(action);
    }
    if skill(&name, server) {
        return Err(invalid(format!("A skill {name} already exists.")));
    }
    let action = bare(
        format!("Create the skill {name}"),
        Vec::new(),
        format!("agentz_skill_create:{name}"),
        request(
            Request::CreateSkill {
                name: name.clone(),
                description,
                body,
            },
            json!({"status": "created", "created": name}),
        ),
    );
    Ok(action)
}

fn skill_add_folder(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let files_value = arguments
        .get("files")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    let files: Vec<SkillFile> =
        serde_json::from_value(files_value).map_err(|error| invalid(format!("files: {error}")))?;
    if files.is_empty() {
        return Err(invalid("files can't be empty."));
    }
    if shared(arguments) {
        return Ok(shared_call(
            "Add a skill to Shared from a folder".to_string(),
            vec!["Every machine that follows Shared gets it.".to_string()],
            "agentz_skill_add_folder:shared".to_string(),
            SharedCall::AddSkill { files },
        ));
    }
    // The skill's name comes out of its SKILL.md when the request lands; the skill it made
    // is the one that wasn't there before.
    let before: Vec<String> = server
        .skills
        .iter()
        .map(|skill| skill.name.clone())
        .collect();
    Ok(bare(
        "Add a skill from a folder".to_string(),
        vec![
            "The folder's copy becomes one of agentZ's skills, named as its SKILL.md says, loaded by every account.".to_string(),
        ],
        "agentz_skill_add_folder".to_string(),
        answered(Request::AddSkill(files), move |server, response| {
            matches!(response, Response::Ok).then(|| {
                json!({
                    "added": server
                        .skills
                        .iter()
                        .find(|skill| !before.contains(&skill.name))
                        .map(|skill| skill.name.clone()),
                })
            })
        }),
    ))
}

fn skill_delete(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let name = arg::text(arguments, "name");
    if shared(arguments) {
        let action = shared_call(
            format!("Delete Shared's skill \"{name}\""),
            vec![
                "The skill leaves Shared and every machine's agents that load it from there."
                    .to_string(),
            ],
            format!("agentz_skill_delete:shared:{name}"),
            SharedCall::DeleteSkill { name },
        );
        return Ok(action);
    }
    if !skill(&name, server) {
        return Err(invalid(format!("There's no skill {name}.")));
    }
    let action = bare(
        format!("Delete the skill \"{name}\""),
        vec![
            "Its files are deleted and its links from every account; agents no longer load it."
                .to_string(),
        ],
        format!("agentz_skill_delete:{name}"),
        request(Request::DeleteSkill(name.clone()), json!({"deleted": name})),
    );
    Ok(action)
}

/// The accounts keeping something off: the one named, or every one of the agent's.
fn kept_off_accounts(
    server: &Server,
    agent_id: &AgentId,
    arguments: &Map<String, Value>,
) -> Result<Vec<AgentAccount>, Failure> {
    let accounts = server.accounts.get(agent_id);
    let ids: Vec<AccountId> = match arg::account(arguments, "account")? {
        Some(id) if accounts.account(id).is_some() => vec![id],
        Some(id) => return Err(invalid(format!("{agent_id} has no account {id}."))),
        None if accounts.accounts.is_empty() => {
            return Err(invalid(format!("{agent_id} has no accounts.")));
        }
        None => accounts.accounts.iter().map(|account| account.id).collect(),
    };
    let on = |id| AgentAccount {
        agent_id: agent_id.clone(),
        account: Some(id),
    };
    Ok(ids.into_iter().map(on).collect())
}

/// The accounts [`kept_off_accounts`] means, for the card and the log.
fn on_accounts(server: &Server, agent_id: &AgentId, account: Option<AccountId>) -> String {
    match account {
        Some(account) => account_label(server, agent_id, account),
        None => server.agent_name(agent_id).to_string(),
    }
}

/// Adds the accounts to those keeping something off, or takes them out.
fn change_kept_off(kept_off: &mut Vec<AgentAccount>, accounts: Vec<AgentAccount>, keeps: bool) {
    kept_off.retain(|kept| !accounts.contains(kept));
    if keeps {
        kept_off.extend(accounts);
    }
}

fn skill_keep_off(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let name = arg::text(arguments, "name");
    let agent_id = agent(server, arguments)?;
    let keeps = arg::boolean(arguments, "keptOff");
    let account = arg::account(arguments, "account")?;
    if shared(arguments) {
        return Err(invalid(
            "Shared's skills are kept off per machine, not on Shared.",
        ));
    }
    let Some(skill) = server.skills.iter().find(|skill| skill.name == name) else {
        return Err(invalid(format!("There's no skill {name}.")));
    };
    let mut kept_off = skill.kept_off.clone();
    let accounts = kept_off_accounts(server, &agent_id, arguments)?;
    change_kept_off(&mut kept_off, accounts, keeps);
    Ok(bare(
        format!(
            "{} the skill \"{name}\" on {}",
            if keeps { "Keep off" } else { "Load" },
            on_accounts(server, &agent_id, account)
        ),
        Vec::new(),
        format!("agentz_skill_keep_off:{name}:{agent_id}:{account:?}"),
        request(
            Request::SetSkillKeptOff {
                name: name.clone(),
                kept_off,
            },
            json!({"keptOff": keeps}),
        ),
    ))
}

fn mcp_server(name: &str, server: &Server) -> Option<McpServer> {
    server
        .mcp_servers
        .iter()
        .find(|server| server.name == name)
        .cloned()
}

fn mcp_server_list(arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    if shared(arguments) {
        return Ok(shared_call(
            String::new(),
            Vec::new(),
            String::new(),
            SharedCall::ListMcpServers,
        ));
    }
    let start: Start = Box::new(move |server, finish| {
        let servers: Vec<Value> = server.mcp_servers.iter().map(mcp_summary).collect();
        finish(server, Ok(json!({"servers": servers})));
    });
    Ok(bare(String::new(), Vec::new(), String::new(), start))
}

/// The call's `McpServerEdit`: exactly one endpoint, and `args`/`env`/`headers` only when
/// the call gives them — `merged` then keeps the stored ones it doesn't name (secrets
/// included) where the endpoint is unchanged. A secret here is one the user typed
/// (`asked_secrets.rs`): a literal never gets this far (`reject_secrets`).
fn mcp_server_edit(arguments: &Map<String, Value>) -> Result<McpServerEdit, Failure> {
    let name = arg::text(arguments, "name");
    let command = arg::opt_text(arguments, "command");
    let url = arg::opt_text(arguments, "url");
    if command.is_some() == url.is_some() {
        return Err(invalid("Give exactly one of command or url."));
    }
    let pairs = |key: &str| -> Result<Option<Vec<(String, String)>>, Failure> {
        match arguments.get(key) {
            None => Ok(None),
            Some(Value::Object(map)) => Ok(Some(
                map.iter()
                    .map(|(key, value)| {
                        (key.clone(), value.as_str().unwrap_or_default().to_string())
                    })
                    .collect(),
            )),
            Some(_) => Err(invalid(format!("{key} must be an object."))),
        }
    };
    let strings = |key: &str| -> Result<Option<Vec<String>>, Failure> {
        match arguments.get(key) {
            None => Ok(None),
            Some(value) => serde_json::from_value::<Vec<String>>(value.clone())
                .map(Some)
                .map_err(|error| invalid(format!("{key}: {error}"))),
        }
    };
    let remove = strings("remove")?.unwrap_or_default();
    if let Some(secret) = remove.iter().find(|name| super::is_secret_named(name)) {
        return Err(failure(
            "capability_denied",
            format!(
                "{secret} holds a secret you couldn't give back: ask the user to take it out in \
                 Settings › MCP Servers."
            ),
        ));
    }
    let transport = match (command, url) {
        (Some(command), None) => McpTransportEdit::Local {
            command,
            args: strings("args")?,
            env: pairs("env")?,
        },
        (None, Some(url)) => McpTransportEdit::Remote {
            url,
            headers: pairs("headers")?,
        },
        _ => return Err(invalid("Give exactly one of command or url.")),
    };
    Ok(McpServerEdit {
        name,
        enabled: arguments.get("enabled").and_then(Value::as_bool),
        transport,
        remove,
    })
}

fn mcp_server_save(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let name = arg::text(arguments, "name");
    let replacing = arg::opt_text(arguments, "replacing");
    let edit = mcp_server_edit(arguments)?;
    if shared(arguments) {
        // Shared's copy holds its own stored values: the app merges the edit over it.
        return Ok(shared_call(
            format!("Save Shared's MCP server {name}"),
            vec!["Every machine that follows Shared gives its sessions the change.".to_string()],
            format!("agentz_mcp_server_save:shared:{name}"),
            SharedCall::SaveMcpServer { replacing, edit },
        ));
    }
    let previous = mcp_server(&replacing.clone().unwrap_or_else(|| name.clone()), server);
    if let Some(replacing) = &replacing
        && previous.is_none()
    {
        return Err(invalid(format!("There's no MCP server {replacing}.")));
    }
    // The one of its name is the one it changes, whether or not the call says so.
    let replacing = previous.as_ref().map(|previous| previous.name.clone());
    let merged = edit.merged(previous.as_ref()).map_err(invalid)?;
    // As saving it would, but before the user is asked for a secret it couldn't keep.
    let others = server
        .mcp_servers
        .iter()
        .map(|other| other.name.as_str())
        .filter(|other| Some(*other) != replacing.as_deref());
    merged
        .validate(others)
        .map_err(|problem| invalid(problem.message))?;
    let updating = previous.is_some();
    let action = bare(
        format!("Save the MCP server {name}"),
        vec![if updating {
            format!("{name}'s transport changes; sessions opened from now on get it.")
        } else {
            format!("A new MCP server {name}; sessions opened from now on get it.")
        }],
        format!("agentz_mcp_server_save:{name}"),
        request(
            Request::SaveMcpServer {
                replacing,
                server: merged,
            },
            json!({"saved": name}),
        ),
    );
    Ok(action)
}

fn mcp_server_enable(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let name = arg::text(arguments, "name");
    let enabled = arg::boolean(arguments, "enabled");
    if shared(arguments) {
        return Ok(shared_call(
            format!(
                "{} Shared's MCP server {name}",
                if enabled { "Enable" } else { "Disable" }
            ),
            Vec::new(),
            format!("agentz_mcp_server_enable:shared:{name}"),
            SharedCall::SetMcpServerEnabled { name, enabled },
        ));
    }
    if mcp_server(&name, server).is_none() {
        return Err(invalid(format!("There's no MCP server {name}.")));
    }
    Ok(bare(
        format!(
            "{} the MCP server {name}",
            if enabled { "Enable" } else { "Disable" }
        ),
        Vec::new(),
        format!("agentz_mcp_server_enable:{name}"),
        request(
            Request::SetMcpServerEnabled { name, enabled },
            json!({"enabled": enabled}),
        ),
    ))
}

fn mcp_server_delete(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let name = arg::text(arguments, "name");
    if shared(arguments) {
        let action = shared_call(
            format!("Delete Shared's MCP server \"{name}\""),
            vec!["It leaves every machine that follows Shared.".to_string()],
            format!("agentz_mcp_server_delete:shared:{name}"),
            SharedCall::DeleteMcpServer { name },
        );
        return Ok(action);
    }
    if mcp_server(&name, server).is_none() {
        return Err(invalid(format!("There's no MCP server {name}.")));
    }
    let action = bare(
        format!("Delete the MCP server \"{name}\""),
        vec!["Sessions opened from now on don't get it.".to_string()],
        format!("agentz_mcp_server_delete:{name}"),
        request(
            Request::DeleteMcpServer(name.clone()),
            json!({"deleted": name}),
        ),
    );
    Ok(action)
}

fn mcp_server_keep_off(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let name = arg::text(arguments, "name");
    let agent_id = agent(server, arguments)?;
    let account = arg::account(arguments, "account")?;
    let keeps = arg::boolean(arguments, "keptOff");
    if shared(arguments) {
        return Err(invalid(
            "Shared's MCP servers are kept off per machine, not on Shared.",
        ));
    }
    let Some(server_entry) = mcp_server(&name, server) else {
        return Err(invalid(format!("There's no MCP server {name}.")));
    };
    let mut kept_off = server_entry.kept_off;
    let accounts = kept_off_accounts(server, &agent_id, arguments)?;
    change_kept_off(&mut kept_off, accounts, keeps);
    Ok(bare(
        format!(
            "{} the MCP server {name} on {}",
            if keeps { "Keep off" } else { "Give" },
            on_accounts(server, &agent_id, account)
        ),
        Vec::new(),
        format!("agentz_mcp_server_keep_off:{name}:{agent_id}:{account:?}"),
        request(
            Request::SetMcpServerKeptOff { name, kept_off },
            json!({"keptOff": keeps}),
        ),
    ))
}

/// `agentz_settings_use_shared`: a machine's own/Shared switch for one section, as Settings ›
/// Shared's rows show it.
fn shared_use(arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let machine = arg::text(arguments, "machine");
    if machine.is_empty() {
        return Err(invalid("machine can't be empty."));
    }
    let section = arg::text(arguments, "section");
    let on = arg::boolean(arguments, "on");
    Ok(shared_call(
        format!(
            "{} Shared's {section} on {machine}",
            if on { "Use" } else { "Stop using" }
        ),
        vec![format!(
            "The machine's {} {} what Shared holds.",
            section.replace('_', " "),
            if on {
                "follow"
            } else {
                "keep their own, leaving"
            }
        )],
        format!("agentz_settings_use_shared:{machine}:{section}"),
        SharedCall::UseShared {
            machine,
            section,
            on,
        },
    ))
}
