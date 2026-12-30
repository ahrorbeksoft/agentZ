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

use super::accounts::account_label;
use super::{
    CatalogAction, Failure, Server, Start, Tool, agent, answered, arg, bare, invalid, request,
    via_app,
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
        "agentz_machine_revoke" => Some(machine_revoke(arguments)),
        "agentz_machine_list" => Some(machine_list()),
        "agentz_machine_add" => Some(machine_add(arguments)),
        "agentz_machine_edit" => Some(machine_edit(arguments)),
        "agentz_machine_remove" => Some(machine_remove(arguments)),
        "agentz_machine_retry" => Some(machine_retry(server, arguments)),
        "agentz_machine_keep_running" => Some(machine_keep_running(arguments)),
        "agentz_machine_update_server" => Some(machine_update_server(server, arguments)),
        "agentz_machine_update_all" => Some(machine_update_all()),
        "agentz_machine_restart" => Some(machine_restart(arguments)),
        "agentz_machine_icon" => Some(machine_icon(arguments)),
        _ => None,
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
        format!(
            "Sync {} to {machine}",
            account_label(server, &agent_id, account)
        ),
        vec![format!(
            "The account's login is pushed to {machine}, where it signs {} in; a token for it is kept in the account's folder here.",
            server.agent_name(&agent_id)
        )],
        format!("agentz_account_sync:{agent_id}:{account}:{machine}"),
        AppCall::Sync(SyncCall::AddTarget {
            agent_id,
            account,
            machine,
            route_through_source: route,
        }),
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
        format!(
            "Stop syncing {} to {machine}",
            account_label(server, &agent_id, account)
        ),
        vec![format!(
            "Its token stops working and the synced login is pulled off {machine}."
        )],
        format!("agentz_account_sync_remove:{agent_id}:{account}:{machine}"),
        AppCall::Sync(SyncCall::RemoveTarget {
            agent_id,
            account,
            machine,
        }),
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
            "{} routing {} through this machine on {machine}",
            if on { "Start" } else { "Stop" },
            account_label(server, &agent_id, account)
        ),
        Vec::new(),
        format!("agentz_account_sync_route:{agent_id}:{account}:{machine}"),
        AppCall::Sync(SyncCall::SetRoute {
            agent_id,
            account,
            machine,
            on,
        }),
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
        format!("Sync {} now", account_label(server, &agent_id, account)),
        Vec::new(),
        format!("agentz_account_sync_now:{agent_id}:{account}:{machine:?}"),
        AppCall::Sync(SyncCall::SyncNow {
            agent_id,
            account,
            machine,
        }),
    ))
}

fn account_long_lived_login(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account(server, &agent_id, arguments)?;
    Ok(bare(
        format!(
            "Make a long-lived login for {}",
            account_label(server, &agent_id, account)
        ),
        vec![
            "The account's `claude setup-token` runs in a terminal whose browser approval is the only step left to you.".to_string(),
        ],
        format!("agentz_account_long_lived_login:{agent_id}:{account}"),
        request(
            Request::AccountSync(AccountSyncRequest::MakeLongLivedLogin {
                agent_id,
                account,
            }),
            json!({"started": true}),
        ),
    ))
}

fn account_exit(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let agent_id = agent(server, arguments)?;
    let account = account(server, &agent_id, arguments)?;
    let exit = arg::opt_text(arguments, "exit");
    let label = account_label(server, &agent_id, account);
    Ok(via_app(
        match &exit {
            Some(machine) => format!("Route {label} through {machine}"),
            None => format!("Route {label} directly"),
        },
        vec![match &exit {
            Some(machine) => format!(
                "The account's agents and usage reads reach the vendor's hosts through {machine}'s exit, and its agents restart on it."
            ),
            None => "The account's agents reach the vendor's hosts directly.".to_string(),
        }],
        format!("agentz_account_exit:{agent_id}:{account}:{exit:?}"),
        AppCall::Sync(SyncCall::SetExit {
            agent_id,
            account,
            exit,
        }),
    ))
}

