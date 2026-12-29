//! Reading each account's identity and limits with its agent's reader: every 5 minutes while an
//! app is open (t3code's interval), at the earliest reset its last read names, after each turn
//! on the account, and on demand (Refresh Usage). An agent whose vendor asks not to be polled
//! (Antigravity's) isn't read every 5 minutes: only at its resets, as an app opens after one,
//! after a login or a turn and on demand. After a failed read,
//! the timed reads (every 5 minutes, at resets) wait as OpenUsage's do ([`backoff`]), and the
//! account is read again once the wait ends.

mod backoff;

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use agentz_protocol::Response;
use agentz_protocol::accounts::{AccountId, AccountStatus, DuplicateLogin, StatusRead};
use agentz_protocol::agents::AgentId;
use anyhow::{Context as _, Result, anyhow};
use util::ResultExt as _;

use self::backoff::ReadFailure;
pub(super) use self::backoff::UsageBackoff;
use super::{ClientId, Input, Server};
use crate::accounts::{self, LimitResetOutcome, LimitResetUse, Read, Reader};

const REFRESH_INTERVAL: Duration = Duration::from_secs(5 * 60);
/// A refresh reads the accounts not read for this long. Less than the interval, so an account
/// read late in one refresh is still read in the next.
const STALE_AFTER: Duration = Duration::from_secs(150);
/// Between the reads of one refresh, so the agents don't all start at once.
const STAGGER: Duration = Duration::from_secs(3);
/// How long after a reset the account is read, so the vendor has started the new window.
const AFTER_RESET: Duration = Duration::from_secs(5);
/// The longest a wait for a reset or a retry sleeps before it looks at the clock again: it
/// waits for a time of day, and the clock a sleep runs on stops while the Mac sleeps.
const CLOCK_CHECK: Duration = Duration::from_secs(60);

impl Server {
    pub(super) fn start_usage_refreshes(&mut self) {
        for agent_id in self.agents_with_readers() {
            let accounts: Vec<AccountId> = self
                .accounts
                .get(&agent_id)
                .accounts
                .iter()
                .map(|account| account.id)
                .collect();
            for account in std::iter::once(None).chain(accounts.into_iter().map(Some)) {
                self.read_at_next_reset(&agent_id, account);
            }
        }
        let inputs = self.inputs.clone();
        self.runtime.spawn(async move {
            loop {
                tokio::time::sleep(REFRESH_INTERVAL).await;
                let refresh = Input::Run(Box::new(|server: &mut Server| server.refresh_usage()));
                if inputs.unbounded_send(refresh).is_err() {
                    break;
                }
            }
        });
    }

    /// Reads every account not read lately, while an app is open: those of each installed agent
    /// with a reader that may be polled, and any account with a window reset since its read.
    pub(super) fn refresh_usage(&mut self) {
        if !self
            .clients
            .values()
            .any(|client| client.subscribed_to_session)
        {
            return;
        }
        let now = SystemTime::now();
        let mut due = Vec::new();
        for agent_id in self.agents_with_readers() {
            let accounts = self.accounts.get(&agent_id);
            let polls = self.polls_usage(&agent_id);
            for account in &accounts.accounts {
                let read = account.status.as_ref();
                let is_old = read.is_none_or(|read| {
                    now.duration_since(read.read_at)
                        .is_ok_and(|age| age >= STALE_AFTER)
                });
                // A window that reset since the read, while no app was open to read it then,
                // is out of date however recent the read.
                let is_stale = (polls && is_old) || read.is_some_and(|read| reset_since(read, now));
                if is_stale
                    && !self.backs_off(&agent_id, Some(account.id), now)
                    && self.usage_reader(&agent_id, Some(account.id)).is_some()
                {
                    due.push((agent_id.clone(), Some(account.id)));
                }
            }
        }
        for (index, (agent_id, account)) in due.into_iter().enumerate() {
            self.spawn_then(
                tokio::time::sleep(STAGGER * index as u32),
                move |server, ()| server.read_usage(&agent_id, account),
            );
        }
    }

    /// Reads the account if its agent has a reader and it's still there.
    pub(super) fn read_account_if_it_can(
        &mut self,
        agent_id: &AgentId,
        account: Option<AccountId>,
    ) {
        let is_there = account.is_none_or(|id| self.accounts.get(agent_id).account(id).is_some());
        if let Some(reader) = self.usage_reader(agent_id, account)
            && is_there
        {
            self.read_account(agent_id, account, reader);
        }
    }

