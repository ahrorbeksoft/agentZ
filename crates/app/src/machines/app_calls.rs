//! The catalog's calls to the app ([`Event::AppCall`]): what a machine's server can't do
//! itself — the app's own settings, the machines list, Shared's values, and the account-sync
//! and exit flows that cross machines — plus catalog calls for another machine, which the
//! asking server's card already approved. Every call is answered to the server it came from
//! with [`Request::AppCallResult`]; nobody else may send it.

use agentz_protocol::account_sync::AccountSyncRequest;
use agentz_protocol::mcp_servers::mcp_summary;
use agentz_protocol::setup::{AppCall, MachineCall, SharedCall, SyncCall, ThreadCall, ToolOrigin};
use agentz_protocol::{Request, ToolResult};
use anyhow::{Context as _, Result, anyhow, bail};
use gpui::{App, Context, Entity};
use serde_json::{Value, json};
use util::ResultExt as _;

use crate::app_settings::AppSettingsStore;
use crate::boot_service::{self, ServiceHost};
use crate::server_client::ServerClient;
use crate::shared_settings::{self, SharedSection};

use super::{MachineId, Machines};

mod settings;

use settings::{get_setting, set_setting};

impl Machines {
    /// Runs the server's call and answers it. The catalog asks for changes first — a call
    /// here is the approved work itself.
    pub(super) fn app_call(
        &mut self,
        source: Entity<ServerClient>,
        call_id: u64,
        call: AppCall,
        from: ToolOrigin,
        cx: &mut Context<Self>,
    ) {
        match call {
            AppCall::GetSetting { key } => {
                let result = get_setting(&key, cx);
                answer(&source, call_id, result, cx);
            }
            AppCall::SetSetting { key, value } => {
                let result = set_setting(&key, value, cx);
                answer(&source, call_id, result, cx);
            }
            AppCall::Machine(call) => self.machine_call(&source, call_id, call, cx),
            AppCall::Shared(call) => self.shared_call(&source, call_id, call, cx),
            AppCall::Sync(call) => self.sync_call(&source, call_id, call, cx),
            AppCall::Threads(call) => {
                let result = self.thread_call(&source, call, cx);
                answer(&source, call_id, result, cx);
            }
            AppCall::Remote {
                machine,
                name,
                arguments,
            } => self.remote_call(&source, call_id, machine, name, arguments, from, cx),
        }
    }

    /// A thread's app-side state on the asking machine's own project store.
    fn thread_call(
        &self,
        source: &Entity<ServerClient>,
        call: ThreadCall,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        match call {
            ThreadCall::MarkUnread { thread_id } => {
                let machine = source.read(cx).machine();
                let Some(projects) = self.projects(machine, cx) else {
                    bail!("there's no project store for that machine");
                };
                projects.update(cx, |projects, cx| {
                    if !projects.can_mark_unread(thread_id) {
                        bail!("the thread can't be marked unread");
                    }
                    projects.mark_unread(thread_id, cx);
                    Ok(json!({"markedUnread": thread_id.0}))
                })
            }
        }
    }

