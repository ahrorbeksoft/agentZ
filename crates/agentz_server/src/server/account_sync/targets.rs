//! A synced account on a target machine (design/account-sync): its login, kept in its own
//! account folder beside its own sessions, skills, MCP servers and Stats, and asked for again
//! from the source's server while the app is closed (topic 8 A): before a thread starts, when
//! a Codex copy nears its end, and when the vendor refuses the login.

use std::time::{Duration, Instant, SystemTime};

use agentz_client::network::PulledLogin;
use agentz_protocol::Response;
use agentz_protocol::account_sync::{SyncPull, SyncedFrom, SyncedLogin};
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use anyhow::{Context as _, Result, anyhow, bail};
use futures::channel::oneshot;
use util::ResultExt as _;

use crate::accounts::{self, CodexLogin, LoginSync};
use crate::server::{ClientId, Server};

/// A synced account asks its source again at most this often, unless asked to.
const PULL_INTERVAL: Duration = Duration::from_secs(5 * 60);
/// How long a thread waits for the source to answer before it starts on the login it has,
/// when that one is refused or about to end...
const PULL_WAIT: Duration = Duration::from_secs(15);
/// ...and while it should still work: long enough for a source that's there, not for one
/// that's asleep. The answer is kept when it comes, and should the vendor refuse the older
/// login meanwhile, the source is asked again ([`Server::synced_login_refused`]).
const PULL_WAIT_WITH_LOGIN: Duration = Duration::from_secs(3);

/// What waits on a pull.
pub(in crate::server) enum PullWaiter {
    /// Sync Now: answered, and a failure kept for the card.
    Respond { client: ClientId, id: u64 },
    /// A thread starting: told once it's done, whatever came of it.
    Notify(oneshot::Sender<()>),
    /// Something the user didn't ask for that still needs the login (a Codex copy near its
    /// end, a login the vendor refused): a failure is kept for the card.
    Record,
}

impl PullWaiter {
    fn records_failure(&self) -> bool {
        !matches!(self, PullWaiter::Notify(_))
    }
}

impl Server {
    /// The target's account synced from `machine_id`'s `source_account`.
    fn synced_account(
        &self,
        agent_id: &AgentId,
        machine_id: &str,
        source_account: AccountId,
    ) -> Option<AccountId> {
        self.accounts
            .get(agent_id)
            .accounts
            .iter()
            .find(|found| {
                found.synced_from.as_ref().is_some_and(|from| {
                    from.machine_id == machine_id && from.account == source_account
                })
            })
            .map(|found| found.id)
    }

    /// Keeps a login from the source, adding the synced account the first time. Its email,
    /// name and plan come from the source, whose last read it shows until it reads its own.
    pub(in crate::server) fn store_synced_login(
        &mut self,
        login: SyncedLogin,
    ) -> Result<AccountId> {
        let agent_id = login.agent_id.clone();
        anyhow::ensure!(
            login.machine_id != self.machine.id,
            "An account can't sync to the machine it's on."
        );
        let name = self.agent_name(&agent_id);
        let description = self
            .account_description(&agent_id)
            .with_context(|| format!("agentZ can't keep {name}'s logins on this machine."))?;
        if let LoginSync::Never = description.login_sync {
            bail!("{name}'s login never leaves the machine it's on.");
        }
        let existing = self.synced_account(&agent_id, &login.machine_id, login.account);
        let id = match existing {
            Some(id) => id,
            None => self.add_account(&agent_id)?,
        };
        let home = accounts::home(&self.data_dir, &agent_id, id)?;
        let logs_in_with_key = match description.login_sync.store(&home, &login.login) {
            Ok(logs_in_with_key) => logs_in_with_key,
            Err(error) => {
                if existing.is_none() {
                    self.remove_account(&agent_id, id).log_err();
                }
                return Err(error);
            }
        };
        if !logs_in_with_key {
            accounts::store_key(&home, None)?;
        }
        if let Some(access) = &login.pull {
            accounts::set_pull_access(&home, access)?;
        }
        // The latest there is, also as the app pushes it: a thread starting next needn't ask.
        self.account_sync
            .stored_at
            .insert((agent_id.clone(), id), Instant::now());
        let now = SystemTime::now();
        self.accounts.update(&agent_id, |accounts| {
            let Some(found) = accounts.account_mut(id) else {
                return;
            };
            found.logs_in_with_key = logs_in_with_key;
            found.synced_from = Some(SyncedFrom {
                machine_id: login.machine_id.clone(),
                machine_name: login.machine_name.clone(),
                account: login.account,
                revision: login.revision,
                last_synced: Some(now),
                error: None,
                stopped: false,
                identity: login.identity.clone(),
                route_through_source: login.route_through_source,
            });
            if let Some(mut read) = login.status.clone()
                && found
                    .status
                    .as_ref()
                    .is_none_or(|kept| kept.read_at < read.read_at)
            {
                login.identity.fill(&mut read.status);
                found.status = Some(read);
            }
        });
        // Read here: whether it's logged in, and its limits.
        self.read_account_if_it_can(&agent_id, Some(id));
        Ok(id)
    }

