//! Reading an agent's models again as its tab is opened. A tab that isn't this composer's
//! session shows what its account offered last time, read when its last session opened; opening
//! the tab starts the agent on that account with no prompt, as Settings' agent page does, and
//! the server learns what it offers now. An account never read (`logged_in` unknown) starts the
//! same way when nothing is known of its models; one known logged out doesn't, as it may begin
//! a login by itself. Until then the tab keeps showing the last offer, or that it is loading,
//! and the new one takes its place as the account's settings change.
//!
//! An agent takes seconds of processor time and hundreds of megabytes to start, so one whose
//! models are known isn't started again for a while, nor for a tab only passed on the way to
//! another.

use std::collections::HashMap;
use std::time::Duration;

use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::{AgentId, InstallState};
use agentz_protocol::thread::ConnectionStatus;
use gpui::{App, AppContext as _, Context, Entity, Global, SharedString, Subscription};
use web_time::Instant;

use super::{ModelPicker, PickerTab};
use crate::machines::MachineId;
use crate::thread_entity::AgentThread;

/// How long what an account offers is taken to stay as it was read.
const READ_STAYS: Duration = Duration::from_secs(15 * 60);
/// How long a tab whose models are known stays open before they're read again.
const READ_AFTER: Duration = Duration::from_millis(300);

/// The accounts whose offers a picker read, for the pickers after it: each opening makes a new
/// one.
#[derive(Default)]
struct ReadOffers(HashMap<(MachineId, AgentId, AccountId), ReadOffer>);

impl Global for ReadOffers {}

struct ReadOffer {
    at: Instant,
    what: OfferedBy,
}

/// What an account's offers depend on: read again once any of it changes.
#[derive(Clone, PartialEq)]
struct OfferedBy {
    version: Option<String>,
    email: Option<String>,
    plan: Option<String>,
}

/// An agent started to learn what it offers.
pub(super) enum OfferRead {
    /// Until its session opens or can't.
    Running {
        _session: Entity<AgentThread>,
        _done: Subscription,
    },
    Done,
    /// It asked for a login, which its account wasn't known to lack.
    LoggedOut,
    /// Why it couldn't start. Opening the tab again tries again.
    Failed(SharedString),
}

