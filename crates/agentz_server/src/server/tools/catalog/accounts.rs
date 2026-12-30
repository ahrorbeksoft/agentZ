//! The catalog's accounts: what an agent page's Accounts tab does — the agentZ accounts of
//! an agent, their names, colors, defaults and settings — through `Request::*`, plus the
//! login flows that start a session only to log in or out.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use agent_client_protocol::v1::schema as acp;
use agent_thread::AgentThread;
use agentz_protocol::AgentSettingsChange;
use agentz_protocol::accounts::{
    AccountChange, AccountId, AtLimit, SettingsSource, SharedAccountSection,
};
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::ConnectionStatus;
use agentz_protocol::{ConnectionId, Request, Response};

use super::{
    CatalogAction, Failure, Finish, Server, Start, Tool, agent, answered, arg, bare, failure,
    invalid, is_secret_named, request, request_then,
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
        "agentz_account_pause" => Some(account_pause(server, arguments)),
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

/// The account `account` names by its number, or none when it's left out.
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

/// The account `account` names, which must name one.
fn account_named(
    server: &Server,
    agent_id: &AgentId,
    arguments: &Map<String, Value>,
) -> Result<AccountId, Failure> {
    account(server, agent_id, arguments)?
        .ok_or_else(|| invalid("account must name one of the agent's accounts, a number."))
}

/// The account as a card and the log name it: "Claude Agent's account Work", by its number
/// while it has no name.
pub(super) fn account_label(server: &Server, agent_id: &AgentId, account: AccountId) -> String {
    let agent = server.agent_name(agent_id);
    match server.accounts.get(agent_id).name(Some(account)) {
        Some(name) => format!("{agent}'s account {name}"),
        None => format!("{agent}'s account {account}"),
    }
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
    let name = server.agent_name(&agent_id);
    Ok(bare(
        format!("Add an account to {name}"),
        vec![format!(
            "A new {name} account, logged out until it logs in, its settings copied from the account for new threads."
        )],
        format!("agentz_account_add:{agent_id}"),
        answered(
            Request::AddAccount(agent_id.clone()),
            move |_, response| match response {
                Response::AccountAdded(account) => Some(json!({
                    "account": account.0,
                    "agentId": agent_id.to_string(),
                    "added": true,
                })),
                _ => None,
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
    let label = account_label(server, &agent_id, account);
    Ok(bare(
        format!("Rename {label} to \"{name}\""),
        Vec::new(),
        format!("agentz_account_rename:{agent_id}:{account}"),
        request(
            Request::UpdateAccount {
                agent_id,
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
    let account = account_named(server, &agent_id, arguments)?;
    // What the user's next threads may do without asking is theirs to decide.
    let must_ask = starts_never_asking(server, &agent_id, account);
    let mut action = bare(
        format!(
            "Start new threads on {}",
            account_label(server, &agent_id, account)
        ),
        match must_ask {
            true => vec!["New threads on it start in a mode that never asks.".to_string()],
            false => Vec::new(),
        },
        format!("agentz_account_make_default:{agent_id}:{account}"),
        request(
            Request::UpdateAccount {
                agent_id,
                account: Some(account),
                change: AccountChange::MakeDefault,
            },
            json!({"default": account.0}),
        ),
    );
    action.must_ask = must_ask;
    Ok(action)
}

fn account_color(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account_named(server, &agent_id, arguments)?;
    let color = arg::opt_text(arguments, "color");
    let label = account_label(server, &agent_id, account);
    Ok(bare(
        match &color {
            Some(color) => format!("Color {label} {color}"),
            None => format!("Take the color off {label}"),
        },
        Vec::new(),
        format!("agentz_account_color:{agent_id}:{account}"),
        request(
            Request::UpdateAccount {
                agent_id,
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
    let label = account_label(server, &agent_id, account);
    Ok(bare(
        match at_limit {
            AtLimit::Stop => format!("Set {label} to stop at its limit"),
            AtLimit::ContinueAtReset => {
                format!("Set {label} to continue once its limit resets")
            }
        },
        Vec::new(),
        format!("agentz_account_at_limit:{agent_id}:{account}"),
        request(
            Request::UpdateAccount {
                agent_id,
                account: Some(account),
                change: AccountChange::SetAtLimit(at_limit),
            },
            json!({"atLimit": at_limit}),
        ),
    ))
}

fn account_pause(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account_named(server, &agent_id, arguments)?;
    let paused = arg::boolean(arguments, "paused");
    let label = account_label(server, &agent_id, account);
    Ok(bare(
        match paused {
            true => format!("Pause {label}"),
            false => format!("Turn {label} on again"),
        },
        vec![match paused {
            true => "New threads don't use it, and its usage isn't read.".to_string(),
            false => "New threads can use it again.".to_string(),
        }],
        format!("agentz_account_pause:{agent_id}:{account}"),
        request(
            Request::UpdateAccount {
                agent_id,
                account: Some(account),
                change: AccountChange::SetPaused(paused),
            },
            json!({"paused": paused}),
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
        SettingsSource::Account(from) => account_label(server, &agent_id, from),
        _ => "nothing".to_string(),
    };
    let label = account_label(server, &agent_id, account);
    // An account's settings files carry permissions agentZ doesn't read, so those always ask.
    let must_ask = matches!(from, SettingsSource::Account(_)) || shared_has_mode(server, &agent_id);
    let mut action = bare(
        format!("Copy settings to {label} from {from_label}"),
        vec![
            "Its Environment, defaults and the agent's own settings files are replaced — its login stays.".to_string(),
        ],
        format!("agentz_account_copy_settings:{agent_id}:{account}"),
        request(
            Request::CopyAccountSettings {
                agent_id,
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
    let Some(account) = account(server, &agent_id, arguments)? else {
        let permission = format!("agentz_account_refresh_usage:{agent_id}:all");
        let agent = server.agent_name(&agent_id);
        let title = format!("Refresh usage for {agent}'s accounts");
        let start: Start = Box::new(move |server, finish| {
            let readable: Vec<AccountId> = server
                .accounts
                .get(&agent_id)
                .offered()
                .into_iter()
                .flatten()
                .filter(|account| server.usage_reader(&agent_id, Some(*account)).is_some())
                .collect();
            if readable.is_empty() {
                let message = format!("agentZ can't read the usage of any of {agent}'s accounts.");
                return finish(server, Err(failure("orchestration_error", message)));
            }
            for account in &readable {
                server.read_account_if_it_can(&agent_id, Some(*account));
            }
            finish(server, Ok(json!({"refreshed": true})));
        });
        return Ok(bare(title, Vec::new(), permission, start));
    };
    Ok(bare(
        format!(
            "Refresh usage for {}",
            account_label(server, &agent_id, account)
        ),
        Vec::new(),
        format!("agentz_account_refresh_usage:{agent_id}:{account}"),
        request(
            Request::RefreshUsage {
                agent_id,
                account: Some(account),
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
    let account = account_named(server, &agent_id, arguments)?;
    let label = account_label(server, &agent_id, account);
    Ok(bare(
        format!("Use a limit reset on {label}"),
        vec![
            "A reset the account has left clears its limits now; it can't be given back."
                .to_string(),
        ],
        format!("agentz_account_use_limit_reset:{agent_id}:{account}"),
        request(
            Request::UseLimitReset {
                agent_id,
                account: Some(account),
            },
            json!({"reset": true}),
        ),
    ))
}

/// How often and how long `account_log_out` waits for the session's own report before
/// answering — the login state its agent sends, not the request's bare Ok.
const LOGOUT_WAIT: std::time::Duration = std::time::Duration::from_secs(20);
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
    let account = account_named(server, &agent_id, arguments)?;
    let label = account_label(server, &agent_id, account);
    // The logout a session's own Log Out does, on a session opened only for it. The session
    // stays until the account reports logged out — closing first would cut its report off.
    let in_session = agent_id.clone();
    let start = request_then(
        Request::OpenLoginSession {
            agent_id: agent_id.clone(),
            account: Some(account),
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
                    wait_logged_out(
                        server,
                        in_session,
                        account,
                        session,
                        LOGOUT_WAIT.as_millis() as u32 / LOGOUT_POLL.as_millis() as u32,
                        finish,
                    )
                },
            );
        },
    );
    Ok(bare(
        format!("Log {label} out"),
        vec![
            "The login in its folder goes; sessions on the account stop until it logs in again."
                .to_string(),
        ],
        format!("agentz_account_log_out:{agent_id}:{account}"),
        start,
    ))
}

/// Re-checks `account`'s recorded login until the session's agent reports it out, can't log it
/// out, or the wait runs out, then closes the session and answers.
fn wait_logged_out(
    server: &mut Server,
    agent_id: AgentId,
    account: AccountId,
    session: u64,
    polls_left: u32,
    finish: Finish,
) {
    let logged_out = server.accounts.get(&agent_id).logged_in(Some(account)) == Some(false);
    let result = if logged_out {
        Some(Ok(json!({"loggedOut": true})))
    } else {
        let refused = server
            .connection_thread(ConnectionId::LoginSession(session))
            .and_then(|thread| logout_failure(thread))
            .or_else(|| (polls_left == 0).then(|| "The account is still logged in.".to_string()));
        refused.map(|message| Err(failure("orchestration_error", message)))
    };
    if let Some(result) = result {
        server.run_catalog_request(Request::CloseLoginSession(session), move |server, _| {
            finish(server, result);
        });
        return;
    }
    server.spawn_then(tokio::time::sleep(LOGOUT_POLL), move |server, ()| {
        wait_logged_out(server, agent_id, account, session, polls_left - 1, finish);
    });
}

/// Why the session's agent won't log the account out, once it's known.
fn logout_failure(thread: &AgentThread) -> Option<String> {
    match thread.status() {
        ConnectionStatus::Failed(error) => Some(error.to_string()),
        ConnectionStatus::Connecting => None,
        _ if !thread.supports_logout() => {
            Some("The agent has no way to log out from here.".to_string())
        }
        _ => thread.auth_error().map(|error| error.to_string()),
    }
}

fn account_remove(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account_named(server, &agent_id, arguments)?;
    let label = account_label(server, &agent_id, account);
    Ok(bare(
        format!("Remove {label}"),
        vec![
            "Its folder — login, sessions and history — is deleted. Its threads stay, but can't continue; this can't be undone.".to_string(),
        ],
        format!("agentz_account_remove:{agent_id}:{account}"),
        request(
            Request::RemoveAccount {
                agent_id,
                account,
            },
            json!({"removed": account.0}),
        ),
    ))
}

/// Where the account-settings tools write: the account's own, or what the agent's accounts
/// share when `scope` is `"shared"` or no account is named.
enum SettingsTarget {
    Account(AccountId),
    Shared,
}

fn settings_target(
    server: &Server,
    agent_id: &AgentId,
    arguments: &Map<String, Value>,
) -> Result<SettingsTarget, Failure> {
    match arg::opt_text(arguments, "scope").as_deref() {
        None | Some("machine") => Ok(account(server, agent_id, arguments)?
            .map_or(SettingsTarget::Shared, SettingsTarget::Account)),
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
            account: Some(account),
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
    // Without a default they start in the mode picked last, so taking one away asks as well.
    let must_ask = is_mode(server, &agent_id, &config_id);
    let change = AgentSettingsChange::SetDefaultConfigOption { config_id, value };
    let mut action = bare(
        format!("Set {}'s defaults", server.agent_name(&agent_id)),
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

/// Whether an account that starts using Shared's defaults gets a mode with them: its default, or
/// the one picked last, which new threads start in without a default.
fn shared_has_mode(server: &Server, agent_id: &AgentId) -> bool {
    let accounts = server.accounts.get(agent_id);
    accounts.shared.as_ref().is_some_and(|shared| {
        shared.default_mode.is_some()
            || shared.last_mode.is_some()
            || shared
                .default_config_options
                .keys()
                .chain(shared.last_config_options.keys())
                .any(|config_id| is_mode(server, agent_id, config_id))
    })
}

/// Whether new threads on the account start in a mode that never asks: its own or Shared's
/// default, or the one picked last.
fn starts_never_asking(server: &Server, agent_id: &AgentId, account_id: AccountId) -> bool {
    let accounts = server.accounts.get(agent_id);
    let Some(account) = accounts.account(account_id) else {
        return false;
    };
    let defaults = accounts
        .with_shared(Some(account_id), account.settings.clone())
        .session_defaults();
    defaults
        .mode
        .is_some_and(|mode| agent_thread::never_asks(&mode.0))
        || defaults.config_options.iter().any(|(id, value)| {
            is_mode(server, agent_id, &id.0)
                && matches!(value, acp::SessionConfigOptionValue::ValueId { value }
                    if agent_thread::never_asks(&value.0))
        })
}

/// Whether the option is the agent's mode, how much it does without asking, or can be: one it
/// never listed.
fn is_mode(server: &Server, agent_id: &AgentId, config_id: &str) -> bool {
    // Its id alone tells, as some agents give it no category (`agent_thread`'s `is_mode_option`).
    if config_id == "mode" {
        return true;
    }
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
    let account = account_named(server, &agent_id, arguments)?;
    let models_value = arguments.get("models").cloned().unwrap_or(Value::Null);
    let models: Option<agentz_protocol::models::ModelPreferences> =
        serde_json::from_value(models_value)
            .map_err(|error| invalid(format!("models: {error}")))?;
    Ok(bare(
        format!("Set {}'s model preferences", server.agent_name(&agent_id)),
        Vec::new(),
        format!("agentz_account_models:{agent_id}"),
        request(
            settings_request(
                agent_id,
                SettingsTarget::Account(account),
                AgentSettingsChange::SetModels(models),
            ),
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
    // A secret isn't an agent's to take away. Added ones are the user's own answers, a literal
    // having been refused before (`reject_secrets`).
    if let Some(key) = remove.iter().find(|key| is_secret_named(key)) {
        return Err(failure(
            "capability_denied",
            format!(
                "{key} looks like a secret's name, which these tools don't take away. Ask the \
                 user to remove it in Settings, in the agent's Environment."
            ),
        ));
    }
    let added: Vec<&String> = add.keys().collect();
    let changes: Vec<String> = added
        .iter()
        .map(|key| format!("{key} set"))
        .chain(remove.iter().map(|key| format!("{key} removed")))
        .collect();
    let summary = format!("Change {}'s environment", server.agent_name(&agent_id));
    let refusal_target = format!("agentz_account_env:{agent_id}");
    // Merged and kept in one step, rather than sent as a request with the whole Environment: a
    // second call would read it before the first one's request was handled, and drop its
    // variables. It lands on the one the account runs with, Shared's where it uses that.
    let start: Start = Box::new(move |server, finish| {
        let change = move |env: &mut BTreeMap<String, String>| {
            for key in &remove {
                env.remove(key);
            }
            for (key, value) in &add {
                if let Some(value) = value.as_str() {
                    env.insert(key.clone(), value.to_string());
                }
            }
        };
        let accounts = server.accounts.get(&agent_id);
        let changed = match target {
            SettingsTarget::Account(id) if accounts.account(id).is_none() => {
                Err(anyhow::anyhow!("there's no such account"))
            }
            SettingsTarget::Account(account) => {
                server.change_account_choices(&agent_id, Some(account), |settings| {
                    change(&mut settings.env)
                });
                Ok(())
            }
            SettingsTarget::Shared => {
                let mut env = accounts.shared.map(|shared| shared.env).unwrap_or_default();
                change(&mut env);
                server
                    .account_request(Request::UpdateSharedAccountSettings {
                        agent_id,
                        change: AgentSettingsChange::SetEnv(env),
                    })
                    .map(|_| ())
            }
        };
        let result = changed
            .map(|()| json!({"env": true}))
            .map_err(|error| failure("orchestration_error", format!("{error:#}")));
        finish(server, result);
    });
    Ok(bare(
        summary,
        vec![changes.join(", ")],
        refusal_target,
        start,
    ))
}

fn account_use_shared(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account_named(server, &agent_id, arguments)?;
    let section = match arg::text(arguments, "section").as_str() {
        "defaults" => SharedAccountSection::Defaults,
        "environment" => SharedAccountSection::Environment,
        other => return Err(invalid(format!("section can't be {other}."))),
    };
    let on = arguments
        .get("on")
        .map(|value| value.as_bool().unwrap_or(true))
        .unwrap_or(true);
    let must_ask = on
        && matches!(section, SharedAccountSection::Defaults)
        && shared_has_mode(server, &agent_id);
    let mut action = bare(
        format!(
            "{} shared {} on {}",
            if on { "Use" } else { "Stop using" },
            arg::text(arguments, "section"),
            account_label(server, &agent_id, account)
        ),
        Vec::new(),
        format!("agentz_account_use_shared:{agent_id}:{account}"),
        request(
            Request::UseSharedAccountSettings {
                agent_id,
                account: Some(account),
                section,
                on,
            },
            json!({"useShared": on}),
        ),
    );
    action.must_ask = must_ask;
    Ok(action)
}
