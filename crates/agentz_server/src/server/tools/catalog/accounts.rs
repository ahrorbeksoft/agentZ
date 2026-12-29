//! The catalog's accounts: what an agent page's Accounts tab does — the agentZ accounts of
//! an agent, their names, colors, defaults and settings — through `Request::*`, plus the
//! login flows that start a session only to log in or out.

use serde_json::{Map, Value, json};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::AgentSettingsChange;
use agentz_protocol::accounts::{
    AccountChange, AccountId, AtLimit, SettingsSource, SharedAccountSection,
};
use agentz_protocol::agents::AgentId;
use agentz_protocol::{ConnectionId, Request, Response};

use super::{
    CatalogAction, Failure, Finish, Server, Start, Tool, arg, bare, failure, invalid, request,
    request_then,
};

/// The accounts tools' [`CatalogAction`], or `None` for another area's.
pub(super) fn action(
    server: &Server,
    tool: &Tool,
    arguments: &Map<String, Value>,
) -> Option<Result<CatalogAction, Failure>> {
    match tool.name {
        "agentz_account_list" => Some(account_list(server)),
        "agentz_account_add" => Some(account_add(server, arguments)),
        "agentz_account_rename" => Some(account_rename(server, arguments)),
        "agentz_account_make_default" => Some(account_make_default(server, arguments)),
        "agentz_account_color" => Some(account_color(server, arguments)),
        "agentz_account_at_limit" => Some(account_at_limit(server, arguments)),
        "agentz_account_copy_settings" => Some(account_copy_settings(server, arguments)),
        "agentz_account_refresh_usage" => Some(account_refresh_usage(server, arguments)),
        "agentz_account_use_limit_reset" => Some(account_use_limit_reset(server, arguments)),
        "agentz_account_log_out" => Some(account_log_out(server, arguments)),
        "agentz_account_remove" => Some(account_remove(server, arguments)),
        "agentz_account_defaults" => Some(account_defaults(server, arguments)),
        "agentz_account_models" => Some(account_models(server, arguments)),
        "agentz_account_env" => Some(account_env(server, arguments)),
        "agentz_account_use_shared" => Some(account_use_shared(server, arguments)),
        _ => None,
    }
}

/// The agent `agentId` names.
fn agent(server: &Server, arguments: &Map<String, Value>) -> Result<AgentId, Failure> {
    let agent_id = AgentId::new(arg::text(arguments, "agentId"));
    if server.registry.agent(&agent_id).is_some() || server.custom_agents.contains_key(&agent_id) {
        Ok(agent_id)
    } else {
        Err(invalid(format!("There's no agent {agent_id}.")))
    }
}

/// The account `account` names: its number, or `null`/missing for the External account.
fn account(
    server: &Server,
    agent_id: &AgentId,
    arguments: &Map<String, Value>,
) -> Result<Option<AccountId>, Failure> {
    let account = arg::account(arguments, "account")?;
    if let Some(account) = account
        && server.accounts.get(agent_id).account(account).is_none()
    {
        return Err(invalid(format!("{agent_id} has no account {account}.")));
    }
    Ok(account)
}

/// The account `account` names, which must name one (not External).
fn account_named(
    server: &Server,
    agent_id: &AgentId,
    arguments: &Map<String, Value>,
) -> Result<AccountId, Failure> {
    account(server, agent_id, arguments)?
        .ok_or_else(|| invalid("account must name one of the agent's accounts, a number."))
}

/// An account's label for the card and the log: its name or number.
fn account_label(server: &Server, agent_id: &AgentId, account: Option<AccountId>) -> String {
    let accounts = server.accounts.get(agent_id);
    account
        .and_then(|account| accounts.account(account))
        .and_then(|account| account.choices.label.clone())
        .unwrap_or_else(|| {
            account
                .map(|account| account.to_string())
                .unwrap_or_else(|| "External".to_string())
        })
}