    /// A Machines page action.
    fn machine_call(
        &mut self,
        source: &Entity<ServerClient>,
        call_id: u64,
        call: MachineCall,
        cx: &mut Context<Self>,
    ) {
        match call {
            MachineCall::List => {
                let settings = AppSettingsStore::global(cx).read(cx).settings().clone();
                let machines: Vec<Value> = settings
                    .machines
                    .iter()
                    .map(|profile| {
                        let machine = MachineId::Remote(profile.id);
                        json!({
                            "id": profile.id,
                            "name": profile.display_label(),
                            "label": profile.label,
                            "target": ssh_target_public(&profile.target),
                            "enabled": profile.enabled,
                            "online": self.client(machine, cx).is_some_and(|client| client.read(cx).is_online()),
                        })
                    })
                    .collect();
                answer(source, call_id, Ok(json!({"machines": machines})), cx);
            }
            MachineCall::Add {
                ssh_target,
                label,
                on,
            } => {
                let result = (|| {
                    validate_ssh_target(&ssh_target).context("the SSH target isn't valid")?;
                    if AppSettingsStore::global(cx)
                        .read(cx)
                        .settings()
                        .machines
                        .iter()
                        .any(|profile| profile.target == ssh_target)
                    {
                        bail!("{ssh_target} is already saved");
                    }
                    let mut added = 0;
                    AppSettingsStore::global(cx).update(cx, |store, cx| {
                        store.update(
                            |settings| {
                                added = settings.add_machine(
                                    label.clone().unwrap_or_default(),
                                    ssh_target.clone(),
                                );
                                if !on
                                    && let Some(profile) = settings
                                        .machines
                                        .iter_mut()
                                        .find(|profile| profile.id == added)
                                {
                                    profile.enabled = false;
                                }
                            },
                            cx,
                        )
                    });
                    Ok(json!({"added": added}))
                })();
                answer(source, call_id, result, cx);
            }
            MachineCall::Edit {
                machine,
                label,
                ssh_target,
                enabled,
            } => {
                let result = (|| {
                    if let Some(target) = &ssh_target {
                        validate_ssh_target(target).context("the SSH target isn't valid")?;
                    }
                    let id = self.profile_id_named(&machine, cx)?;
                    AppSettingsStore::global(cx).update(cx, |store, cx| {
                        store.update(
                            |settings| {
                                if let Some(profile) = settings
                                    .machines
                                    .iter_mut()
                                    .find(|profile| profile.id == id)
                                {
                                    if let Some(label) = &label {
                                        profile.label = label.clone();
                                    }
                                    if let Some(target) = &ssh_target {
                                        profile.target = target.clone();
                                    }
                                    if let Some(enabled) = enabled {
                                        profile.enabled = enabled;
                                    }
                                }
                            },
                            cx,
                        )
                    });
                    Ok(json!({"edited": id}))
                })();
                answer(source, call_id, result, cx);
            }
            MachineCall::Remove { machine } => {
                let result = self.profile_id_named(&machine, cx).map(|id| {
                    AppSettingsStore::global(cx).update(cx, |store, cx| {
                        store.update(
                            |settings| {
                                #[cfg(target_family = "wasm")]
                                if let Some(profile) =
                                    settings.machines.iter().find(|profile| profile.id == id)
                                {
                                    for address in &profile.addresses {
                                        crate::web_storage::forget_token(address).log_err();
                                    }
                                }
                                settings.machines.retain(|profile| profile.id != id)
                            },
                            cx,
                        )
                    });
                    json!({"removed": id})
                });
                answer(source, call_id, result, cx);
            }
            MachineCall::Retry { machine } => {
                let result = self.client_named(&machine, cx).map(|client| {
                    client.update(cx, |client, _| client.retry());
                    json!({"retrying": machine})
                });
                answer(source, call_id, result, cx);
            }
            MachineCall::KeepRunning { machine, on } => {
                let host = match self.service_host_named(&machine, cx) {
                    Ok(host) => host,
                    Err(error) => return answer(source, call_id, Err(error), cx),
                };
                let set = boot_service::set(host, on, cx);
                let source = source.clone();
                cx.spawn(async move |_, cx| {
                    let result = set
                        .await
                        .map(|status| json!({"keepRunning": status.installed}));
                    answer_task(&source, call_id, result, cx);
                })
                .detach();
            }
            MachineCall::UpdateServer { machine } => {
                let client = match self.client_named(&machine, cx) {
                    Ok(client) => client,
                    Err(error) => return answer(source, call_id, Err(error), cx),
                };
                let update = client.read(cx).update_server(false, cx);
                let source = source.clone();
                cx.spawn(async move |_, cx| {
                    let result = update.await.map(|_| json!({"updated": machine}));
                    answer_task(&source, call_id, result, cx);
                })
                .detach();
            }
            MachineCall::UpdateAll => {
                let updates: Vec<(String, _)> = self
                    .clients()
                    .iter()
                    .filter(|client| {
                        let client = client.read(cx);
                        client.can_update_server()
                    })
                    .map(|client| {
                        (
                            client.read(cx).label().to_string(),
                            client.read(cx).update_server(false, cx),
                        )
                    })
                    .collect();
                let source = source.clone();
                cx.spawn(async move |_, cx| {
                    let mut updated = Vec::new();
                    let mut failed = Vec::new();
                    for (name, update) in updates {
                        match update.await {
                            Ok(_) => updated.push(name),
                            Err(error) => failed.push(format!("{name}: {error:#}")),
                        }
                    }
                    let result = if failed.is_empty() {
                        Ok(json!({"updated": updated}))
                    } else {
                        Err(anyhow!("{}", failed.join("; ")))
                    };
                    answer_task(&source, call_id, result, cx);
                })
                .detach();
            }
            MachineCall::Restart { machine } => {
                let result = self.client_named(&machine, cx).map(|client| {
                    client.read(cx).restart_server(cx);
                    json!({"restarting": machine})
                });
                answer(source, call_id, result, cx);
            }
        }
    }