    /// Reads the account now, or once the read of it under way ends. A read that fails leaves the
    /// last one, and says why until one works (Add Account's dialog shows it); a logged-out
    /// account keeps what it had too.
    pub(super) fn read_account(
        &mut self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        reader: Reader,
    ) {
        if !self.reading_accounts.insert((agent_id.clone(), account)) {
            // The read under way runs with what the account had as it started (its Network
            // exit's route, its login), so another follows it.
            self.accounts_to_read_again
                .insert((agent_id.clone(), account));
            return;
        }
        self.accounts.update(agent_id, |accounts| {
            accounts.set_read_error(account, None);
        });
        let started = Instant::now();
        let command = self.agent_command(agent_id, account, true);
        let http = self.account_http_client(agent_id, account);
        let folder = accounts::reader_folder(&self.data_dir, agent_id);
        let lock = self.account_lock(agent_id, account);
        let read = async move {
            let _held = lock.lock().await;
            reader.read(command.await?, http?, &folder?).await
        };
        let agent_id = agent_id.clone();
        self.spawn_then(read, move |server, read: Result<Read>| {
            server.reading_accounts.remove(&(agent_id.clone(), account));
            match read {
                Ok(read) => server.keep_read(&agent_id, account, read),
                Err(error) => {
                    log::error!("reading {agent_id}'s usage: {error:#}");
                    server.accounts.update(&agent_id, |accounts| {
                        accounts.set_read_error(account, Some(format!("{error:#}")));
                    });
                    server.back_off(&agent_id, account, ReadFailure::of(&error));
                }
            }
            let key = (agent_id.clone(), account);
            let read_again = server.accounts_to_read_again.remove(&key);
            server.wait_for_limits_found(&agent_id, account, started);
            // Unless a read started just now, with what the account has now.
            if read_again && !server.reading_accounts.contains(&key) {
                server.read_account_if_it_can(&agent_id, account);
            }
        });
    }

    /// Uses one of the account's limit resets through its reader, answered with the outcome.
    /// Tries of one use share an attempt, kept until the agent answers it (t3code's
    /// `ResetCreditCoordinator`), so one that timed out and is tried again can't spend twice.
    pub(super) fn use_limit_reset(
        &mut self,
        client: ClientId,
        id: u64,
        agent_id: AgentId,
        account: Option<AccountId>,
    ) {
        let reader = self.limit_reset_reader(&agent_id, account);
        let reader = match reader {
            Ok(reader) => reader,
            Err(error) => return self.respond(client, id, Err(error)),
        };
        let attempt = self
            .limit_reset_attempts
            .entry((agent_id.clone(), account))
            .or_insert_with(|| uuid::Uuid::new_v4().to_string())
            .clone();
        let command = self.agent_command(&agent_id, account, true);
        let http = self.account_http_client(&agent_id, account);
        let folder = accounts::reader_folder(&self.data_dir, &agent_id);
        let lock = self.account_lock(&agent_id, account);
        let reset = {
            let attempt = attempt.clone();
            async move {
                let _held = lock.lock().await;
                reader
                    .use_limit_reset(command.await?, http?, &folder?, &attempt)
                    .await
            }
        };
        self.spawn_then(reset, move |server, used: Result<LimitResetUse>| {
            let answer = used.and_then(|used| {
                let key = (agent_id.clone(), account);
                // A later click has its own attempt once this one is answered.
                if server.limit_reset_attempts.get(&key) == Some(&attempt) {
                    server.limit_reset_attempts.remove(&key);
                }
                if let Some(read) = used
                    .read
                    .with_context(|| format!("reading {agent_id}'s usage after a reset"))
                    .log_err()
                {
                    server.keep_read(&agent_id, account, read);
                }
                match used.outcome {
                    LimitResetOutcome::Reset | LimitResetOutcome::AlreadyRedeemed => {
                        Ok(Response::Ok)
                    }
                    // t3code's wording. Codex says it while no limit is reached, as Claude's
                    // `not_limited` that t3code reads the same way.
                    LimitResetOutcome::NothingToReset => Err(anyhow!("nothing to reset right now")),
                    LimitResetOutcome::NoCredit => Err(anyhow!("no reset credit left")),
                }
            });
            server.respond(client, id, answer);
        });
    }

    /// The reader of an account whose last read says it has a limit reset.
    fn limit_reset_reader(&self, agent_id: &AgentId, account: Option<AccountId>) -> Result<Reader> {
        let accounts = self.accounts.get(agent_id);
        if let Some(id) = account {
            accounts.account(id).context("there's no such account")?;
        }
        accounts
            .status(account)
            .and_then(|read| read.status.limit_resets)
            .context("the account has no limit resets")?;
        self.usage_reader(agent_id, account)
            .with_context(|| format!("agentZ can't read {}'s usage", self.agent_name(agent_id)))
    }