fn account_list(server: &Server) -> Result<CatalogAction, Failure> {
    let agents: Vec<(String, Value)> = server
        .accounts
        .all()
        .iter()
        .map(|(agent_id, accounts)| {
            (
                agent_id.to_string(),
                json!({
                    "agentId": agent_id.to_string(),
                    // The account new threads start on: a paused default hands them on.
                    "defaultAccount": accounts.new_thread_account().map(|id| id.0),
                    "accounts": accounts.accounts.iter().map(|account| {
                        json!({
                            "account": account.id.0,
                            "label": account.choices.label,
                            "color": account.choices.color,
                            "loggedIn": account.logged_in,
                            "atLimit": account.choices.at_limit,
                            "paused": account.choices.paused,
                            "syncTargets": account.sync_targets.len(),
                        })
                    }).collect::<Vec<_>>(),
                }),
            )
        })
        .collect();
    let start: Start = Box::new(move |server, finish| {
        finish(
            server,
            Ok(json!({
                "agents": agents.iter().map(|(_, value)| value.clone()).collect::<Vec<_>>(),
            })),
        );
    });
    Ok(bare(String::new(), Vec::new(), String::new(), start))
}

fn account_add(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let name = agent_id.to_string();
    Ok(bare(
        format!("Add an account to {name}"),
        vec![format!(
            "A new {name} account, logged out until it logs in, its settings copied from the account for new threads."
        )],
        format!("agentz_account_add:{name}"),
        request_then(
            Request::AddAccount(agent_id.clone()),
            move |server, result, finish| {
                finish(
                    server,
                    match result {
                        Ok(Response::AccountAdded(account)) => Ok(json!({
                            "account": account.0,
                            "agentId": agent_id.to_string(),
                            "added": true,
                        })),
                        Ok(_) => Err(failure("orchestration_error", "unexpected response")),
                        Err(error) => Err(failure("orchestration_error", error.to_string())),
                    },
                );
            },
        ),
    ))
}

fn account_rename(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account_named(server, &agent_id, arguments)?;
    let name = arg::text(arguments, "name");
    Ok(bare(
        format!("Rename {agent_id}'s account {account} to \"{name}\""),
        Vec::new(),
        format!("agentz_account_rename:{agent_id}:{account}"),
        request(
            Request::UpdateAccount {
                agent_id: agent_id,
                account: Some(account),
                change: AccountChange::Rename(Some(name.clone())),
            },
            json!({"renamed": name}),
        ),
    ))
}

fn account_make_default(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account(server, &agent_id, arguments)?;
    Ok(bare(
        format!(
            "Make {} {agent_id}'s account for new threads",
            account_label(server, &agent_id, account)
        ),
        Vec::new(),
        format!("agentz_account_make_default:{agent_id}:{account:?}"),
        request(
            Request::UpdateAccount {
                agent_id: agent_id,
                account,
                change: AccountChange::MakeDefault,
            },
            json!({"default": account.map(|id| id.0)}),
        ),
    ))
}

fn account_color(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account_named(server, &agent_id, arguments)?;
    let color = arg::opt_text(arguments, "color");
    Ok(bare(
        format!(
            "Color {agent_id}'s account {account} {}",
            color.as_deref().unwrap_or("none")
        ),
        Vec::new(),
        format!("agentz_account_color:{agent_id}:{account}"),
        request(
            Request::UpdateAccount {
                agent_id: agent_id,
                account: Some(account),
                change: AccountChange::SetColor(color.clone()),
            },
            json!({"color": color}),
        ),
    ))
}

fn account_at_limit(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account_named(server, &agent_id, arguments)?;
    let at_limit = match arg::text(arguments, "atLimit").as_str() {
        "stop" => AtLimit::Stop,
        "continue_at_reset" => AtLimit::ContinueAtReset,
        other => return Err(invalid(format!("atLimit can't be {other}."))),
    };
    Ok(bare(
        format!("Set what {agent_id}'s account {account} does at its limit to {at_limit:?}"),
        Vec::new(),
        format!("agentz_account_at_limit:{agent_id}:{account}"),
        request(
            Request::UpdateAccount {
                agent_id: agent_id,
                account: Some(account),
                change: AccountChange::SetAtLimit(at_limit),
            },
            json!({"atLimit": at_limit}),
        ),
    ))
}