    /// One of Shared's values, kept in `AppSettings.shared`: the settings update pushes it
    /// to the machines that follow Shared, as a Settings › Shared edit does.
    fn shared_call(
        &mut self,
        source: &Entity<ServerClient>,
        call_id: u64,
        call: SharedCall,
        cx: &mut Context<Self>,
    ) {
        match call {
            SharedCall::ListSkills => {
                let shared = &AppSettingsStore::global(cx).read(cx).settings().shared;
                let skills: Vec<Value> = shared
                    .skills
                    .iter()
                    .map(|skill| {
                        json!({
                            "name": skill.name,
                            "description": skill.description,
                            "revision": skill.revision,
                        })
                    })
                    .collect();
                answer(source, call_id, Ok(json!({"skills": skills})), cx);
            }
            SharedCall::ListMcpServers => {
                let shared = &AppSettingsStore::global(cx).read(cx).settings().shared;
                let servers: Vec<Value> = shared.mcp_servers.iter().map(mcp_summary).collect();
                answer(source, call_id, Ok(json!({"mcpServers": servers})), cx);
            }
            SharedCall::GetTitleGeneration => {
                let shared = &AppSettingsStore::global(cx).read(cx).settings().shared;
                answer(
                    source,
                    call_id,
                    Ok(json!({"titleGeneration": shared.title_generation})),
                    cx,
                );
            }
            SharedCall::GetCleanupRules => {
                let shared = &AppSettingsStore::global(cx).read(cx).settings().shared;
                answer(
                    source,
                    call_id,
                    Ok(json!({"cleanupRules": shared.cleanup_rules})),
                    cx,
                );
            }
            SharedCall::CreateSkill {
                name,
                description,
                body,
            } => {
                let task = shared_settings::skill_files::create(&name, &description, &body, cx);
                let source = source.clone();
                cx.spawn(async move |_, cx| {
                    let result = task.await.map(|skill| {
                        let name = skill.name.clone();
                        cx.update(|cx| update_shared(|shared| shared.put_skill(skill), cx));
                        json!({"created": name})
                    });
                    answer_task(&source, call_id, result, cx);
                })
                .detach();
            }
            SharedCall::AddSkill { files } => {
                let task = shared_settings::skill_files::add(files, cx);
                let source = source.clone();
                cx.spawn(async move |_, cx| {
                    let result = task.await.map(|skill| {
                        let name = skill.name.clone();
                        cx.update(|cx| update_shared(|shared| shared.put_skill(skill), cx));
                        json!({"added": name})
                    });
                    answer_task(&source, call_id, result, cx);
                })
                .detach();
            }
            SharedCall::DeleteSkill { name } => {
                let task = shared_settings::skill_files::delete(name.clone(), cx);
                let source = source.clone();
                cx.spawn(async move |_, cx| {
                    let result = task.await.map(|()| {
                        let deleted = name.clone();
                        cx.update(|cx| {
                            update_shared(
                                move |shared| shared.skills.retain(|skill| skill.name != name),
                                cx,
                            )
                        });
                        json!({"deleted": deleted})
                    });
                    answer_task(&source, call_id, result, cx);
                })
                .detach();
            }
            call => {
                let result = self.shared_call_sync(call, cx);
                answer(source, call_id, result, cx);
            }
        }
    }

