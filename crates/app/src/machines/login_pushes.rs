//! Account sync's push (design/account-sync, topic 8 A): while the app is open, a login that
//! changed on its source machine goes to each machine it's synced to over the connections the
//! app already has, as soon as both are connected. The source's server exports it for that
//! machine, and the target's stores it. With the app closed, the target's server pulls it
//! itself (`agentz_server`'s account sync).
//!
//! The push that adds the synced account to its target also sets its Network exit there when
//! the source's route switch for that machine is on (topic 3 C): the switch may have been
//! turned on before the target had the account, as while Claude's long-lived login was made.

use agentz_protocol::account_sync::{AccountSyncRequest, AccountSyncResponse};
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::{Request, Response};
use anyhow::{Result, anyhow};
use futures::channel::oneshot;
use gpui::{Context, Entity, Task};

use super::{MachineId, Machines, network_exits};
use crate::server_client::ServerClient;

/// A source account's login on its way to one machine.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct LoginPushKey {
    source: String,
    agent_id: AgentId,
    account: AccountId,
    target: String,
}

/// The revision last sent (or being sent), so a change goes once, and a failed push waits for
/// the next change or reconnection rather than repeating with every update.
pub(super) struct LoginPush {
    revision: u64,
    _task: Task<()>,
}

impl Machines {
    /// Pushes every login whose target is connected and holds an older revision, or none.
    pub(super) fn sync_logins(&mut self, cx: &mut Context<Self>) {
        let connected: Vec<(String, Entity<ServerClient>)> = self
            .clients
            .iter()
            .filter(|client| {
                let client = client.read(cx);
                client.is_online() && client.is_session_loaded()
            })
            .filter_map(|client| Some((client.read(cx).machine_id()?, client.clone())))
            .collect();
        // A machine that went away is pushed to again once it's back.
        self.login_pushes.retain(|key, _| {
            connected.iter().any(|(id, _)| *id == key.target)
                && connected.iter().any(|(id, _)| *id == key.source)
        });
        let mut due = Vec::new();
        for (source_id, source) in &connected {
            for (agent_id, accounts) in source.read(cx).all_accounts() {
                for account in &accounts.accounts {
                    // No login to send yet: Claude's long-lived one is still being made.
                    if account.credential_sha256.is_none() {
                        continue;
                    }
                    for target in &account.sync_targets {
                        let Some((_, target_client)) =
                            connected.iter().find(|(id, _)| *id == target.machine_id)
                        else {
                            continue;
                        };
                        let held =
                            target_client
                                .read(cx)
                                .agent_accounts(agent_id)
                                .and_then(|accounts| {
                                    accounts.accounts.iter().find_map(|held| {
                                        held.synced_from.as_ref().filter(|from| {
                                            from.machine_id == *source_id
                                                && from.account == account.id
                                        })
                                    })
                                });
                        let current = held.is_some_and(|from| {
                            !from.stopped && from.revision >= account.credential_revision
                        });
                        let key = LoginPushKey {
                            source: source_id.clone(),
                            agent_id: agent_id.clone(),
                            account: account.id,
                            target: target.machine_id.clone(),
                        };
                        let sent = self
                            .login_pushes
                            .get(&key)
                            .is_some_and(|push| push.revision == account.credential_revision);
                        if !current && !sent {
                            due.push((
                                key,
                                account.credential_revision,
                                source.clone(),
                                target_client.clone(),
                            ));
                        }
                    }
                }
            }
        }
        for (key, revision, source, target) in due {
            drop(self.start_login_push(key, revision, source, target, cx));
        }
    }

    /// Sync Now on a synced account, with its source connected: sends its login again. Tells
    /// how that went once it's done; `None` when it can't be sent.
    pub fn push_login_now(
        &mut self,
        source_machine_id: &str,
        agent_id: &AgentId,
        account: AccountId,
        target: MachineId,
        cx: &mut Context<Self>,
    ) -> Option<oneshot::Receiver<Result<(), String>>> {
        let source = self.clients.iter().find(|client| {
            let client = client.read(cx);
            client.is_online() && client.machine_id().as_deref() == Some(source_machine_id)
        });
        let (Some(source), Some(target_client)) = (source.cloned(), self.client(target, cx)) else {
            return None;
        };
        let target_id = target_client.read(cx).machine_id()?;
        let key = LoginPushKey {
            source: source_machine_id.to_string(),
            agent_id: agent_id.clone(),
            account,
            target: target_id,
        };
        let revision = self.login_pushes.get(&key).map_or(0, |push| push.revision);
        Some(self.start_login_push(key, revision, source, target_client, cx))
    }

    fn start_login_push(
        &mut self,
        key: LoginPushKey,
        revision: u64,
        source: Entity<ServerClient>,
        target: Entity<ServerClient>,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<Result<(), String>> {
        let (finished, done) = oneshot::channel();
        // Whether this push adds the account there.
        let adds = target
            .read(cx)
            .agent_accounts(&key.agent_id)
            .is_none_or(|accounts| {
                !accounts.accounts.iter().any(|held| {
                    held.synced_from.as_ref().is_some_and(|from| {
                        from.machine_id == key.source && from.account == key.account
                    })
                })
            });
        let export = source
            .read(cx)
            .request(Request::AccountSync(AccountSyncRequest::Export {
                agent_id: key.agent_id.clone(),
                account: key.account,
                machine_id: key.target.clone(),
            }));
        let task = cx.spawn(async move |_, cx| {
            let pushed: Result<()> = async {
                let login = match export.await? {
                    Response::AccountSync(AccountSyncResponse::Login(login)) => login,
                    response => return Err(anyhow!("unexpected response: {response:?}")),
                };
                let routed = login.route_through_source;
                let agent_id = login.agent_id.clone();
                let store = target.read_with(cx, |target, _| {
                    target.request(Request::AccountSync(AccountSyncRequest::Store(login)))
                });
                let stored = store.await?;
                if let (true, true, Response::AccountSync(AccountSyncResponse::Stored(id))) =
                    (adds, routed, stored)
                {
                    let set = cx.update(|cx| {
                        network_exits::exit_through(&source, &target, agent_id, id, cx)
                    });
                    set.await?;
                }
                Ok(())
            }
            .await;
            let pushed = pushed.map_err(|error| {
                log::error!("syncing a login: {error:#}");
                format!("{error:#}")
            });
            // Nobody waits for one the app sent by itself.
            finished.send(pushed).ok();
        });
        self.login_pushes.insert(
            key,
            LoginPush {
                revision,
                _task: task,
            },
        );
        done
    }
}