fn account_copy_settings(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account_named(server, &agent_id, arguments)?;
    // `from` must say where: another account's number, or "nothing" for the agent's own
    // settings files. Anything else refuses rather than silently resetting.
    let from = match arguments.get("from") {
        Some(Value::String(text)) if text == "nothing" => SettingsSource::Nothing,
        Some(value) => {
            let id = value
                .as_u64()
                .ok_or_else(|| invalid("from is an account's number, or \"nothing\"."))?;
            let id = AccountId(id);
            if server.accounts.get(&agent_id).account(id).is_none() {
                return Err(invalid(format!("{agent_id} has no account {id}.")));
            }
            SettingsSource::Account(id)
        }
        None => {
            return Err(invalid(
                "from is required: an account's number, or \"nothing\".",
            ));
        }
    };
    let from_label = match from {
        SettingsSource::Account(from) => format!("account {from}"),
        _ => "nothing".to_string(),
    };
    // A mode that asks for less comes along.
    let must_ask = match from {
        SettingsSource::Account(from) => {
            let accounts = server.accounts.get(&agent_id);
            accounts.account(from).is_some_and(|account| {
                let settings = &account.settings;
                settings.default_mode.is_some()
                    || settings
                        .default_config_options
                        .keys()
                        .any(|config_id| is_mode(server, &agent_id, config_id))
            })
        }
        _ => false,
    };
    let mut action = bare(
        format!("Copy settings to {agent_id}'s account {account} from {from_label}"),
        vec![
            "Its Environment, defaults and the agent's own settings files are replaced — its login stays.".to_string(),
        ],
        format!("agentz_account_copy_settings:{agent_id}:{account}"),
        request(
            Request::CopyAccountSettings {
                agent_id: agent_id,
                account,
                from,
            },
            json!({"copied": true}),
        ),
    );
    action.must_ask = must_ask;
    Ok(action)
}

fn account_refresh_usage(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account(server, &agent_id, arguments)?;
    Ok(bare(
        format!(
            "Refresh usage for {agent_id}'s {}",
            account_label(server, &agent_id, account)
        ),
        Vec::new(),
        format!("agentz_account_refresh_usage:{agent_id}:{account:?}"),
        request(
            Request::RefreshUsage {
                agent_id: agent_id,
                account,
            },
            json!({"refreshed": true}),
        ),
    ))
}

fn account_use_limit_reset(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account(server, &agent_id, arguments)?;
    let label = account_label(server, &agent_id, account);
    Ok(bare(
        format!("Use a limit reset on {agent_id}'s {label}"),
        vec![
            "A reset the account has left clears its limits now; it can't be given back."
                .to_string(),
        ],
        format!("agentz_account_use_limit_reset:{agent_id}:{account:?}"),
        request(
            Request::UseLimitReset {
                agent_id: agent_id,
                account,
            },
            json!({"reset": true}),
        ),
    ))
}

/// How often and how long `account_log_out` waits for the session's own report before
/// answering — the login state its agent sends, not the request's bare Ok.
const LOGOUT_WAIT: std::time::Duration = if cfg!(test) {
    std::time::Duration::from_millis(50)
} else {
    std::time::Duration::from_secs(20)
};
const LOGOUT_POLL: std::time::Duration = if cfg!(test) {
    std::time::Duration::from_millis(5)
} else {
    std::time::Duration::from_millis(250)
};