    /// The `SharedCall`s a settings update alone settles.
    fn shared_call_sync(&mut self, call: SharedCall, cx: &mut Context<Self>) -> Result<Value> {
        match call {
            SharedCall::SaveMcpServer { replacing, edit } => {
                let name = edit.name.clone();
                let server = {
                    let shared = &AppSettingsStore::global(cx).read(cx).settings().shared;
                    let replacing = replacing.as_deref().unwrap_or(name.as_str());
                    let previous = shared
                        .mcp_servers
                        .iter()
                        .find(|known| known.name == replacing || known.name == name);
                    edit.merged(previous).map_err(|message| anyhow!(message))?
                };
                update_shared(
                    move |shared| {
                        let replacing = replacing.as_deref().unwrap_or(server.name.as_str());
                        shared
                            .mcp_servers
                            .retain(|known| known.name != replacing && known.name != server.name);
                        shared.mcp_servers.push(server);
                    },
                    cx,
                );
                Ok(json!({"saved": name}))
            }
            SharedCall::DeleteMcpServer { name } => {
                let deleted = name.clone();
                update_shared(
                    move |shared| shared.mcp_servers.retain(|server| server.name != name),
                    cx,
                );
                Ok(json!({"deleted": deleted}))
            }
            SharedCall::SetMcpServerEnabled { name, enabled } => {
                update_shared(
                    move |shared| {
                        if let Some(server) = shared
                            .mcp_servers
                            .iter_mut()
                            .find(|server| server.name == name)
                        {
                            server.enabled = enabled;
                        }
                    },
                    cx,
                );
                Ok(json!({"enabled": enabled}))
            }
            SharedCall::SetTitleGeneration(patch) => {
                update_shared(
                    move |shared| {
                        let current = shared.title_generation.clone().unwrap_or_default();
                        shared.title_generation = Some(patch.applied_to(&current));
                    },
                    cx,
                );
                Ok(json!({"set": "titleGeneration"}))
            }
            SharedCall::SetCleanupRules(rules) => {
                update_shared(move |shared| shared.cleanup_rules = Some(rules), cx);
                Ok(json!({"set": "cleanupRules"}))
            }
            SharedCall::UseShared {
                machine,
                section,
                on,
            } => {
                let section = serde_json::from_value::<SharedSection>(json!(section))
                    .map_err(|_| anyhow!("{section} isn't a Shared section"))?;
                let machine = self
                    .machine_named(&machine, cx)
                    .ok_or_else(|| anyhow!("there's no machine {machine}"))?;
                // `own` is the switch's inverse: "use shared" on means not its own.
                update_shared(move |shared| shared.set_own(machine, section, !on), cx);
                Ok(json!({"useShared": on}))
            }
            _ => Err(anyhow!("the call isn't one of Shared's")),
        }
    }