fn network_status() -> Result<CatalogAction, Failure> {
    Ok(bare(
        String::new(),
        Vec::new(),
        String::new(),
        answered(
            Request::Network(NetworkRequest::Status),
            |_, response| match response {
                Response::Network(NetworkResponse::Status(status)) => Some(json!({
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
                _ => None,
            },
        ),
    ))
}

/// The switch `network_set` turns, as its cards name it.
pub(super) const HTTPS_EXIT: &str =
    "Agent HTTPS exit — other machines' agents reach their vendors through this one";

fn network_set(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let Some(on) = arguments.get("httpsExit").and_then(Value::as_bool) else {
        return Err(invalid("Give httpsExit, true or false."));
    };
    if server.network.status().settings.https_exit == on {
        return Err(invalid(&format!(
            "The Agent HTTPS exit is {} already.",
            if on { "on" } else { "off" }
        )));
    }
    let lines = vec![format!("{HTTPS_EXIT}: {}", if on { "on" } else { "off" })];
    let start: Start = Box::new(move |server, finish| {
        let settings = NetworkSettings {
            https_exit: on,
            ..server.network.status().settings
        };
        let set = Request::Network(NetworkRequest::Set(settings));
        answered(set, |_, response| {
            matches!(
                response,
                Response::Network(NetworkResponse::Status(_)) | Response::Ok
            )
            .then(|| json!({"set": true}))
        })(server, finish);
    });
    Ok(bare(
        "Change this machine's Sharing".to_string(),
        lines,
        "agentz_network_set".to_string(),
        start,
    ))
}

fn device_revoke(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let id = arg::text(arguments, "deviceId");
    let status = server.network.status();
    let Some(device) = status.devices.iter().find(|device| device.id.0 == id) else {
        return Err(invalid(format!("There's no device {id}.")));
    };
    Ok(bare(
        format!("Revoke the device {}", device.name),
        vec!["Its connections close and it can't come back without pairing again.".to_string()],
        format!("agentz_device_revoke:{id}"),
        request(
            Request::Network(NetworkRequest::Revoke(DeviceId(id.clone()))),
            json!({"revoked": id, "name": device.name}),
        ),
    ))
}

fn machine_revoke(arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let machine = machine(arguments)?;
    Ok(via_app(
        format!("Revoke {machine}"),
        vec![format!(
            "Every account synced to {machine} stops syncing and its logins there are pulled; its Agent HTTPS exit credential here goes too."
        )],
        format!("agentz_machine_revoke:{machine}"),
        AppCall::Sync(SyncCall::RevokeMachine { machine }),
    ))
}

fn machine_list() -> Result<CatalogAction, Failure> {
    Ok(via_app(
        String::new(),
        Vec::new(),
        String::new(),
        AppCall::Machine(MachineCall::List),
    ))
}

fn machine_add(arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let ssh = arg::text(arguments, "target");
    let label = arg::opt_text(arguments, "label");
    let on = arguments
        .get("on")
        .map(|value| value.as_bool().unwrap_or(true))
        .unwrap_or(true);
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
    ))
}

fn machine_edit(arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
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
    ))
}

fn machine_remove(arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let machine = machine(arguments)?;
    Ok(via_app(
        format!("Remove the machine {machine}"),
        vec!["The app stops connecting to it and its synced logins are pulled.".to_string()],
        format!("agentz_machine_remove:{machine}"),
        AppCall::Machine(MachineCall::Remove { machine }),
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
    );
    // Reaching another machine's connection always asks, the Runs tier notwithstanding.
    action.must_ask = server.is_other_machine(&machine);
    Ok(action)
}

fn machine_keep_running(arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let machine = machine(arguments)?;
    let on = arg::boolean(arguments, "on");
    Ok(via_app(
        format!(
            "{} {machine}'s agentZ server running when the app is closed",
            if on { "Keep" } else { "Stop keeping" }
        ),
        vec![
            if on {
                "The machine's login service is installed: its server starts on boot and stays up."
            } else {
                "The machine's login service is removed: its server no longer starts on boot."
            }
            .to_string(),
        ],
        format!("agentz_machine_keep_running:{machine}"),
        AppCall::Machine(MachineCall::KeepRunning { machine, on }),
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
    );
    // Every machine it reaches restarts — always confirmed, the Runs tier notwithstanding.
    action.must_ask = true;
    Ok(action)
}

fn machine_restart(arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let machine = machine(arguments)?;
    Ok(via_app(
        format!("Restart {machine}'s server"),
        vec!["Its turns stop and continue once it's back.".to_string()],
        format!("agentz_machine_restart:{machine}"),
        AppCall::Machine(MachineCall::Restart { machine }),
    ))
}

fn machine_icon(arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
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
    Ok(bare(
        "Set this machine's icon".to_string(),
        Vec::new(),
        "agentz_machine_icon".to_string(),
        request(Request::SetMachineIcon(icon), json!({"set": true})),
    ))
}
