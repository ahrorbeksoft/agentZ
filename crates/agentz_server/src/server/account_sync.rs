//! Account sync (design/account-sync): [`agentz_protocol::Request::AccountSync`], and what
//! the server does on its own for it.
//!
//! On the **source**, where the account was logged in: the machines it syncs to, each with a
//! token kept in the account's folder (the protocol and the clients never see it but in the
//! login sent to its target), the credential revision, bumped whenever the login to send
//! changes (its files watched by mtime, then SHA-256), Claude's long-lived token
//! ([`long_lived_logins`]), and Codex's renewals ([`renewals`]). It answers a target's pull over
//! the network listener ([`Self::answer_synced_login`]).
//!
//! On a **target**: the synced account, its login kept and asked for again ([`targets`]).

mod long_lived_logins;
mod renewals;
mod targets;

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant, SystemTime};

use agentz_protocol::Response;
use agentz_protocol::account_sync::{
    AccountSyncRequest, AccountSyncResponse, PullAccess, SyncPull, SyncTarget, SyncedIdentity,
    SyncedLogin,
};
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::network::NetworkWelcome;
use anyhow::{Context as _, Result, bail};
use futures::channel::oneshot;
use util::ResultExt as _;

use super::{ClientId, Input, Server};
use crate::accounts::{self, AgentDescription, LoginSync};

/// How often the server looks at its synced logins: a source's files for changes and Codex's
/// age, a target's Codex copies for their end.
const TICK: Duration = Duration::from_secs(60);

/// What the server keeps in memory for account sync.
#[derive(Default)]
pub(super) struct AccountSyncState {
    /// On a source: each login's files' newest mtime and size when last hashed, so an
    /// unchanged login isn't read again.
    seen: HashMap<(AgentId, AccountId), Option<(SystemTime, u64)>>,
    /// On a source: Codex renewals running, and the pulls waiting on each.
    renewing: HashMap<(AgentId, AccountId), Vec<(String, oneshot::Sender<NetworkWelcome>)>>,
    /// On a source: when Codex last renewed each login, and whether it could, so a renewal
    /// isn't tried every minute.
    renewed_at: HashMap<(AgentId, AccountId), (Instant, bool)>,
    /// On a target: pulls running, with what waits on each.
    pulling: HashMap<(AgentId, AccountId), Vec<targets::PullWaiter>>,
    /// On a target: when each account last asked its source.
    pulled_at: HashMap<(AgentId, AccountId), Instant>,
}

impl Server {
    /// Starts looking at synced logins every minute.
    pub(super) fn start_account_sync(&mut self) {
        self.forget_long_lived_logins_in_progress();
        let inputs = self.inputs.clone();
        self.runtime.spawn(async move {
            loop {
                tokio::time::sleep(TICK).await;
                let tick = Input::Run(Box::new(|server: &mut Server| server.account_sync_tick()));
                if inputs.unbounded_send(tick).is_err() {
                    break;
                }
            }
        });
    }

    /// A source's logins that changed bump their revision, and Codex's near their end are
    /// renewed; a target's Codex copies near their end are asked for again.
    pub(crate) fn account_sync_tick(&mut self) {
        for (agent_id, account) in self.synced_sources() {
            self.watch_login(&agent_id, account);
            self.renew_if_due(&agent_id, account);
        }
        self.pull_expiring_copies();
        self.pull_expiring_mcp_copies();
    }

    pub(super) fn account_sync_request(
        &mut self,
        client: ClientId,
        id: u64,
        request: AccountSyncRequest,
    ) {
        let result = match request {
            AccountSyncRequest::Pull { agent_id, account } => {
                self.pull_synced_login(
                    &agent_id,
                    account,
                    SyncPull::Latest { renew: false },
                    targets::PullWaiter::Respond { client, id },
                );
                return;
            }
            request => self.account_sync_change(request),
        };
        self.respond(client, id, result);
    }