    /// Account sync and exits, which reach a second machine: the asking server is the
    /// account's source, `machine` the other side's name.
    fn sync_call(
        &mut self,
        source: &Entity<ServerClient>,
        call_id: u64,
        call: SyncCall,
        cx: &mut Context<Self>,
    ) {
        match call {
            SyncCall::AddTarget {
                agent_id,
                account,
                machine,
                route_through_source,
            } => {
                let result = (|| {
                    let (machine_id, machine_name) = self.machine_id_named(&machine, cx)?;
                    let synced = source.read(cx).request(Request::AccountSync(
                        AccountSyncRequest::AddTarget {
                            agent_id: agent_id.clone(),
                            account,
                            machine_id,
                            machine_name,
                            route_through_source,
                        },
                    ));
                    Ok(synced)
                })();
                let synced = match result {
                    Ok(synced) => synced,
                    Err(error) => return answer(source, call_id, Err(error), cx),
                };
                let source = source.clone();
                cx.spawn(async move |this, cx| {
                    let result = synced.await.map_err(|error| anyhow!("{error:#}")).map(|_| {
                        // The login the new target is owed goes as soon as the
                        // account's next event syncs it; nudge it now when both are
                        // connected.
                        cx.update(|cx| {
                            this.update(cx, |this, cx| {
                                if let (Some(source_id), Some(target)) = (
                                    source.read(cx).machine_id(),
                                    this.machine_named(&machine, cx),
                                ) {
                                    drop(this.push_login_now(
                                        &source_id, &agent_id, account, target, cx,
                                    ));
                                }
                            })
                            .log_err();
                        });
                        json!({"syncing": machine})
                    });
                    answer_task(&source, call_id, result, cx);
                })
                .detach();
            }
            SyncCall::RemoveTarget {
                agent_id,
                account,
                machine,
            } => {
                let result = self.machine_id_named(&machine, cx).map(|(machine_id, _)| {
                    source.read(cx).request(Request::AccountSync(
                        AccountSyncRequest::RemoveTarget {
                            agent_id,
                            account,
                            machine_id,
                        },
                    ))
                });
                let removed = match result {
                    Ok(removed) => removed,
                    Err(error) => return answer(source, call_id, Err(error), cx),
                };
                let source = source.clone();
                cx.spawn(async move |_, cx| {
                    let result = removed
                        .await
                        .map(|_| json!({"removed": machine}))
                        .map_err(|error| anyhow!("{error:#}"));
                    answer_task(&source, call_id, result, cx);
                })
                .detach();
            }
            SyncCall::SetRoute {
                agent_id,
                account,
                machine,
                on,
            } => {
                let result = self.machine_id_named(&machine, cx).map(|(machine_id, _)| {
                    source
                        .read(cx)
                        .request(Request::AccountSync(AccountSyncRequest::SetRoute {
                            agent_id,
                            account,
                            machine_id,
                            on,
                        }))
                });
                let routed = match result {
                    Ok(routed) => routed,
                    Err(error) => return answer(source, call_id, Err(error), cx),
                };
                let source = source.clone();
                cx.spawn(async move |_, cx| {
                    let result = routed
                        .await
                        .map(|_| json!({"route": on}))
                        .map_err(|error| anyhow!("{error:#}"));
                    answer_task(&source, call_id, result, cx);
                })
                .detach();
            }
            SyncCall::SyncNow {
                agent_id,
                account,
                machine,
            } => {
                let result = (|| {
                    let Some(source_id) = source.read(cx).machine_id() else {
                        bail!("the account's machine isn't connected");
                    };
                    let accounts = source.read(cx).agent_accounts(&agent_id);
                    let targets = accounts
                        .and_then(|accounts| accounts.account(account))
                        .map(|found| found.sync_targets.clone())
                        .ok_or_else(|| anyhow!("there's no such account"))?;
                    let only = match &machine {
                        Some(name) => Some(self.machine_id_named(name, cx)?.0),
                        None => None,
                    };
                    if let Some(only) = &only
                        && !targets.iter().any(|target| target.machine_id == *only)
                    {
                        let name = machine.as_deref().unwrap_or_default();
                        bail!("the account doesn't sync to {name}");
                    }
                    let mut pushes = Vec::new();
                    let mut away = Vec::new();
                    for target in targets {
                        if only.as_ref().is_some_and(|only| target.machine_id != *only) {
                            continue;
                        }
                        let connected = self
                            .clients()
                            .iter()
                            .map(|client| client.read(cx))
                            .find(|client| {
                                client.is_online()
                                    && client.machine_id().as_deref() == Some(&target.machine_id)
                            })
                            .map(|client| client.machine());
                        let push = connected.and_then(|machine| {
                            self.push_login_now(&source_id, &agent_id, account, machine, cx)
                        });
                        match push {
                            Some(push) => pushes.push((target.machine_name, push)),
                            None => away.push(target.machine_name),
                        }
                    }
                    Ok((pushes, away))
                })();
                let (pushes, away) = match result {
                    Ok(started) => started,
                    Err(error) => return answer(source, call_id, Err(error), cx),
                };
                let source = source.clone();
                cx.spawn(async move |_, cx| {
                    let mut synced = Vec::new();
                    let mut failed: Vec<String> = away
                        .into_iter()
                        .map(|name| format!("{name} isn't connected"))
                        .collect();
                    for (name, push) in pushes {
                        match push.await {
                            Ok(Ok(())) => synced.push(name),
                            Ok(Err(error)) => failed.push(format!("{name}: {error}")),
                            // Another push of the login took its place.
                            Err(_) => failed.push(format!("{name}: it was sent again meanwhile")),
                        }
                    }
                    let result = if synced.is_empty() && !failed.is_empty() {
                        Err(anyhow!("{}", failed.join("; ")))
                    } else {
                        Ok(json!({"synced": synced, "notSynced": failed}))
                    };
                    answer_task(&source, call_id, result, cx);
                })
                .detach();
            }
            SyncCall::SetExit {
                agent_id,
                account,
                exit,
            } => {
                let task = match &exit {
                    Some(name) => match self.client_named(name, cx) {
                        Ok(exit_client) => super::network_exits::exit_through(
                            &exit_client,
                            source,
                            agent_id,
                            account,
                            cx,
                        ),
                        Err(error) => return answer(source, call_id, Err(error), cx),
                    },
                    None => super::network_exits::exit_direct(source, agent_id, account, cx),
                };
                let source = source.clone();
                cx.spawn(async move |_, cx| {
                    let result = task.await.map(|_| json!({"exit": exit}));
                    answer_task(&source, call_id, result, cx);
                })
                .detach();
            }
            SyncCall::RevokeMachine { machine } => {
                let result = (|| {
                    let (machine_id, _) = self.machine_id_named(&machine, cx)?;
                    // The target drops what the source synced to it, as Sharing's Revoke does.
                    if let Some(source_id) = source.read(cx).machine_id()
                        && let Some(target) = self.client_named(&machine, cx).ok()
                    {
                        target.read(cx).send(
                            Request::AccountSync(AccountSyncRequest::SourceStopped {
                                machine_id: source_id,
                                agent_id: None,
                                account: None,
                            }),
                            cx,
                        );
                    }
                    let revoked = source.read(cx).request(Request::AccountSync(
                        AccountSyncRequest::RevokeMachine { machine_id },
                    ));
                    Ok((machine, revoked))
                })();
                match result {
                    Ok((machine, revoked)) => {
                        let source = source.clone();
                        cx.spawn(async move |_, cx| {
                            let result = revoked
                                .await
                                .map(|_| json!({"revoked": machine}))
                                .map_err(|error| anyhow!("{error:#}"));
                            answer_task(&source, call_id, result, cx);
                        })
                        .detach();
                    }
                    Err(error) => answer(source, call_id, Err(error), cx),
                }
            }
        }
    }

