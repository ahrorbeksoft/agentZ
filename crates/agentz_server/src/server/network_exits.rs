//! An account's Network exit (design/account-sync, topics 4 A and 11 A): set with
//! [`Request::SetNetworkExit`], which keeps the exit's credential ([`crate::exit_route`]) and
//! restarts the account's agents on it. The account's agent, its logins (they run its command)
//! and its usage reads are given the route's proxy; a reader that asks over HTTP itself goes
//! through it too. When a tunnel through the exit fails, the account's running turns fail
//! saying the exit isn't reachable, and its card says the same until one works: nothing goes
//! direct instead.

use std::collections::BTreeMap;
use std::sync::Arc;

use agentz_protocol::ConnectionId;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::{AgentCommand, AgentId};
use agentz_protocol::https_exit::{ExitGrant, NetworkExit, unreachable_message};
use anyhow::{Context as _, Result};
use http_client::HttpClient;
use projects::ThreadId;
use util::ResultExt as _;

use super::Server;
use crate::exit_route::{AccountRoute, PROXY_VARIABLES, RouteOutcome, proxy_variables};
// Only the docs link to it.
#[cfg(doc)]
use agentz_protocol::Request;

impl Server {
    /// Sets the account's Network exit, `None` being Direct, and restarts its agents on it.
    pub(super) fn set_network_exit(
        &mut self,
        agent_id: &AgentId,
        account: AccountId,
        exit: Option<ExitGrant>,
    ) -> Result<()> {
        self.accounts
            .get(agent_id)
            .account(account)
            .context("there's no such account")?;
        if let Some(grant) = &exit {
            anyhow::ensure!(
                grant.machine_id != self.machine.id,
                "An account can't exit through its own machine."
            );
            self.exit_routes.add_exit(grant)?;
        }
        let choice = exit.map(|grant| NetworkExit {
            machine_id: grant.machine_id,
            machine_name: grant.machine_name,
        });
        self.accounts.update(agent_id, |accounts| {
            if let Some(account) = accounts.account_mut(account) {
                account.choices.network_exit = choice;
                account.exit_error = None;
            }
        });
        self.sync_exit_routes();
        self.restart_on_network_exit(agent_id, account)
    }

    /// Tells the route which accounts go through which exit, as they change.
    pub(super) fn sync_exit_routes(&mut self) {
        let routes: Vec<AccountRoute> = self
            .accounts
            .all()
            .iter()
            .flat_map(|(agent_id, accounts)| {
                accounts.accounts.iter().filter_map(move |account| {
                    let exit = account.choices.network_exit.as_ref()?;
                    Some((agent_id, accounts, account.id, exit))
                })
            })
            .map(|(agent_id, accounts, account, exit)| AccountRoute {
                agent_id: agent_id.clone(),
                account,
                machine_id: exit.machine_id.clone(),
                machine_name: exit.machine_name.clone(),
                label: format!(
                    "{} · {}",
                    self.agent_name(agent_id),
                    accounts
                        .name(Some(account))
                        .unwrap_or_else(|| format!("Account {}", account.0))
                ),
            })
            .collect();
        self.exit_routes.set_accounts(routes);
    }

    /// Where the account's agent finds its route to its exit, if it has one.
    pub(super) fn account_proxy_url(
        &self,
        agent_id: &AgentId,
        account: Option<AccountId>,
    ) -> Result<Option<String>> {
        let Some(account) = account else {
            return Ok(None);
        };
        let has_exit = self
            .accounts
            .all()
            .get(agent_id)
            .and_then(|accounts| accounts.account(account))
            .is_some_and(|account| account.choices.network_exit.is_some());
        if !has_exit {
            return Ok(None);
        }
        self.exit_routes
            .proxy_url(agent_id, account)
            .map(Some)
            .context("starting the route to the account's Network exit")
    }

    /// What a reader that asks over HTTP itself (Devin's) sends with: through the account's
    /// route when it has an exit.
    pub(super) fn account_http_client(
        &self,
        agent_id: &AgentId,
        account: Option<AccountId>,
    ) -> Result<Arc<dyn HttpClient>> {
        let Some(url) = self.account_proxy_url(agent_id, account)? else {
            return Ok(self.http_client.clone());
        };
        let proxy = url::Url::parse(&url).context("the route's address")?;
        let client = reqwest_client::ReqwestClient::proxy_and_user_agent(
            Some(proxy),
            concat!("agentZ/", env!("CARGO_PKG_VERSION")),
        )?;
        Ok(Arc::new(client))
    }