    /// The source stopped syncing these accounts here (Stop syncing or Revoke there): their
    /// logins go, and their agents stop. The accounts stay, with their threads, logged out.
    pub(in crate::server) fn source_stopped(
        &mut self,
        machine_id: &str,
        agent_id: Option<&AgentId>,
        source_account: Option<AccountId>,
    ) {
        let stopped: Vec<(AgentId, AccountId)> = self
            .accounts
            .all()
            .iter()
            .filter(|(found_agent, _)| agent_id.is_none_or(|agent_id| agent_id == *found_agent))
            .flat_map(|(found_agent, accounts)| {
                accounts
                    .accounts
                    .iter()
                    .filter(|found| {
                        found.synced_from.as_ref().is_some_and(|from| {
                            from.machine_id == machine_id
                                && !from.stopped
                                && source_account.is_none_or(|account| account == from.account)
                        })
                    })
                    .map(move |found| (found_agent.clone(), found.id))
            })
            .collect();
        for (agent_id, account) in stopped {
            self.forget_synced_login(&agent_id, account);
        }
    }

    fn forget_synced_login(&mut self, agent_id: &AgentId, account: AccountId) {
        if let Ok((description, home)) = self.account_home(agent_id, account) {
            description.login_sync.forget(&home).log_err();
        }
        let reason = self
            .accounts
            .get(agent_id)
            .account(account)
            .and_then(|found| found.synced_from.as_ref())
            .map(|from| format!("{} stopped syncing this account.", from.machine_name))
            .unwrap_or_default();
        let stopped = self.stop_account_agents(agent_id, account, &reason);
        self.accounts.update(agent_id, |accounts| {
            accounts.set_logged_in(Some(account), false);
            if let Some(found) = accounts.account_mut(account) {
                found.logs_in_with_key = false;
                if let Some(from) = &mut found.synced_from {
                    from.stopped = true;
                    from.error = Some(reason);
                }
            }
        });
        self.start_watched_again(stopped);
    }