    /// A catalog call for another machine's server, already approved where it was asked:
    /// the machine must be one the source told the app of ([`ServerClient::may_relay_to`]).
    /// Its answer is a `ToolResult` the call returns as it came.
    fn remote_call(
        &mut self,
        source: &Entity<ServerClient>,
        call_id: u64,
        machine: String,
        name: String,
        arguments: Value,
        from: ToolOrigin,
        cx: &mut Context<Self>,
    ) {
        let result = (|| {
            if !source.read(cx).may_relay_to(&machine, None) {
                bail!("{machine} isn't a machine {name} may reach from here");
            }
            let target = self
                .machine_named(&machine, cx)
                .and_then(|machine| self.client(machine, cx))
                .filter(|client| client.read(cx).is_online())
                .ok_or_else(|| anyhow!("{machine} isn't connected"))?;
            Ok(target.read(cx).request(Request::RunApprovedTool {
                from,
                name,
                arguments,
            }))
        })();
        let request = match result {
            Ok(request) => request,
            Err(error) => return answer(source, call_id, Err(error), cx),
        };
        let source = source.clone();
        cx.spawn(async move |_, cx| {
            let result = match request.await {
                Ok(agentz_protocol::Response::ToolResult(result)) => {
                    if result.is_error {
                        Err(anyhow!(
                            "{}",
                            result
                                .value
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or("the call failed")
                        ))
                    } else {
                        Ok(result.value)
                    }
                }
                Ok(_) => Err(anyhow!(
                    "the machine answered something that isn't a tool result"
                )),
                Err(error) => Err(anyhow!("{error:#}")),
            };
            answer_task(&source, call_id, result, cx);
        })
        .detach();
    }

