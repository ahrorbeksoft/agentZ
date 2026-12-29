//! Reading an agent's models again as its tab is opened. A tab that isn't this composer's
//! session shows what its account offered last time, read when its last session opened; opening
//! the tab starts the agent on that account with no prompt, as Settings' agent page does, and
//! the server learns what it offers now. An account never read (`logged_in` unknown) starts the
//! same way when nothing is known of its models; one known logged out doesn't, as it may begin
//! a login by itself. Until then the tab keeps showing the last offer, or that it is loading,
//! and the new one takes its place as the account's settings change.

use agentz_protocol::thread::ConnectionStatus;
use gpui::{App, AppContext as _, Context, Entity, Subscription};

use super::ModelPicker;
use crate::thread_entity::AgentThread;

/// An agent started to learn what it offers, until its session opens or can't.
pub(super) struct OfferRead {
    _session: Entity<AgentThread>,
    _done: Subscription,
}

impl ModelPicker {
    /// Starts the target's agent once while the picker is open, unless it's the composer's own
    /// (its session reports its options already) or its account is known logged out: an agent
    /// started logged out may begin a login by itself. An account whose login is unknown starts
    /// too when nothing is known of its models yet, as Settings' agent page does.
    pub(super) fn read_offers(&mut self, target: usize, cx: &mut Context<Self>) {
        if self.offer_reads.contains_key(&target) {
            return;
        }
        let Some(picker_target) = self.targets.get(target) else {
            return;
        };
        if picker_target.has_session || picker_target.is_current {
            return;
        }
        let Some(account) = picker_target.account else {
            return;
        };
        let logged_in = self
            .client
            .read(cx)
            .agent_accounts(&picker_target.agent_id)
            .and_then(|accounts| accounts.account(account))
            .map(|account| account.logged_in);
        let Some(logged_in) = logged_in else {
            return;
        };
        let unknown_without_models =
            logged_in.is_none() && self.target_data(target).models.is_empty();
        if logged_in != Some(true) && !unknown_without_models {
            return;
        }
        let client = self.client.clone();
        let agent_id = picker_target.agent_id.clone();
        let agent_name = picker_target.agent_name.clone();
        let session = cx.new(|cx| {
            AgentThread::open_login_session(client, agent_id, Some(account), agent_name, cx)
        });
        // The server keeps what the session offers in the account's settings, which the
        // picker reads again as they change; the agent itself is stopped once it has told.
        let done = cx.observe(&session, move |this, session, cx| {
            if *session.read(cx).status() != ConnectionStatus::Connecting {
                this.offer_reads.insert(target, None);
                cx.notify();
            }
        });
        self.offer_reads.insert(
            target,
            Some(OfferRead {
                _session: session,
                _done: done,
            }),
        );
    }

    /// Whether the target can't start without a login: its account is logged out, or it has
    /// none.
    pub(super) fn needs_login(&self, target: usize, cx: &App) -> bool {
        self.targets.get(target).is_some_and(|target| {
            let accounts = self.client.read(cx).agent_accounts(&target.agent_id);
            target.account.is_none()
                || accounts.and_then(|accounts| accounts.logged_in(target.account)) == Some(false)
        })
    }

    /// Whether this target's agent is still starting to read what it offers.
    pub(super) fn is_reading_offers(&self, target: usize) -> bool {
        matches!(self.offer_reads.get(&target), Some(Some(_)))
    }
}