    fn account_sync_change(&mut self, request: AccountSyncRequest) -> Result<Response> {
        match request {
            AccountSyncRequest::AddTarget {
                agent_id,
                account,
                machine_id,
                machine_name,
                route_through_source,
            } => {
                self.add_sync_target(
                    &agent_id,
                    account,
                    machine_id,
                    machine_name,
                    route_through_source,
                )?;
                Ok(Response::Ok)
            }
            AccountSyncRequest::RemoveTarget {
                agent_id,
                account,
                machine_id,
            } => {
                self.remove_sync_target(&agent_id, account, &machine_id)?;
                Ok(Response::Ok)
            }
            AccountSyncRequest::SetRoute {
                agent_id,
                account,
                machine_id,
                on,
            } => {
                self.accounts.update(&agent_id, |accounts| {
                    let target = accounts
                        .account_mut(account)
                        .and_then(|account| {
                            account
                                .sync_targets
                                .iter_mut()
                                .find(|target| target.machine_id == machine_id)
                        })
                        .context("The account doesn't sync to that machine.")?;
                    target.route_through_source = on;
                    anyhow::Ok(())
                })?;
                Ok(Response::Ok)
            }
            AccountSyncRequest::RevokeMachine { machine_id } => {
                for (agent_id, account) in self.synced_sources() {
                    let syncs_there =
                        self.accounts
                            .get(&agent_id)
                            .account(account)
                            .is_some_and(|found| {
                                found
                                    .sync_targets
                                    .iter()
                                    .any(|target| target.machine_id == machine_id)
                            });
                    if syncs_there {
                        self.remove_sync_target(&agent_id, account, &machine_id)?;
                    }
                }
                // Sharing's one list: its Revoke closes the exit to the machine too.
                self.network.release_exit(&machine_id)?;
                Ok(Response::Ok)
            }
            AccountSyncRequest::MakeLongLivedLogin { agent_id, account } => {
                self.make_long_lived_login(&agent_id, account)?;
                Ok(Response::Ok)
            }
            AccountSyncRequest::Export {
                agent_id,
                account,
                machine_id,
            } => {
                let login = self.export_login(&agent_id, account, &machine_id, true)?;
                Ok(Response::AccountSync(AccountSyncResponse::Login(Box::new(
                    login,
                ))))
            }
            AccountSyncRequest::Store(login) => {
                let id = self.store_synced_login(*login)?;
                Ok(Response::AccountSync(AccountSyncResponse::Stored(id)))
            }
            AccountSyncRequest::SourceStopped {
                machine_id,
                agent_id,
                account,
            } => {
                self.source_stopped(&machine_id, agent_id.as_ref(), account);
                Ok(Response::Ok)
            }
            AccountSyncRequest::Pull { .. } => bail!("a pull is answered once it's done"),
        }
    }

    /// The accounts this machine syncs to others.
    fn synced_sources(&self) -> Vec<(AgentId, AccountId)> {
        self.accounts
            .all()
            .iter()
            .flat_map(|(agent_id, accounts)| {
                accounts
                    .accounts
                    .iter()
                    .filter(|account| !account.sync_targets.is_empty())
                    .map(move |account| (agent_id.clone(), account.id))
            })
            .collect()
    }

    /// The account's description and folder, if its login can sync to other machines.
    fn syncing_account(
        &self,
        agent_id: &AgentId,
        account: AccountId,
    ) -> Result<(AgentDescription, std::path::PathBuf, bool)> {
        let (description, home) = self.account_home(agent_id, account)?;
        let found = self.accounts.get(agent_id);
        let found = found.account(account).context("The account was removed.")?;
        let name = self.agent_name(agent_id);
        if !description
            .login_sync
            .support()
            .syncs(found.logs_in_with_key)
        {
            match description.login_sync {
                LoginSync::Never => bail!("{name}'s login never leaves the machine it's on."),
                _ => bail!("Only {name} accounts that log in with an API key can sync."),
            }
        }
        anyhow::ensure!(
            found.synced_from.is_none(),
            "This account's login comes from another machine; sync it from there."
        );
        Ok((description, home, found.logs_in_with_key))
    }

    fn add_sync_target(
        &mut self,
        agent_id: &AgentId,
        account: AccountId,
        machine_id: String,
        machine_name: String,
        route_through_source: bool,
    ) -> Result<()> {
        let (description, home, logs_in_with_key) = self.syncing_account(agent_id, account)?;
        anyhow::ensure!(
            machine_id != self.machine.id,
            "An account can't sync to the machine it's on."
        );
        let mut tokens = accounts::target_tokens(&home)?;
        if !tokens.contains_key(&machine_id) {
            tokens.insert(machine_id.clone(), crate::network::random_text(32)?);
            accounts::set_target_tokens(&home, &tokens)?;
        }
        self.accounts.update(agent_id, |accounts| {
            let found = accounts
                .account_mut(account)
                .context("The account was removed.")?;
            match found
                .sync_targets
                .iter_mut()
                .find(|target| target.machine_id == machine_id)
            {
                Some(target) => {
                    target.machine_name = machine_name;
                    target.route_through_source = route_through_source;
                }
                None => found.sync_targets.push(SyncTarget {
                    machine_id,
                    machine_name,
                    route_through_source,
                    last_synced: None,
                }),
            }
            anyhow::Ok(())
        })?;
        self.note_login_change(agent_id, account).log_err();
        // Claude's first sync makes its long-lived login, which only needs approving.
        let made = description
            .login_sync
            .export(&home, logs_in_with_key)
            .ok()
            .flatten()
            .is_some();
        if description
            .login_sync
            .token_login(logs_in_with_key)
            .is_some()
            && !made
        {
            self.make_long_lived_login(agent_id, account)?;
        }
        Ok(())
    }