    /// The machine `name` calls by its label — a [`MachineCall`]'s subject.
    fn client_named(&self, name: &str, cx: &App) -> Result<Entity<ServerClient>> {
        let machine = self
            .machine_named(name, cx)
            .ok_or_else(|| anyhow!("there's no machine {name}"))?;
        self.client(machine, cx)
            .ok_or_else(|| anyhow!("{name} isn't connected"))
    }

    /// Its profile's id — what `MachineCall` edits and removes key on.
    fn profile_id_named(&self, name: &str, cx: &App) -> Result<u64> {
        let machine = self.machine_named(name, cx);
        if let Some(MachineId::Remote(id)) = machine {
            return Ok(id);
        }
        // One switched off has no client, only its profile.
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        if let Some(profile) = settings
            .machines
            .iter()
            .find(|profile| profile.display_label() == name)
        {
            return Ok(profile.id);
        }
        if machine.is_some() {
            bail!("this computer has no machine profile to change");
        }
        bail!("there's no machine {name}")
    }

    /// The machine's id and name as `AccountSyncRequest` wants them: the id its server
    /// reported, which it must be connected to know.
    fn machine_id_named(&self, name: &str, cx: &App) -> Result<(String, String)> {
        let client = self.client_named(name, cx)?;
        let client = client.read(cx);
        let machine_id = client
            .machine_id()
            .ok_or_else(|| anyhow!("{name} hasn't said its id yet"))?;
        Ok((machine_id, client.label().to_string()))
    }

    /// Where a Keep running call runs `agentz-server service`: here, or over the machine's
    /// saved SSH target.
    fn service_host_named(&self, name: &str, cx: &App) -> Result<ServiceHost> {
        match self.machine_named(name, cx) {
            Some(MachineId::Local) => Ok(ServiceHost::Local),
            Some(machine @ MachineId::Remote(id)) => {
                let settings = AppSettingsStore::global(cx).read(cx);
                let profile = settings
                    .settings()
                    .machines
                    .iter()
                    .find(|profile| profile.id == id)
                    .ok_or_else(|| anyhow!("there's no machine {name}"))?;
                let _ = machine;
                if profile.target.is_empty() {
                    bail!("{name} was found on the network; keep running needs an SSH target");
                }
                Ok(ServiceHost::Ssh(profile.target.clone()))
            }
            None => Err(anyhow!("there's no machine {name}")),
        }
    }
}

/// Changes `AppSettings.shared`, which `Machines`' settings subscription then pushes to
/// the machines that follow it.
fn update_shared(
    change: impl FnOnce(&mut shared_settings::SharedMachineSettings) + 'static,
    cx: &mut App,
) {
    AppSettingsStore::global(cx).update(cx, |store, cx| {
        store.update(|settings| change(&mut settings.shared), cx)
    });
}

