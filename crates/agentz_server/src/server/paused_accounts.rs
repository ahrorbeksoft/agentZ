//! Pausing an account (design/upstream-features topic 10): its card's Enabled switch
//! ([`agentz_protocol::accounts::AccountChoices::paused`]). Off, its usage isn't read
//! ([`Server::usage_reader`]), nothing new picks it ([`AgentAccounts::offered`]), and a draft on
//! it moves to the account that takes New Threads now. Threads already on it keep it. On again,
//! it's read at once.
//!
//! [`AgentAccounts::offered`]: agentz_protocol::accounts::AgentAccounts::offered

use agentz_protocol::accounts::{AccountChange, AccountId};
use agentz_protocol::agents::AgentId;
use anyhow::Result;
use projects::ThreadId;

use super::Server;

impl Server {
    /// Whether the account's Enabled is off.
    pub(super) fn is_paused(&self, agent_id: &AgentId, account: Option<AccountId>) -> bool {
        self.accounts
            .all()
            .get(agent_id)
            .is_some_and(|accounts| accounts.is_paused(account))
    }

    /// Turns the account's Enabled off (`paused`) or on again.
    pub(super) fn set_account_paused(
        &mut self,
        agent_id: &AgentId,
        account: AccountId,
        paused: bool,
    ) -> Result<()> {
        self.accounts.update(agent_id, |accounts| {
            accounts.change(Some(account), AccountChange::SetPaused(paused))
        })?;
        if paused {
            // A draft has nothing of a login's yet, so it starts again on the account for new
            // threads, as one made while the agent had no account does.
            let drafts: Vec<ThreadId> = self
                .projects
                .threads()
                .iter()
                .filter(|thread| {
                    thread.is_draft
                        && thread.account == Some(account)
                        && thread.agent_id.as_deref() == Some(&*agent_id.0)
                })
                .map(|thread| thread.id)
                .collect();
            for thread_id in drafts {
                self.projects.set_thread_account(thread_id, None);
            }
        } else {
            self.read_usage(agent_id, Some(account));
        }
        // Drafts made while every account was paused take this one once it's on.
        self.give_drafts_the_account(agent_id);
        Ok(())
    }
}