    /// The account's agents (its threads' and login sessions') start again with its route,
    /// or without one, resuming their sessions.
    fn restart_on_network_exit(&mut self, agent_id: &AgentId, account: AccountId) -> Result<()> {
        let url = self.account_proxy_url(agent_id, Some(account))?;
        let own_env = self.account_settings(agent_id, Some(account)).env;
        let threads: Vec<ThreadId> = self
            .threads
            .keys()
            .copied()
            .filter(|thread_id| self.on_account(*thread_id, agent_id, account))
            .collect();
        let login_sessions: Vec<u64> = self
            .login_sessions
            .iter()
            .filter(|(_, session)| {
                session.agent_id == *agent_id && session.account == Some(account)
            })
            .map(|(id, _)| *id)
            .collect();
        let connections = threads
            .into_iter()
            .map(ConnectionId::Thread)
            .chain(login_sessions.into_iter().map(ConnectionId::LoginSession));
        for connection in connections {
            let restarted = self.update_thread(connection, |thread| {
                let Some(command) = thread.state.command.clone() else {
                    return false;
                };
                thread.restart_with(with_proxy(command, url.as_deref(), &own_env), None);
                true
            });
            // One still starting would start without it: it starts again from the account.
            if let (Ok(false), ConnectionId::Thread(thread_id)) = (restarted, connection) {
                self.stop_agent(thread_id);
                if self.watched_threads().contains(&thread_id) {
                    self.update_thread(connection, |_| {}).log_err();
                }
            }
        }
        Ok(())
    }

    fn on_account(&self, thread_id: ThreadId, agent_id: &AgentId, account: AccountId) -> bool {
        self.projects.thread(thread_id).is_some_and(|thread| {
            thread.agent_id.as_deref() == Some(&*agent_id.0) && thread.account == Some(account)
        })
    }

    /// How a tunnel through an account's exit went: a failure fails the account's running
    /// turns, saying the exit isn't reachable, and the card says so until one works.
    pub(crate) fn exit_route_outcome(&mut self, outcome: RouteOutcome) {
        let RouteOutcome {
            agent_id,
            account,
            machine_name,
            result,
        } = outcome;
        let message = unreachable_message(&machine_name);
        let error = match result {
            Ok(()) => None,
            Err(reason) => {
                log::warn!("{agent_id} account {}: {message}: {reason}", account.0);
                Some(message.clone())
            }
        };
        let changed = self
            .accounts
            .get(&agent_id)
            .account(account)
            .is_some_and(|kept| kept.exit_error != error);
        if changed {
            self.accounts.update(&agent_id, |accounts| {
                if let Some(kept) = accounts.account_mut(account) {
                    kept.exit_error = error.clone();
                }
            });
        }
        if error.is_none() {
            return;
        }
        let running: Vec<ThreadId> = self
            .threads
            .iter()
            .filter(|(_, thread)| thread.is_working())
            .map(|(thread_id, _)| *thread_id)
            .filter(|thread_id| self.on_account(*thread_id, &agent_id, account))
            .collect();
        for thread_id in running {
            let message = message.clone();
            self.update_thread(ConnectionId::Thread(thread_id), |thread| {
                thread.fail_turn(message)
            })
            .log_err();
        }
    }
}

/// `command` with the route at `url`, or without a route: then with the account's own
/// Environment's values for those variables, if it sets them.
pub(super) fn with_proxy(
    mut command: AgentCommand,
    url: Option<&str>,
    own_env: &BTreeMap<String, String>,
) -> AgentCommand {
    match url {
        Some(url) => command.env.extend(proxy_variables(url)),
        None => {
            for variable in PROXY_VARIABLES {
                match own_env.get(variable) {
                    Some(value) => {
                        command.env.insert(variable.to_string(), value.clone());
                    }
                    None => {
                        command.env.remove(variable);
                    }
                }
            }
        }
    }
    command
}