    /// Keeps what a read found. A logged-out account keeps what it had. The first read to find
    /// an account Add Account made logged in, with another listed account's login, is that
    /// account logged in again: the new one is removed, and named as a duplicate for Add
    /// Account to say so.
    fn keep_read(&mut self, agent_id: &AgentId, account: Option<AccountId>, read: Read) {
        if let Some(id) = account
            && read.logged_in != Some(false)
            && self.added_accounts.remove(&(agent_id.clone(), id))
            && let Some(email) = read.status.email.clone()
            && self
                .accounts
                .get(agent_id)
                .listed_with_login(&read.status, account)
                .is_some()
        {
            match self.remove_account(agent_id, id) {
                Ok(()) => {
                    self.accounts.update(agent_id, |accounts| {
                        accounts.duplicate = Some(DuplicateLogin { account: id, email });
                    });
                    return;
                }
                Err(error) => log::error!("couldn't remove a duplicate account: {error:#}"),
            }
        }
        if read.logged_in == Some(false) {
            self.back_off(agent_id, account, ReadFailure::LoginRefused);
            self.synced_login_refused(agent_id, account);
        } else if let Some((_, retry)) = self.usage_backoffs.remove(&(agent_id.clone(), account)) {
            retry.abort();
        }
        let is_back = read.logged_in == Some(true)
            && self.accounts.get(agent_id).logged_in(account) != Some(true);
        self.accounts.update(agent_id, |accounts| {
            accounts.set_read_error(account, None);
            if let Some(logged_in) = read.logged_in {
                accounts.set_logged_in(account, logged_in);
            }
            if read.logged_in != Some(false) {
                let mut status = read.status;
                // Claude's long-lived login doesn't say who it is: its source does.
                if let Some(from) = account
                    .and_then(|id| accounts.account(id))
                    .and_then(|found| found.synced_from.as_ref())
                {
                    from.identity.fill(&mut status);
                }
                accounts.set_status(
                    account,
                    StatusRead {
                        status,
                        read_at: SystemTime::now(),
                    },
                );
            }
        });
        if is_back {
            self.account_logged_in(agent_id, account, None);
        }
        self.read_at_next_reset(agent_id, account);
    }

    /// Reads the account again at the earliest reset its last read names, so no window shows
    /// what was used before it reset for longer than the read takes. A later read that names
    /// another reset moves the wait.
    pub(super) fn read_at_next_reset(&mut self, agent_id: &AgentId, account: Option<AccountId>) {
        let now = SystemTime::now();
        let next = self
            .accounts
            .get(agent_id)
            .status(account)
            .and_then(|read| resets(&read.status).filter(|at| *at > now).min());
        let key = (agent_id.clone(), account);
        if self.reset_reads.get(&key).map(|(at, _)| *at) == next {
            return;
        }
        if let Some((_, wait)) = self.reset_reads.remove(&key) {
            wait.abort();
        }
        let Some(at) = next else {
            return;
        };
        let inputs = self.inputs.clone();
        let wait = {
            let agent_id = agent_id.clone();
            self.runtime.spawn(async move {
                sleep_until(at + AFTER_RESET).await;
                let read = Input::Run(Box::new(move |server: &mut Server| {
                    server.read_at_reset(&agent_id, account, at)
                }));
                inputs.unbounded_send(read).ok();
            })
        };
        self.reset_reads.insert(key, (at, wait.abort_handle()));
    }

    /// The read [`Self::read_at_next_reset`] waited for. With no app open it waits for one:
    /// [`Self::refresh_usage`] reads an account with a window reset since its last read.
    fn read_at_reset(&mut self, agent_id: &AgentId, account: Option<AccountId>, at: SystemTime) {
        let key = (agent_id.clone(), account);
        if self
            .reset_reads
            .get(&key)
            .is_none_or(|(next, _)| *next != at)
        {
            return;
        }
        self.reset_reads.remove(&key);
        if self
            .clients
            .values()
            .any(|client| client.subscribed_to_session)
            && !self.backs_off(agent_id, account, SystemTime::now())
        {
            self.read_usage(agent_id, account);
        }
    }

    /// Whether the account's timed reads wait after a failed read.
    fn backs_off(&self, agent_id: &AgentId, account: Option<AccountId>, now: SystemTime) -> bool {
        self.usage_backoffs
            .get(&(agent_id.clone(), account))
            .is_some_and(|(backoff, _)| backoff.holds(now))
    }