    /// Asks the source's server for the account's login over the network, at whichever of its
    /// addresses answers. A pull already under way takes `waiter` too.
    pub(in crate::server) fn pull_synced_login(
        &mut self,
        agent_id: &AgentId,
        account: AccountId,
        pull: SyncPull,
        waiter: PullWaiter,
    ) {
        let key = (agent_id.clone(), account);
        if let Some(waiters) = self.account_sync.pulling.get_mut(&key) {
            waiters.push(waiter);
            return;
        }
        let prepared = (|| {
            let accounts = self.accounts.get(agent_id);
            let found = accounts
                .account(account)
                .context("The account was removed.")?;
            let from = found
                .synced_from
                .clone()
                .context("This account isn't synced from another machine.")?;
            anyhow::ensure!(
                !from.stopped,
                "{} stopped syncing this account.",
                from.machine_name
            );
            let home = accounts::home(&self.data_dir, agent_id, account)?;
            let access = accounts::pull_access(&home)?.with_context(|| {
                format!("agentZ doesn't know how to reach {}.", from.machine_name)
            })?;
            anyhow::ensure!(
                !access.addresses.is_empty(),
                "{} isn't reachable: its Sharing has neither This network nor Tailscale on.",
                from.machine_name
            );
            anyhow::Ok((from, access))
        })();
        let (from, access) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                self.pull_ended(agent_id, account, vec![waiter], Err(error));
                return;
            }
        };
        self.account_sync.pulling.insert(key.clone(), vec![waiter]);
        self.account_sync.pulled_at.insert(key, Instant::now());
        let pulled = async move {
            agentz_client::network::pull_synced_login(
                &access.addresses,
                &from.machine_id,
                &access.fingerprint,
                &access.token,
                pull,
            )
            .await
            .map_err(|error| anyhow!("{} isn't reachable ({error:#})", from.machine_name))
        };
        let agent_id = agent_id.clone();
        self.spawn_then(pulled, move |server, pulled: Result<PulledLogin>| {
            let waiters = server
                .account_sync
                .pulling
                .remove(&(agent_id.clone(), account))
                .unwrap_or_default();
            let result = match pulled {
                Ok(PulledLogin::Login(login)) => {
                    // It must be this account's: the token was given for it.
                    let ours = server.synced_account(&agent_id, &login.machine_id, login.account);
                    if ours == Some(account) {
                        server.store_synced_login(*login).map(|_| ())
                    } else {
                        Err(anyhow!("the source sent another account's login"))
                    }
                }
                Ok(PulledLogin::Stopped) => {
                    server.forget_synced_login(&agent_id, account);
                    Ok(())
                }
                Err(error) => Err(error),
            };
            server.pull_ended(&agent_id, account, waiters, result);
        });
    }

    fn pull_ended(
        &mut self,
        agent_id: &AgentId,
        account: AccountId,
        waiters: Vec<PullWaiter>,
        result: Result<()>,
    ) {
        if let Err(error) = &result {
            log::info!("asking for {agent_id} account {account}'s login: {error:#}");
            if waiters.iter().any(PullWaiter::records_failure) {
                let error = format!("{error:#}");
                self.accounts.update(agent_id, |accounts| {
                    if let Some(from) = accounts
                        .account_mut(account)
                        .and_then(|found| found.synced_from.as_mut())
                    {
                        from.error = Some(error);
                    }
                });
            }
        }
        for waiter in waiters {
            match waiter {
                PullWaiter::Respond { client, id } => {
                    let answer = match &result {
                        Ok(()) => Ok(Response::Ok),
                        Err(error) => Err(anyhow!("{error:#}")),
                    };
                    self.respond(client, id, answer);
                }
                PullWaiter::Notify(done) => {
                    done.send(()).ok();
                }
                PullWaiter::Record => {}
            }
        }
        self.send_changes();
    }

    /// Before the account's agent starts: asks the source for the latest login, unless it
    /// has it from lately or can't. What to wait for: the answer, though not for long while
    /// the login held should work.
    pub(in crate::server) fn pull_before_start(
        &mut self,
        agent_id: &AgentId,
        account: AccountId,
    ) -> Option<impl Future<Output = ()> + Send + use<>> {
        let key = (agent_id.clone(), account);
        let is_refused = self.accounts.get(agent_id).logged_in(Some(account)) == Some(false);
        let (done, waited) = oneshot::channel();
        if let Some(waiters) = self.account_sync.pulling.get_mut(&key) {
            waiters.push(PullWaiter::Notify(done));
        } else {
            let stored_lately = self
                .account_sync
                .stored_at
                .get(&key)
                .is_some_and(|at| at.elapsed() < PULL_INTERVAL);
            if (stored_lately && !is_refused) || !self.pulls_now(agent_id, account) {
                return None;
            }
            self.pull_synced_login(
                agent_id,
                account,
                SyncPull::Latest { renew: false },
                PullWaiter::Notify(done),
            );
        }
        let limit = if is_refused || self.codex_copy_nears_end(agent_id, account) {
            PULL_WAIT
        } else {
            PULL_WAIT_WITH_LOGIN
        };
        Some(async move {
            tokio::time::timeout(limit, waited).await.ok();
        })
    }

    /// Whether the account's login is a Codex copy near its end, which only its source renews.
    fn codex_copy_nears_end(&self, agent_id: &AgentId, account: AccountId) -> bool {
        let Ok((description, home)) = self.account_home(agent_id, account) else {
            return false;
        };
        let Some(path) = description.login_sync.codex_auth() else {
            return false;
        };
        std::fs::read_to_string(home.join(path))
            .is_ok_and(|auth| CodexLogin::read(&auth).nears_expiry(SystemTime::now()))
    }

    /// Whether a synced account may ask its source now: it's synced, the source listens
    /// somewhere, and it didn't ask lately.
    fn pulls_now(&self, agent_id: &AgentId, account: AccountId) -> bool {
        let synced = self
            .accounts
            .all()
            .get(agent_id)
            .and_then(|accounts| accounts.account(account))
            .and_then(|found| found.synced_from.as_ref())
            .is_some_and(|from| !from.stopped);
        if !synced {
            return false;
        }
        let asked_lately = self
            .account_sync
            .pulled_at
            .get(&(agent_id.clone(), account))
            .is_some_and(|at| at.elapsed() < PULL_INTERVAL);
        let reachable = accounts::home(&self.data_dir, agent_id, account)
            .ok()
            .and_then(|home| accounts::pull_access(&home).ok().flatten())
            .is_some_and(|access| !access.addresses.is_empty());
        reachable && !asked_lately
    }

    /// The vendor refused a synced account's login: asks the source for the latest, renewed
    /// first where Codex's is.
    pub(in crate::server) fn synced_login_refused(
        &mut self,
        agent_id: &AgentId,
        account: Option<AccountId>,
    ) {
        let Some(account) = account else {
            return;
        };
        if self.pulls_now(agent_id, account) {
            self.pull_synced_login(
                agent_id,
                account,
                SyncPull::Latest { renew: true },
                PullWaiter::Record,
            );
        }
    }

    /// A target's Codex copies near their end: asks each source for a renewed one.
    pub(super) fn pull_expiring_copies(&mut self) {
        let mut expiring = Vec::new();
        for (agent_id, accounts) in self.accounts.all() {
            for found in &accounts.accounts {
                if found.synced_from.as_ref().is_some_and(|from| !from.stopped)
                    && self.codex_copy_nears_end(agent_id, found.id)
                {
                    expiring.push((agent_id.clone(), found.id));
                }
            }
        }
        for (agent_id, account) in expiring {
            if self.pulls_now(&agent_id, account) {
                self.pull_synced_login(
                    &agent_id,
                    account,
                    SyncPull::Latest { renew: true },
                    PullWaiter::Record,
                );
            }
        }
    }

    /// Remove on the target: tells the source to stop syncing it here, while the account and
    /// its login go anyway.
    pub(in crate::server) fn stop_syncing_here(&mut self, agent_id: &AgentId, account: AccountId) {
        let Some(from) = self
            .accounts
            .get(agent_id)
            .account(account)
            .and_then(|found| found.synced_from.clone())
            .filter(|from| !from.stopped)
        else {
            return;
        };
        let Some(access) = accounts::home(&self.data_dir, agent_id, account)
            .ok()
            .and_then(|home| accounts::pull_access(&home).ok().flatten())
        else {
            return;
        };
        let release_exit = self.only_one_through(agent_id, account, &from.machine_id);
        self.runtime.spawn(async move {
            let told = agentz_client::network::pull_synced_login(
                &access.addresses,
                &from.machine_id,
                &access.fingerprint,
                &access.token,
                SyncPull::Stop { release_exit },
            )
            .await;
            if let Err(error) = told {
                log::info!(
                    "couldn't tell {} to stop syncing: {error:#}",
                    from.machine_name
                );
            }
        });
    }

    /// Whether the account is the only one here going out through `machine_id`'s exit, so
    /// that machine's credential for this one goes with it.
    pub(in crate::server) fn only_one_through(
        &self,
        agent_id: &AgentId,
        account: AccountId,
        machine_id: &str,
    ) -> bool {
        let mut through = self
            .accounts
            .all()
            .iter()
            .flat_map(|(found_agent, accounts)| {
                accounts
                    .accounts
                    .iter()
                    .filter(|found| {
                        found
                            .choices
                            .network_exit
                            .as_ref()
                            .is_some_and(|exit| exit.machine_id == machine_id)
                    })
                    .map(move |found| (found_agent, found.id))
            });
        through.next() == Some((agent_id, account)) && through.next().is_none()
    }

    /// The long-lived token a synced account's agent runs on, in its description's variable.
    pub(in crate::server) fn synced_token_variable(
        &self,
        agent_id: &AgentId,
        account: Option<AccountId>,
    ) -> Option<String> {
        let found = self.accounts.all().get(agent_id)?.account(account?)?;
        if found.synced_from.as_ref().is_none_or(|from| from.stopped) || found.logs_in_with_key {
            return None;
        }
        self.account_description(agent_id)?
            .login_sync
            .token_variable()
            .map(String::from)
    }
}