fn account_log_out(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account(server, &agent_id, arguments)?;
    let label = account_label(server, &agent_id, account);
    // The logout a session's own Log Out does, on a session opened only for it. The session
    // stays until the account reports logged out — closing first would cut its report off.
    let in_session = agent_id.clone();
    let start = request_then(
        Request::OpenLoginSession {
            agent_id: agent_id.clone(),
            account,
        },
        move |server, result, finish| {
            let session = match result {
                Ok(Response::LoginSessionOpened(session)) => session,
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
            server.run_catalog_request(
                Request::Logout(ConnectionId::LoginSession(session)),
                move |server, result| {
                    if let Err(error) = result {
                        return server.run_catalog_request(
                            Request::CloseLoginSession(session),
                            move |server, _| {
                                finish(
                                    server,
                                    Err(failure("orchestration_error", error.to_string())),
                                );
                            },
                        );
                    }
                    match account {
                        // A named account's agent reports its login state; wait for it.
                        Some(account) => wait_logged_out(
                            server,
                            in_session,
                            account,
                            session,
                            LOGOUT_WAIT.as_millis() as u32 / LOGOUT_POLL.as_millis() as u32,
                            finish,
                        ),
                        // External keeps no login record to wait on — close and report.
                        None => server.run_catalog_request(
                            Request::CloseLoginSession(session),
                            move |server, _| finish(server, Ok(json!({"loggedOut": true}))),
                        ),
                    }
                },
            );
        },
    );
    Ok(bare(
        format!("Log {agent_id}'s {label} out"),
        vec![
            "The login in its folder goes; sessions on the account stop until it logs in again."
                .to_string(),
        ],
        format!("agentz_account_log_out:{agent_id}:{account:?}"),
        start,
    ))
}

/// Re-checks `account`'s recorded login until the session's agent reports it out — or the
/// wait runs out — then closes the session and answers.
fn wait_logged_out(
    server: &mut Server,
    agent_id: AgentId,
    account: AccountId,
    session: u64,
    polls_left: u32,
    finish: Finish,
) {
    let logged_out = server.accounts.get(&agent_id).logged_in(Some(account)) == Some(false);
    if logged_out || polls_left == 0 {
        server.run_catalog_request(Request::CloseLoginSession(session), move |server, _| {
            finish(server, Ok(json!({"loggedOut": logged_out})));
        });
        return;
    }
    server.spawn_then(tokio::time::sleep(LOGOUT_POLL), move |server, ()| {
        wait_logged_out(server, agent_id, account, session, polls_left - 1, finish);
    });
}

fn account_remove(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account_named(server, &agent_id, arguments)?;
    let label = account_label(server, &agent_id, Some(account));
    Ok(bare(
        format!("Remove {agent_id}'s account {label}"),
        vec![
            "Its folder — login, sessions and history — is deleted. Its threads stay, but can't continue; this can't be undone.".to_string(),
        ],
        format!("agentz_account_remove:{agent_id}:{account}"),
        request(
            Request::RemoveAccount {
                agent_id: agent_id,
                account,
            },
            json!({"removed": account.0}),
        ),
    ))
}

/// Where the account-settings tools write: the account's own, or Shared's when `scope`
/// is `"shared"`.
enum SettingsTarget {
    Account(Option<AccountId>),
    Shared,
}

fn settings_target(
    server: &Server,
    agent_id: &AgentId,
    arguments: &Map<String, Value>,
) -> Result<SettingsTarget, Failure> {
    match arg::opt_text(arguments, "scope").as_deref() {
        None | Some("machine") => account(server, agent_id, arguments).map(SettingsTarget::Account),
        Some("shared") => Ok(SettingsTarget::Shared),
        Some(other) => Err(invalid(format!("scope can't be {other}."))),
    }
}

/// The request a settings change goes to: the account's own, or Shared's.
fn settings_request(
    agent_id: AgentId,
    target: SettingsTarget,
    change: AgentSettingsChange,
) -> Request {
    match target {
        SettingsTarget::Account(account) => Request::UpdateAgentSettings {
            agent_id,
            account,
            change,
        },
        SettingsTarget::Shared => Request::UpdateSharedAccountSettings { agent_id, change },
    }
}

fn account_defaults(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let target = settings_target(server, &agent_id, arguments)?;
    let config_id = arg::text(arguments, "configId");
    if config_id.is_empty() {
        return Err(invalid("configId can't be empty."));
    }
    let value = match arguments.get("value") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(acp::SessionConfigOptionValue::value_id(value.clone())),
        Some(value) => serde_json::from_value(value.clone())
            .map_err(|error| invalid(format!("value: {error}")))?,
    };
    // What the user's next threads may do without asking is theirs to decide.
    let must_ask = value.is_some() && is_mode(server, &agent_id, &config_id);
    let change = AgentSettingsChange::SetDefaultConfigOption { config_id, value };
    let mut action = bare(
        format!("Set {agent_id}'s defaults"),
        Vec::new(),
        format!("agentz_account_defaults:{agent_id}"),
        request(
            settings_request(agent_id, target, change),
            json!({"defaults": true}),
        ),
    );
    action.must_ask = must_ask;
    Ok(action)
}

