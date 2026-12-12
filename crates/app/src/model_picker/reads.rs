//! Reading an agent's models again as its tab is opened. A tab that isn't this composer's
//! session shows what its account offered last time, read when its last session opened; opening
//! the tab starts the agent on that account with no prompt, as Settings' agent page does, and
//! the server learns what it offers now. Until then the tab keeps showing the last offer, with
//! nothing shown loading, and the new one takes its place as the account's settings change.

use agentz_protocol::thread::ConnectionStatus;
use gpui::{AppContext as _, Context, Entity, Subscription};

use super::ModelPicker;
use crate::thread_entity::AgentThread;

/// An agent started to learn what it offers, until its session opens or can't.
pub(super) struct OfferRead {
    _session: Entity<AgentThread>,
    _done: Subscription,
}

impl ModelPicker {
    /// Starts the target's agent once while the picker is open, unless it's the composer's own
    /// (its session reports its options already) or its account isn't logged in: an agent
    /// started logged out may begin a login by itself.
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
            .is_some_and(|account| account.logged_in == Some(true));
        if !logged_in {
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
}