    /// Holds the account's timed reads back after a failed read, and reads it again once the
    /// wait ends.
    fn back_off(&mut self, agent_id: &AgentId, account: Option<AccountId>, failure: ReadFailure) {
        let key = (agent_id.clone(), account);
        let previous = self.usage_backoffs.remove(&key).map(|(backoff, retry)| {
            retry.abort();
            backoff
        });
        let backoff = UsageBackoff::after(failure, previous.as_ref(), SystemTime::now());
        log::info!(
            "reading {agent_id}'s usage again in {}s",
            backoff
                .retry_at
                .duration_since(SystemTime::now())
                .unwrap_or_default()
                .as_secs()
        );
        let inputs = self.inputs.clone();
        let retry = {
            let agent_id = agent_id.clone();
            self.runtime.spawn(async move {
                sleep_until(backoff.retry_at).await;
                let read = Input::Run(Box::new(move |server: &mut Server| {
                    server.read_after_backoff(&agent_id, account, backoff.retry_at)
                }));
                inputs.unbounded_send(read).ok();
            })
        };
        self.usage_backoffs
            .insert(key, (backoff, retry.abort_handle()));
    }

    /// The read [`Self::back_off`] waited for. With no app open it waits for one:
    /// [`Self::refresh_usage`] reads the account once its wait is over. An agent that isn't
    /// polled is read again only for a reset its last read missed.
    fn read_after_backoff(
        &mut self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        retry_at: SystemTime,
    ) {
        let waited_for = self
            .usage_backoffs
            .get(&(agent_id.clone(), account))
            .is_some_and(|(backoff, _)| backoff.retry_at == retry_at);
        let missed_reset = self
            .accounts
            .get(agent_id)
            .status(account)
            .is_some_and(|read| reset_since(read, SystemTime::now()));
        if waited_for
            && (self.polls_usage(agent_id) || missed_reset)
            && self
                .clients
                .values()
                .any(|client| client.subscribed_to_session)
        {
            self.read_usage(agent_id, account);
        }
    }

    pub(super) fn account_lock(
        &mut self,
        agent_id: &AgentId,
        account: Option<AccountId>,
    ) -> Arc<tokio::sync::Mutex<()>> {
        self.account_locks
            .entry((agent_id.clone(), account))
            .or_default()
            .clone()
    }

    /// The account's reader: an account that logs in with a key has its key login's, if that
    /// has one. A thread with no account (on the agent's own login, from before) has none, nor
    /// does a paused account, whose usage isn't read until it's on again.
    pub(super) fn usage_reader(
        &self,
        agent_id: &AgentId,
        account: Option<AccountId>,
    ) -> Option<Reader> {
        account?;
        if self.is_paused(agent_id, account) {
            return None;
        }
        let description = self.account_description(agent_id)?;
        let key_reader = description
            .key_login
            .and_then(|key_login| key_login.reader)
            .filter(|_| self.accounts.get(agent_id).logs_in_with_key(account));
        key_reader.or(description.reader)
    }

    /// Whether the agent's usage may be read every 5 minutes. Every agent is read at its
    /// resets.
    fn polls_usage(&self, agent_id: &AgentId) -> bool {
        self.account_description(agent_id)
            .is_none_or(|description| !description.no_usage_polling)
    }

    /// The custom agents and installed registry agents whose usage agentZ can read, on any of
    /// their accounts.
    fn agents_with_readers(&self) -> Vec<AgentId> {
        let custom = self.custom_agents.keys().cloned();
        let installed = self
            .registry
            .agents()
            .iter()
            .map(|agent| agent.id().clone())
            .filter(|agent_id| {
                !self.custom_agents.contains_key(agent_id)
                    && self.registry.install_state(agent_id).is_installed()
            });
        custom
            .chain(installed)
            .filter(|agent_id| {
                self.account_description(agent_id)
                    .is_some_and(|description| {
                        description.reader.is_some()
                            || description
                                .key_login
                                .is_some_and(|key_login| key_login.reader.is_some())
                    })
            })
            .collect()
    }
}

/// Sleeps until the time of day `at` ([`CLOCK_CHECK`]).
async fn sleep_until(at: SystemTime) {
    loop {
        let remaining = at.duration_since(SystemTime::now()).unwrap_or_default();
        if remaining.is_zero() {
            break;
        }
        tokio::time::sleep(remaining.min(CLOCK_CHECK)).await;
    }
}

/// When each of the read's windows resets, in every pool.
fn resets(status: &AccountStatus) -> impl Iterator<Item = SystemTime> + '_ {
    status
        .windows
        .iter()
        .chain(status.other_pools.iter().flat_map(|pool| &pool.windows))
        .filter_map(|window| window.resets_at)
}

/// Whether a window reset since the read, so what it says of that window is out of date.
fn reset_since(read: &StatusRead, now: SystemTime) -> bool {
    resets(&read.status).any(|resets_at| read.read_at < resets_at && resets_at <= now)
}