/// Whether the option is the agent's mode, how much it does without asking, or can be: one it
/// never listed.
fn is_mode(server: &Server, agent_id: &AgentId, config_id: &str) -> bool {
    let accounts = server.accounts.get(agent_id);
    let mut listed = accounts
        .accounts
        .iter()
        .flat_map(|account| &account.settings.known_config_options)
        .filter(|option| option.id.0.as_ref() == config_id)
        .peekable();
    listed.peek().is_none()
        || listed.any(|option| option.category == Some(acp::SessionConfigOptionCategory::Mode))
}

fn account_models(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let target = settings_target(server, &agent_id, arguments)?;
    let models_value = arguments.get("models").cloned().unwrap_or(Value::Null);
    let models: Option<agentz_protocol::models::ModelPreferences> =
        serde_json::from_value(models_value)
            .map_err(|error| invalid(format!("models: {error}")))?;
    Ok(bare(
        format!("Set {agent_id}'s model preferences"),
        Vec::new(),
        format!("agentz_account_models:{agent_id}"),
        request(
            settings_request(agent_id, target, AgentSettingsChange::SetModels(models)),
            json!({"models": true}),
        ),
    ))
}

fn account_env(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let target = settings_target(server, &agent_id, arguments)?;
    let add: Map<String, Value> = arguments
        .get("add")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let remove: Vec<String> = arguments
        .get("remove")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    if add.is_empty() && remove.is_empty() {
        return Err(invalid("Nothing changes: give add or remove."));
    }
    // What looks like a secret's name is neither written nor taken away in place — the key
    // card holds those.
    for key in add.keys().chain(remove.iter()) {
        if super::is_secret_named(key) {
            return Err(failure(
                "capability_denied",
                "Ask for it with a key card; don't pass secrets.".to_string(),
            ));
        }
    }
    // The Environment the request takes is the whole map, so read the current one first.
    let accounts = server.accounts.get(&agent_id);
    let current: std::collections::BTreeMap<String, String> = match &target {
        SettingsTarget::Account(account) => account
            .and_then(|account| accounts.account(account))
            .map(|account| account.settings.env.clone())
            .unwrap_or_default(),
        SettingsTarget::Shared => server
            .accounts
            .get(&agent_id)
            .shared
            .as_ref()
            .map(|shared| shared.env.clone())
            .unwrap_or_default(),
    };
    let mut env = current;
    for key in &remove {
        env.remove(key);
    }
    for (key, value) in &add {
        if let Some(value) = value.as_str() {
            env.insert(key.clone(), value.to_string());
        }
    }
    let added: Vec<&String> = add.keys().collect();
    let changes: Vec<String> = added
        .iter()
        .map(|key| format!("{key} set"))
        .chain(remove.iter().map(|key| format!("{key} removed")))
        .collect();
    Ok(bare(
        format!("Change {agent_id}'s environment"),
        vec![changes.join(", ")],
        format!("agentz_account_env:{agent_id}"),
        request(
            settings_request(agent_id, target, AgentSettingsChange::SetEnv(env)),
            json!({"env": true}),
        ),
    ))
}

fn account_use_shared(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account(server, &agent_id, arguments)?;
    let section = match arg::text(arguments, "section").as_str() {
        "defaults" => SharedAccountSection::Defaults,
        "environment" => SharedAccountSection::Environment,
        other => return Err(invalid(format!("section can't be {other}."))),
    };
    let on = arguments
        .get("on")
        .map(|value| value.as_bool().unwrap_or(true))
        .unwrap_or(true);
    Ok(bare(
        format!(
            "{} shared {} on {agent_id}'s {}",
            if on { "Use" } else { "Stop using" },
            arg::text(arguments, "section"),
            account_label(server, &agent_id, account)
        ),
        Vec::new(),
        format!("agentz_account_use_shared:{agent_id}:{account:?}"),
        request(
            Request::UseSharedAccountSettings {
                agent_id: agent_id,
                account,
                section,
                on,
            },
            json!({"useShared": on}),
        ),
    ))
}
