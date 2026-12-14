//! The catalog's machines, sharing and sync: the Machines page's actions, Sharing's
//! network switches and devices, and account sync — `MachineCall`/`SyncCall` through the
//! app, `Request::Network`, `AccountSync` and `SetMachineIcon` here.

use serde_json::{Map, Value, json};

use agentz_protocol::MachineKind;
use agentz_protocol::account_sync::AccountSyncRequest;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::network::{DeviceId, NetworkRequest, NetworkResponse, NetworkSettings};
use agentz_protocol::setup::{AppCall, MachineCall, SyncCall};
use agentz_protocol::{Request, Response};

use super::{
    CatalogAction, Failure, Server, Start, Tool, Undo, arg, bare, failure, invalid, request,
    request_then, via_app,
};

/// The machines tools' [`CatalogAction`], or `None` for another area's.
pub(super) fn action(
    server: &Server,
    tool: &Tool,
    arguments: &Map<String, Value>,
) -> Option<Result<CatalogAction, Failure>> {
    match tool.name {
        "agentz_account_sync" => Some(account_sync(server, arguments)),
        "agentz_account_sync_remove" => Some(account_sync_remove(server, arguments)),
        "agentz_account_sync_route" => Some(account_sync_route(server, arguments)),
        "agentz_account_sync_now" => Some(account_sync_now(server, arguments)),
        "agentz_account_long_lived_login" => Some(account_long_lived_login(server, arguments)),
        "agentz_account_exit" => Some(account_exit(server, arguments)),
        "agentz_network_status" => Some(network_status()),
        "agentz_network_set" => Some(network_set(server, arguments)),
        "agentz_device_revoke" => Some(device_revoke(server, arguments)),
        "agentz_machine_revoke" => Some(machine_revoke(server, arguments)),
        "agentz_machine_list" => Some(machine_list()),
        "agentz_machine_add" => Some(machine_add(server, arguments)),
        "agentz_machine_edit" => Some(machine_edit(server, arguments)),
        "agentz_machine_remove" => Some(machine_remove(server, arguments)),
        "agentz_machine_retry" => Some(machine_retry(server, arguments)),
        "agentz_machine_keep_running" => Some(machine_keep_running(server, arguments)),
        "agentz_machine_update_server" => Some(machine_update_server(server, arguments)),
        "agentz_machine_update_all" => Some(machine_update_all()),
        "agentz_machine_restart" => Some(machine_restart(server, arguments)),
        "agentz_machine_icon" => Some(machine_icon(server, arguments)),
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

/// The account `account` names, required on the sync tools.
fn account(
    server: &Server,
    agent_id: &AgentId,
    arguments: &Map<String, Value>,
) -> Result<AccountId, Failure> {
    let account = arg::account(arguments, "account")?
        .ok_or_else(|| invalid("account must name one of the agent's accounts, a number."))?;
    if server.accounts.get(agent_id).account(account).is_some() {
        Ok(account)
    } else {
        Err(invalid(format!(
            "There's no account {account} on {agent_id}."
        )))
    }
}

/// `machine`, the label the peers and the app call a machine by.
fn machine(arguments: &Map<String, Value>) -> Result<String, Failure> {
    let machine = arg::text(arguments, "machine");
    if machine.is_empty() {
        Err(invalid("machine can't be empty."))
    } else {
        Ok(machine)
    }
}

/// Whether the account may be a sync source: its agent's login syncs at all (Antigravity's
/// never does), and the account's login here, not one synced to it.
fn syncable(server: &Server, agent_id: &AgentId, account: AccountId) -> Result<(), Failure> {
    let accounts = server.accounts.get(agent_id);
    let Some(found) = accounts.account(account) else {
        return Err(invalid(format!(
            "There's no account {account} on {agent_id}."
        )));
    };
    if found.synced_from.is_some() {
        return Err(invalid(format!(
            "{agent_id}'s account {account} is synced from another machine; sync the source's."
        )));
    }
    let can_sync = server
        .account_support(agent_id)
        .is_some_and(|support| support.login_sync.syncs(found.logs_in_with_key));
    if !can_sync {
        return Err(invalid(format!(
            "{agent_id}'s login can't sync to another machine."
        )));
    }
    Ok(())
}

fn account_sync(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account(server, &agent_id, arguments)?;
    syncable(server, &agent_id, account)?;
    let machine = machine(arguments)?;
    let route = arg::boolean(arguments, "routeThroughSource");
    Ok(via_app(
        format!("Sync {agent_id}'s account {account} to {machine}"),
        vec![format!(
            "The account's login is pushed to {machine}, where it signs {agent_id} in; a token for it is kept in the account's folder here."
        )],
        format!("agentz_account_sync:{agent_id}:{account}:{machine}"),
        AppCall::Sync(SyncCall::AddTarget {
            agent_id: agent_id.clone(),
            account,
            machine: machine.clone(),
            route_through_source: route,
        }),
        None,
    ))
}

fn account_sync_remove(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account(server, &agent_id, arguments)?;
    let machine = machine(arguments)?;
    Ok(via_app(
        format!("Stop syncing {agent_id}'s account {account} to {machine}"),
        vec![format!(
            "Its token stops working and the synced login is pulled off {machine}."
        )],
        format!("agentz_account_sync_remove:{agent_id}:{account}:{machine}"),
        AppCall::Sync(SyncCall::RemoveTarget {
            agent_id: agent_id.clone(),
            account,
            machine: machine.clone(),
        }),
        None,
    ))
}

fn account_sync_route(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account(server, &agent_id, arguments)?;
    let machine = machine(arguments)?;
    let on = arg::boolean(arguments, "on");
    Ok(via_app(
        format!(
            "{} routing {agent_id}'s account {account} through this machine on {machine}",
            if on { "Start" } else { "Stop" }
        ),
        Vec::new(),
        format!("agentz_account_sync_route:{agent_id}:{account}:{machine}"),
        AppCall::Sync(SyncCall::SetRoute {
            agent_id: agent_id.clone(),
            account,
            machine: machine.clone(),
            on,
        }),
        None,
    ))
}

fn account_sync_now(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account(server, &agent_id, arguments)?;
    syncable(server, &agent_id, account)?;
    let machine = arg::opt_text(arguments, "machine");
    Ok(via_app(
        format!("Sync {agent_id}'s account {account} now"),
        Vec::new(),
        format!("agentz_account_sync_now:{agent_id}:{account}:{machine:?}"),
        AppCall::Sync(SyncCall::SyncNow {
            agent_id: agent_id.clone(),
            account,
            machine,
        }),
        None,
    ))
}

fn account_long_lived_login(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account(server, &agent_id, arguments)?;
    Ok(bare(
        format!("Make {agent_id}'s account {account} a long-lived login"),
        vec![
            "The account's `claude setup-token` runs in a terminal whose browser approval is the only step left to you.".to_string(),
        ],
        format!("agentz_account_long_lived_login:{agent_id}:{account}"),
        request(
            Request::AccountSync(AccountSyncRequest::MakeLongLivedLogin {
                agent_id: agent_id.clone(),
                account,
            }),
            json!({"started": true}),
        ),
        Undo::None,
    ))
}

fn account_exit(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account(server, &agent_id, arguments)?;
    let exit = arg::opt_text(arguments, "exit");
    Ok(via_app(
        match &exit {
            Some(machine) => {
                format!("Route {agent_id}'s account {account} through {machine}")
            }
            None => format!("Route {agent_id}'s account {account} directly"),
        },
        vec![match &exit {
            Some(machine) => format!(
                "The account's agents and usage reads reach the vendor's hosts through {machine}'s exit, and its agents restart on it."
            ),
            None => "The account's agents reach the vendor's hosts directly.".to_string(),
        }],
        format!("agentz_account_exit:{agent_id}:{account}:{exit:?}"),
        AppCall::Sync(SyncCall::SetExit {
            agent_id: agent_id.clone(),
            account,
            exit,
        }),
        None,
    ))
}

fn network_status() -> Result<CatalogAction, Failure> {
    Ok(bare(
        String::new(),
        Vec::new(),
        String::new(),
        request_then(
            Request::Network(NetworkRequest::Status),
            |server, result, finish| {
                finish(
                    server,
                    match result {
                        Ok(Response::Network(NetworkResponse::Status(status))) => Ok(json!({
                            "settings": {
                                "thisNetwork": status.settings.this_network,
                                "tailscale": status.settings.tailscale,
                                "browsers": status.settings.browsers,
                                "trustTailscale": status.settings.trust_tailscale,
                                "httpsExit": status.settings.https_exit,
                            },
                            "port": status.port,
                            "addresses": status.addresses,
                            "error": status.error,
                            "devices": status
                                .devices
                                .iter()
                                .map(|device| json!({"id": device.id.0, "name": device.name}))
                                .collect::<Vec<_>>(),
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

/// The switches a `network_set` call turns, named as the schema names them.
const SWITCHES: [(&str, &str); 5] = [
    ("thisNetwork", "This network listens"),
    ("tailscale", "Tailscale listens"),
    ("browsers", "Browsers can pair"),
    (
        "trustTailscale",
        "Tailscale devices of yours come in without a code",
    ),
    (
        "httpsExit",
        "Agent HTTPS exit — other machines' agents reach their vendors through this one",
    ),
];

/// The call's switches applied over `current`, which may be newer than the card's read.
fn settings_with(arguments: &Map<String, Value>, current: &NetworkSettings) -> NetworkSettings {
    NetworkSettings {
        this_network: arguments
            .get("thisNetwork")
            .and_then(Value::as_bool)
            .unwrap_or(current.this_network),
        tailscale: arguments
            .get("tailscale")
            .and_then(Value::as_bool)
            .unwrap_or(current.tailscale),
        browsers: arguments
            .get("browsers")
            .and_then(Value::as_bool)
            .unwrap_or(current.browsers),
        trust_tailscale: arguments
            .get("trustTailscale")
            .and_then(Value::as_bool)
            .unwrap_or(current.trust_tailscale),
        https_exit: arguments
            .get("httpsExit")
            .and_then(Value::as_bool)
            .unwrap_or(current.https_exit),
    }
}

fn network_set(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    // Every switch the call leaves out keeps what the machine has — read the status first.
    let current: NetworkSettings = server.network.status().settings;
    let settings = settings_with(arguments, &current);
    if settings == current {
        return Err(invalid("Nothing changes: give a switch to turn."));
    }
    // The card spells out exactly what turns on or off.
    let mut lines = Vec::new();
    for (key, name) in SWITCHES {
        let (before, after) = (current_field(&current, key), current_field(&settings, key));
        if before != after {
            lines.push(format!("{name}: {}", if after { "on" } else { "off" }));
        }
    }
    let undo = Undo::Call {
        name: "agentz_network_set",
        arguments: Map::from_iter([
            ("thisNetwork".to_string(), json!(current.this_network)),
            ("tailscale".to_string(), json!(current.tailscale)),
            ("browsers".to_string(), json!(current.browsers)),
            ("trustTailscale".to_string(), json!(current.trust_tailscale)),
            ("httpsExit".to_string(), json!(current.https_exit)),
        ]),
    };
    let arguments = arguments.clone();
    // The switches land on the status as it is when the call runs — a card answered late
    // doesn't roll back what the user changed meanwhile.
    let start: Start = Box::new(move |server, finish| {
        let settings = settings_with(&arguments, &server.network.status().settings);
        server.run_catalog_request(
            Request::Network(NetworkRequest::Set(settings)),
            move |server, result| {
                finish(
                    server,
                    match result {
                        Ok(Response::Network(NetworkResponse::Status(_))) | Ok(Response::Ok) => {
                            Ok(json!({"set": true}))
                        }
                        Ok(_) => Err(failure(
                            "orchestration_error",
                            "unexpected response".to_string(),
                        )),
                        Err(error) => Err(failure("orchestration_error", error.to_string())),
                    },
                );
            },
        );
    });
    Ok(bare(
        "Change this machine's Sharing".to_string(),
        lines,
        "agentz_network_set".to_string(),
        start,
        undo,
    ))
}

fn current_field(settings: &NetworkSettings, key: &str) -> bool {
    match key {
        "thisNetwork" => settings.this_network,
        "tailscale" => settings.tailscale,
        "browsers" => settings.browsers,
        "trustTailscale" => settings.trust_tailscale,
        "httpsExit" => settings.https_exit,
        _ => false,
    }
}

fn device_revoke(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let id = arg::text(arguments, "deviceId");
    let status = server.network.status();
    if !status.devices.iter().any(|device| device.id.0 == id) {
        return Err(invalid(format!("There's no device {id}.")));
    }
    Ok(bare(
        format!("Revoke the device {id}"),
        vec!["Its connections close and it can't come back without pairing again.".to_string()],
        format!("agentz_device_revoke:{id}"),
        request(
            Request::Network(NetworkRequest::Revoke(DeviceId(id.clone()))),
            json!({"revoked": id}),
        ),
        Undo::None,
    ))
}

fn machine_revoke(
    _server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let machine = machine(arguments)?;
    Ok(via_app(
        format!("Revoke {machine}"),
        vec![format!(
            "Every account synced to {machine} stops syncing and its logins there are pulled; its Agent HTTPS exit credential here goes too."
        )],
        format!("agentz_machine_revoke:{machine}"),
        AppCall::Sync(SyncCall::RevokeMachine {
            machine: machine.clone(),
        }),
        None,
    ))
}

fn machine_list() -> Result<CatalogAction, Failure> {
    Ok(via_app(
        String::new(),
        Vec::new(),
        String::new(),
        AppCall::Machine(MachineCall::List),
        None,
    ))
}

fn machine_add(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let ssh = arg::text(arguments, "target");
    let label = arg::opt_text(arguments, "label");
    let on = arguments
        .get("on")
        .map(|value| value.as_bool().unwrap_or(true))
        .unwrap_or(true);
    let _ = server;
    Ok(via_app(
        format!("Add the machine {}", label.as_deref().unwrap_or(&ssh)),
        vec![format!(
            "agentZ reaches it over SSH at {ssh}; its server is installed there and paired."
        )],
        format!("agentz_machine_add:{ssh}"),
        AppCall::Machine(MachineCall::Add {
            ssh_target: ssh,
            label,
            on,
        }),
        None,
    ))
}

fn machine_edit(
    _server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let machine = machine(arguments)?;
    let label = arg::opt_text(arguments, "label");
    let ssh = arg::opt_text(arguments, "target");
    let enabled = arguments.get("enabled").and_then(Value::as_bool);
    Ok(via_app(
        format!("Edit the machine {machine}"),
        Vec::new(),
        format!("agentz_machine_edit:{machine}"),
        AppCall::Machine(MachineCall::Edit {
            machine,
            label,
            ssh_target: ssh,
            enabled,
        }),
        None,
    ))
}

fn machine_remove(
    _server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let machine = machine(arguments)?;
    Ok(via_app(
        format!("Remove the machine {machine}"),
        vec![format!(
            "The app stops connecting to it and its synced logins are pulled."
        )],
        format!("agentz_machine_remove:{machine}"),
        AppCall::Machine(MachineCall::Remove {
            machine: machine.clone(),
        }),
        None,
    ))
}

fn machine_retry(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let machine = machine(arguments)?;
    let mut action = via_app(
        format!("Retry {machine}'s connection"),
        Vec::new(),
        format!("agentz_machine_retry:{machine}"),
        AppCall::Machine(MachineCall::Retry {
            machine: machine.clone(),
        }),
        None,
    );
    // Reaching another machine's connection always asks, the Runs tier notwithstanding.
    action.must_ask = server.is_other_machine(&machine);
    Ok(action)
}

fn machine_keep_running(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let machine = machine(arguments)?;
    let on = arg::boolean(arguments, "on");
    let _ = server;
    Ok(via_app(
        format!(
            "{} {machine}'s agentZ server running when the app is closed",
            if on { "Keep" } else { "Stop keeping" }
        ),
        vec![format!(
            "The machine's login service {} — its server starts on boot and stays up.",
            if on { "is installed" } else { "is removed" }
        )],
        format!("agentz_machine_keep_running:{machine}"),
        AppCall::Machine(MachineCall::KeepRunning {
            machine: machine.clone(),
            on,
        }),
        None,
    ))
}

fn machine_update_server(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let machine = machine(arguments)?;
    let mut action = via_app(
        format!("Update {machine}'s server"),
        vec![
            "The server restarts on the newest version; running turns continue after.".to_string(),
        ],
        format!("agentz_machine_update_server:{machine}"),
        AppCall::Machine(MachineCall::UpdateServer {
            machine: machine.clone(),
        }),
        None,
    );
    action.must_ask = server.is_other_machine(&machine);
    Ok(action)
}

fn machine_update_all() -> Result<CatalogAction, Failure> {
    let mut action = via_app(
        "Update every machine's server".to_string(),
        vec!["Each restarts on the app's version; running turns continue after.".to_string()],
        "agentz_machine_update_all".to_string(),
        AppCall::Machine(MachineCall::UpdateAll),
        None,
    );
    // Every machine it reaches restarts — always confirmed, the Runs tier notwithstanding.
    action.must_ask = true;
    Ok(action)
}

fn machine_restart(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let machine = machine(arguments)?;
    let _ = server;
    Ok(via_app(
        format!("Restart {machine}'s server"),
        vec!["Its turns stop and continue once it's back.".to_string()],
        format!("agentz_machine_restart:{machine}"),
        AppCall::Machine(MachineCall::Restart {
            machine: machine.clone(),
        }),
        None,
    ))
}

fn machine_icon(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let icon = match arg::opt_text(arguments, "icon").as_deref() {
        None | Some("") | Some("none") => None,
        Some("server") => Some(MachineKind::Server),
        Some("cloud") => Some(MachineKind::Cloud),
        Some("linux") => Some(MachineKind::Linux),
        Some("desktop") => Some(MachineKind::Desktop),
        Some("laptop") => Some(MachineKind::Laptop),
        Some("mac_mini") | Some("macmini") => Some(MachineKind::MacMini),
        Some("mac_studio") | Some("macstudio") => Some(MachineKind::MacStudio),
        Some(other) => return Err(invalid(format!("icon can't be {other}."))),
    };
    let previous = server.machine_icon.chosen.clone();
    Ok(bare(
        "Set this machine's icon".to_string(),
        Vec::new(),
        "agentz_machine_icon".to_string(),
        request(Request::SetMachineIcon(icon), json!({"set": true})),
        Undo::Call {
            name: "agentz_machine_icon",
            arguments: Map::from_iter([(
                "icon".to_string(),
                serde_json::to_value(previous).unwrap_or_default(),
            )]),
        },
    ))
}