    /// Stop syncing: the target's token stops working, so a target that asks again learns
    /// it's stopped and deletes its copy.
    fn remove_sync_target(
        &mut self,
        agent_id: &AgentId,
        account: AccountId,
        machine_id: &str,
    ) -> Result<()> {
        let (_, home) = self.account_home(agent_id, account)?;
        let mut tokens = accounts::target_tokens(&home)?;
        if tokens.remove(machine_id).is_some() {
            accounts::set_target_tokens(&home, &tokens)?;
        }
        self.accounts.update(agent_id, |accounts| {
            if let Some(found) = accounts.account_mut(account) {
                found
                    .sync_targets
                    .retain(|target| target.machine_id != machine_id);
            }
        });
        Ok(())
    }

    /// Bumps the account's credential revision if its login changed since it was last
    /// hashed. Returns whether it did.
    fn note_login_change(&mut self, agent_id: &AgentId, account: AccountId) -> Result<bool> {
        let (description, home, logs_in_with_key) = self.syncing_account(agent_id, account)?;
        let sha256 = description
            .login_sync
            .export(&home, logs_in_with_key)?
            .map(|copy| accounts::login_sha256(&copy));
        Ok(self.accounts.update(agent_id, |accounts| {
            let Some(found) = accounts.account_mut(account) else {
                return false;
            };
            if found.credential_sha256 == sha256 {
                return false;
            }
            let changed = sha256.is_some();
            found.credential_sha256 = sha256;
            if changed {
                found.credential_revision += 1;
            }
            changed
        }))
    }

    /// Hashes the source's login again when its files changed (their mtime or size), as Codex
    /// renewing it in a thread changes `auth.json`.
    fn watch_login(&mut self, agent_id: &AgentId, account: AccountId) {
        let Ok((description, home, logs_in_with_key)) = self.syncing_account(agent_id, account)
        else {
            return;
        };
        let newest = description
            .login_sync
            .login_files(logs_in_with_key)
            .iter()
            .filter_map(|path| std::fs::metadata(home.join(path)).ok())
            .filter_map(|metadata| Some((metadata.modified().ok()?, metadata.len())))
            .max();
        let key = (agent_id.clone(), account);
        if self.account_sync.seen.get(&key) == Some(&newest) {
            return;
        }
        if self
            .note_login_change(agent_id, account)
            .log_err()
            .is_some()
        {
            self.account_sync.seen.insert(key, newest);
        }
    }

    /// The account's login for the target, with how its server asks for the next one.
    /// `with_access` leaves out the pull's token for a login that went over the pull itself.
    fn export_login(
        &mut self,
        agent_id: &AgentId,
        account: AccountId,
        machine_id: &str,
        with_access: bool,
    ) -> Result<SyncedLogin> {
        self.note_login_change(agent_id, account).log_err();
        let (description, home, logs_in_with_key) = self.syncing_account(agent_id, account)?;
        let accounts = self.accounts.get(agent_id);
        let found = accounts
            .account(account)
            .context("The account was removed.")?;
        let target = found
            .sync_targets
            .iter()
            .find(|target| target.machine_id == machine_id)
            .context("The account doesn't sync to that machine.")?;
        let name = self.agent_name(agent_id);
        let login = description
            .login_sync
            .export(&home, logs_in_with_key)?
            .with_context(
                || match description.login_sync.token_login(logs_in_with_key) {
                    Some(_) => {
                        format!("{name}'s long-lived login for other machines isn't made yet.")
                    }
                    None => format!("This {name} account isn't logged in."),
                },
            )?;
        let pull = if with_access {
            let token = accounts::target_tokens(&home)?
                .remove(machine_id)
                .context("The account doesn't sync to that machine.")?;
            Some(PullAccess {
                token,
                fingerprint: self.network.fingerprint().unwrap_or_default(),
                addresses: self.network.pull_addresses(),
            })
        } else {
            None
        };
        let login = SyncedLogin {
            agent_id: agent_id.clone(),
            machine_id: self.machine.id.clone(),
            machine_name: self.machine.hostname.clone(),
            account,
            revision: found.credential_revision,
            login,
            identity: found
                .status
                .as_ref()
                .map(|read| SyncedIdentity::of(&read.status))
                .unwrap_or_default(),
            status: found.status.clone(),
            route_through_source: target.route_through_source,
            pull,
        };
        let now = SystemTime::now();
        self.accounts.update(agent_id, |accounts| {
            if let Some(target) = accounts.account_mut(account).and_then(|found| {
                found
                    .sync_targets
                    .iter_mut()
                    .find(|target| target.machine_id == machine_id)
            }) {
                target.last_synced = Some(now);
            }
        });
        Ok(login)
    }

