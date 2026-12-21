//! An account's limits from its running agent over ACP, where the agent offers them (the
//! `quota` capability: Claude Agent, Codex ACP): the snapshot `quota/status` answers in place
//! of the reader's read, at the same times the reader would have run (after a turn, every 5
//! minutes, at a reset), and every snapshot the agent pushes as its limits change
//! (`quota/status_update`). The reader still reads the login (email, plan), so a snapshot
//! only lands on an account read once; it reads the limits too where no thread of the account
//! runs, its agent doesn't offer them, or it has nothing to say yet (Claude Agent reads them
//! from a live session). A turn that ends with the quota-exceeded error (-32003) names when
//! its limit resets, which Continue at Reset waits for.

use std::time::{Instant, SystemTime};

use agent_client_protocol::v1::schema as acp;
use agent_thread::AgentThread;
use agentz_protocol::accounts::{AccountId, StatusRead};
use agentz_protocol::agents::AgentId;
use anyhow::Result;
use projects::ThreadId;

use super::Server;
use crate::accounts;

impl Server {
    /// Reads the account's limits: from a running agent of it that reports them, else with
    /// its reader.
    pub(super) fn read_usage(&mut self, agent_id: &AgentId, account: Option<AccountId>) {
        if !self.read_quota(agent_id, account) {
            self.read_account_if_it_can(agent_id, account);
        }
    }

    /// A running agent of the account that reports its quota over ACP.
    fn quota_source(&self, agent_id: &AgentId, account: Option<AccountId>) -> Option<&AgentThread> {
        let threads = self.threads.iter().filter_map(|(thread_id, thread)| {
            let found = self.projects.thread(*thread_id)?;
            (found.agent_id.as_deref() == Some(&*agent_id.0) && found.account == account)
                .then_some(thread)
        });
        let login_sessions = self
            .login_sessions
            .values()
            .filter(|session| &session.agent_id == agent_id && session.account == account)
            .map(|session| &session.thread);
        threads
            .chain(login_sessions)
            .find(|thread| thread.offers_quota())
    }

    /// Asks a running agent of the account for its quota, when one reports it and the reader
    /// has read the login. Whether it did.
    fn read_quota(&mut self, agent_id: &AgentId, account: Option<AccountId>) -> bool {
        if account.is_none()
            || self.is_paused(agent_id, account)
            || self.accounts.get(agent_id).status(account).is_none()
        {
            return false;
        }
        let Some(read) = self
            .quota_source(agent_id, account)
            .and_then(AgentThread::read_quota)
        else {
            return false;
        };
        let key = (agent_id.clone(), account);
        if !self.reading_accounts.insert(key.clone()) {
            self.accounts_to_read_again.insert(key);
            return true;
        }
        let started = Instant::now();
        let agent_id = agent_id.clone();
        self.spawn_then(read, move |server, read: Result<Vec<acp::QuotaPool>>| {
            server.reading_accounts.remove(&key);
            let kept = match read {
                Ok(pools) => server.keep_quota(&agent_id, account, &pools),
                Err(error) => {
                    log::warn!("reading {agent_id}'s quota: {error:#}");
                    false
                }
            };
            if !kept {
                // Nothing to say yet, or it failed: the reader reads it as before.
                server.accounts_to_read_again.remove(&key);
                server.read_account_if_it_can(&agent_id, account);
                return;
            }
            server.wait_for_limits_found(&agent_id, account, started);
            if server.accounts_to_read_again.remove(&key) && !server.reading_accounts.contains(&key)
            {
                server.read_account_if_it_can(&agent_id, account);
            }
        });
        true
    }

    /// The agent's snapshot as the account's limits, over what the reader read of its login.
    /// Whether it had any.
    pub(super) fn keep_quota(
        &mut self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        pools: &[acp::QuotaPool],
    ) -> bool {
        // A paused account's usage isn't read, so what its threads push isn't kept either.
        if pools.is_empty() || account.is_none() || self.is_paused(agent_id, account) {
            return false;
        }
        let Some(mut status) = self
            .accounts
            .get(agent_id)
            .status(account)
            .map(|read| read.status.clone())
        else {
            return false;
        };
        accounts::apply_quota(&mut status, pools);
        if let Some((_, retry)) = self.usage_backoffs.remove(&(agent_id.clone(), account)) {
            retry.abort();
        }
        self.accounts.update(agent_id, |accounts| {
            accounts.set_read_error(account, None);
            accounts.set_status(
                account,
                StatusRead {
                    status,
                    read_at: SystemTime::now(),
                },
            );
        });
        self.read_at_next_reset(agent_id, account);
        true
    }

    /// The thread's turn ended with the quota-exceeded error: its account is at a limit until
    /// the time the agent named, which Continue at Reset waits for.
    pub(super) fn quota_exceeded(
        &mut self,
        thread_id: ThreadId,
        agent_id: &AgentId,
        account: Option<AccountId>,
    ) {
        let now = SystemTime::now();
        let Some(resets_at) = self
            .threads
            .get(&thread_id)
            .and_then(AgentThread::quota_exceeded)
            .and_then(|exceeded| exceeded.resets_at)
            .filter(|resets_at| *resets_at > now)
        else {
            return;
        };
        self.quota_limits
            .insert((agent_id.clone(), account), resets_at);
    }

    /// When the limit the account's agent last said it's at resets, while that's to come.
    pub(super) fn quota_limit(
        &self,
        agent_id: &AgentId,
        account: Option<AccountId>,
    ) -> Option<SystemTime> {
        self.quota_limits
            .get(&(agent_id.clone(), account))
            .copied()
            .filter(|resets_at| *resets_at > SystemTime::now())
    }
}