impl ModelPicker {
    /// Starts the target's agent once while the picker is open, unless what it offers was read
    /// a short while ago, it's the composer's own (its session reports its options already) or
    /// its account is known logged out: an agent started logged out may begin a login by
    /// itself. An account whose login is unknown starts too when nothing is known of its models
    /// yet, as Settings' agent page does.
    pub(super) fn read_offers(&mut self, target: usize, cx: &mut Context<Self>) {
        if !self.can_read_offers(target) {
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
        let is_known = !self.target_data(target).models.is_empty();
        if logged_in != Some(true) && (logged_in.is_some() || is_known) {
            return;
        }
        if !is_known {
            self.start_offer_read(target, cx);
            return;
        }
        let agent_id = picker_target.agent_id.clone();
        let is_fresh = cx.try_global::<ReadOffers>().is_some_and(|offers| {
            let key = (self.client.read(cx).machine(), agent_id.clone(), account);
            offers.0.get(&key).is_some_and(|read| {
                cx.background_executor().now() - read.at < READ_STAYS
                    && read.what == self.offered_by(&agent_id, account, cx)
            })
        });
        if is_fresh {
            return;
        }
        // Another tab opened meanwhile takes its place.
        self._waiting_read = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(READ_AFTER).await;
            this.update(cx, |this, cx| {
                if this.active_tab == PickerTab::Target(target) && this.can_read_offers(target) {
                    this.start_offer_read(target, cx);
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// Whether the target's agent wasn't started yet, or couldn't start.
    fn can_read_offers(&self, target: usize) -> bool {
        matches!(
            self.offer_reads.get(&target),
            None | Some(OfferRead::Failed(_))
        )
    }

    fn offered_by(&self, agent_id: &AgentId, account: AccountId, cx: &App) -> OfferedBy {
        let client = self.client.read(cx);
        let version = match client.registry().read(cx).install_state(agent_id) {
            InstallState::Installed { version, .. } => Some(version.to_string()),
            _ => None,
        };
        let status = client
            .agent_accounts(agent_id)
            .and_then(|accounts| accounts.account(account))
            .and_then(|account| account.status.as_ref())
            .map(|read| &read.status);
        OfferedBy {
            version,
            email: status.and_then(|status| status.email.clone()),
            plan: status.and_then(|status| status.plan.clone()),
        }
    }

    fn start_offer_read(&mut self, target: usize, cx: &mut Context<Self>) {
        let Some(picker_target) = self.targets.get(target) else {
            return;
        };
        let Some(account) = picker_target.account else {
            return;
        };
        let client = self.client.clone();
        let agent_id = picker_target.agent_id.clone();
        let agent_name = picker_target.agent_name.clone();
        let read_agent = agent_id.clone();
        let session = cx.new(|cx| {
            AgentThread::open_login_session(client, agent_id, Some(account), agent_name, cx)
        });
        // The server keeps what the session offers in the account's settings, which the
        // picker reads again as they change; the agent itself is stopped once it has told.
        let done = cx.observe(&session, move |this, session, cx| {
            let key = (this.client.read(cx).machine(), read_agent.clone(), account);
            let read = match session.read(cx).status() {
                ConnectionStatus::Connecting => return,
                ConnectionStatus::Ready => OfferRead::Done,
                ConnectionStatus::AuthRequired => OfferRead::LoggedOut,
                ConnectionStatus::Failed(error) => OfferRead::Failed(error.clone()),
            };
            let offer = matches!(read, OfferRead::Done).then(|| ReadOffer {
                at: cx.background_executor().now(),
                what: this.offered_by(&read_agent, account, cx),
            });
            let offers = &mut cx.default_global::<ReadOffers>().0;
            match offer {
                Some(offer) => offers.insert(key, offer),
                None => offers.remove(&key),
            };
            this.offer_reads.insert(target, read);
            cx.notify();
        });
        self.offer_reads.insert(
            target,
            OfferRead::Running {
                _session: session,
                _done: done,
            },
        );
    }

    /// Whether the target can't start without a login: its account is logged out, or it has
    /// none.
    pub(super) fn needs_login(&self, target: usize, cx: &App) -> bool {
        if matches!(self.offer_reads.get(&target), Some(OfferRead::LoggedOut)) {
            return true;
        }
        self.targets.get(target).is_some_and(|target| {
            let accounts = self.client.read(cx).agent_accounts(&target.agent_id);
            target.account.is_none()
                || accounts.and_then(|accounts| accounts.logged_in(target.account)) == Some(false)
        })
    }

    /// Whether this target's agent is still starting to read what it offers.
    pub(super) fn is_reading_offers(&self, target: usize) -> bool {
        matches!(
            self.offer_reads.get(&target),
            Some(OfferRead::Running { .. })
        )
    }

    /// Why this target's agent couldn't start to say what it offers.
    pub(super) fn read_failure(&self, target: usize) -> Option<&SharedString> {
        match self.offer_reads.get(&target) {
            Some(OfferRead::Failed(error)) => Some(error),
            _ => None,
        }
    }

    /// In place of the models of the agent the composer is on, which hasn't listed any: what
    /// it waits for, as the thread under the picker says it.
    pub(super) fn no_models_line(&self, target: usize, cx: &App) -> SharedString {
        let name = self
            .targets
            .get(target)
            .map(|target| target.agent_name.clone())
            .unwrap_or_default();
        match self.thread.read(cx).status() {
            ConnectionStatus::AuthRequired => format!("Log in to {name} to see its models").into(),
            ConnectionStatus::Failed(_) => format!("{name} couldn't start").into(),
            ConnectionStatus::Connecting | ConnectionStatus::Ready => {
                "Models load when this agent starts".into()
            }
        }
    }
}