/// The `AppCallResult` a call answers its server with.
fn answer(source: &Entity<ServerClient>, call_id: u64, result: Result<Value>, cx: &App) {
    source.read(cx).send(
        Request::AppCallResult {
            call_id,
            result: tool_result(result),
        },
        cx,
    );
}

/// [`answer`] from a task, which has no `&App` of its own.
fn answer_task(
    source: &Entity<ServerClient>,
    call_id: u64,
    result: Result<Value>,
    cx: &mut gpui::AsyncApp,
) {
    cx.update(|cx| answer(source, call_id, result, cx));
}

fn tool_result(result: Result<Value>) -> ToolResult {
    match result {
        Ok(value) => ToolResult {
            value,
            is_error: false,
        },
        Err(error) => ToolResult {
            value: json!({"message": format!("{error:#}")}),
            is_error: true,
        },
    }
}

/// An SSH target as a machine list may show it: `user@host` and `host` keep all they are,
/// while a URI or a `user:password@` form drops the credential part.
fn ssh_target_public(target: &str) -> String {
    let without_scheme = target.split("://").last().unwrap_or(target);
    match without_scheme.rsplit_once('@') {
        Some((userinfo, host)) if userinfo.contains(':') => host.to_string(),
        _ => without_scheme.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SSH targets keep `user@host` but drop a credential-bearing userinfo or a URI's.
    #[test]
    fn ssh_targets_hide_userinfo() {
        assert_eq!(ssh_target_public("ahror@devbox"), "ahror@devbox");
        assert_eq!(ssh_target_public("devbox"), "devbox");
        assert_eq!(ssh_target_public("ahror:s3cret@devbox"), "devbox");
        assert_eq!(
            ssh_target_public("ssh://ahror@devbox:2222"),
            "ahror@devbox:2222"
        );
        assert_eq!(
            ssh_target_public("ssh://ahror:s3cret@devbox:2222"),
            "devbox:2222"
        );
    }

    /// A machine an agent switched off is still found by the name the list gives it.
    #[gpui::test]
    fn a_machine_switched_off_is_found_by_its_name(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
            crate::machines::init_for_test(vec![client], cx);
            let mut devbox = 0;
            AppSettingsStore::global(cx).update(cx, |store, cx| {
                store.update(
                    |settings| {
                        devbox = settings.add_machine("devbox".into(), "ana@10.0.0.2".into());
                        for profile in &mut settings.machines {
                            profile.enabled = false;
                        }
                    },
                    cx,
                )
            });
            let machines = Machines::global(cx).read(cx);
            assert_eq!(machines.profile_id_named("devbox", cx).ok(), Some(devbox));
            assert!(machines.profile_id_named("This Mac", cx).is_err());
            assert!(machines.profile_id_named("nothing", cx).is_err());
        });
    }

    /// A failed call answers `is_error` with its message, a success its value.
    #[test]
    fn answers_keep_the_shape() {
        let failure = tool_result(Err(anyhow!("there's no machine devbox")));
        assert!(failure.is_error);
        assert_eq!(failure.value["message"], json!("there's no machine devbox"));
        let ok = tool_result(Ok(json!({"set": "theme_mode"})));
        assert!(!ok.is_error);
        assert_eq!(ok.value["set"], json!("theme_mode"));
    }
}

/// An SSH target an agent named for a machine. The web app reaches machines only over the
/// network, so it takes none.
#[cfg(not(target_family = "wasm"))]
fn validate_ssh_target(target: &str) -> anyhow::Result<()> {
    agentz_client::ssh::validate_target(target)
}

#[cfg(target_family = "wasm")]
fn validate_ssh_target(_target: &str) -> anyhow::Result<()> {
    anyhow::bail!("the web app can't reach machines over SSH; add it from the desktop app")
}