    /// The source account and target a pull's token names.
    fn sync_token_owner(&self, token: &str) -> Option<(AgentId, AccountId, String)> {
        self.synced_sources()
            .into_iter()
            .find_map(|(agent_id, account)| {
                let home = accounts::home(&self.data_dir, &agent_id, account).ok()?;
                let tokens: BTreeMap<String, String> = accounts::target_tokens(&home).log_err()?;
                let machine_id = tokens
                    .into_iter()
                    .find(|(_, kept)| crate::network::constant_time_eq(kept, token))?
                    .0;
                Some((agent_id, account, machine_id))
            })
    }

    /// Answers a target's pull over the network: the latest login, once Codex has renewed it
    /// when it was asked to or it's due; or that the account no longer syncs there, for a
    /// token that names no target (revoked, or never given).
    pub(crate) fn answer_synced_login(
        &mut self,
        token: String,
        pull: SyncPull,
        answer: oneshot::Sender<NetworkWelcome>,
    ) {
        // An MCP sign-in pull answers on its own channel: only the token bound to the
        // target on the grant itself is honored — an account sync token isn't.
        if let SyncPull::McpSignIn {
            server,
            url,
            rejected_revision,
        } = pull
        {
            self.answer_synced_mcp_sign_in(token, server, url, rejected_revision, answer);
            return;
        }
        let Some((agent_id, account, machine_id)) = self.sync_token_owner(&token) else {
            answer.send(NetworkWelcome::SyncStopped).ok();
            return;
        };
        let renew = match pull {
            SyncPull::Stop { release_exit } => {
                log::info!("{machine_id} stopped syncing {agent_id} account {account}");
                let mut stopped = self.remove_sync_target(&agent_id, account, &machine_id);
                if release_exit && stopped.is_ok() {
                    stopped = self.network.release_exit(&machine_id).map(|_| ());
                }
                self.send_changes();
                answer
                    .send(match stopped {
                        Ok(()) => NetworkWelcome::SyncStopped,
                        Err(error) => NetworkWelcome::Refused(format!("{error:#}")),
                    })
                    .ok();
                return;
            }
            SyncPull::Latest { renew } => renew,
            SyncPull::McpSignIn { .. } => unreachable!("answered before the account lookup"),
        };
        if self.start_renewal(&agent_id, account, renew) {
            self.account_sync
                .renewing
                .entry((agent_id, account))
                .or_default()
                .push((machine_id, answer));
            return;
        }
        let welcome = self.pulled_login(&agent_id, account, &machine_id);
        self.send_changes();
        answer.send(welcome).ok();
    }

    fn pulled_login(
        &mut self,
        agent_id: &AgentId,
        account: AccountId,
        machine_id: &str,
    ) -> NetworkWelcome {
        match self.export_login(agent_id, account, machine_id, false) {
            Ok(login) => NetworkWelcome::SyncedLogin(Box::new(login)),
            Err(error) => NetworkWelcome::Refused(format!("{error:#}")),
        }
    }
}

impl LoginSync {
    /// The files of the login to watch, by their path in a home.
    fn login_files(&self, logs_in_with_key: bool) -> Vec<String> {
        if logs_in_with_key {
            return vec![accounts::KEY_FILE.to_string()];
        }
        match self {
            LoginSync::Token(_) => vec![accounts::LONG_LIVED_TOKEN_FILE.to_string()],
            LoginSync::Files(paths) => paths.clone(),
            LoginSync::CodexAuth(path) => vec![path.clone()],
            LoginSync::KeyAccounts | LoginSync::Never => Vec::new(),
        }
    }
}
