//! Stats' model (`design/usage-stats`): every connected machine is asked what its agents
//! used in the range ([`Request::UsageStats`]), each answer kept as it arrives with the
//! machine's state for the menu and the foot (round topic 17 A), and the answers are added up by
//! [`merge`]. A machine still scanning is asked again until it's done.

mod merge;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use agentz_protocol::agents::AgentId;
use agentz_protocol::usage_stats::{
    ModelPrice, ScanProgress, UsageAccount, UsageRange, UsageStats, UsageStatsQuery,
};
use agentz_protocol::{CAPABILITY_USAGE_STATS, Request, Response};
use anyhow::{Result, anyhow};
use futures::FutureExt as _;
use futures::future::BoxFuture;
use gpui::{App, AppContext as _, Context, Entity, Task};
use ui::SharedString;
use util::ResultExt as _;

use crate::machines::{MachineId, Machines};
use crate::server_client::ServerClient;
use crate::stats_view::StatsRange;

pub use merge::{
    AccountKey, Answer, ChartBar, Figures, MergedStats, ModelKey, ProjectKey, Row, StatsFilter,
    merge,
};

/// How soon a machine that answered while scanning is asked again.
const SCANNING_ASK_AGAIN: Duration = Duration::from_secs(1);

/// The range in the app's time zone, up to today: hours for Past 24h, else days.
fn usage_range(range: StatsRange, today: jiff::civil::Date) -> UsageRange {
    if range == StatsRange::Day {
        return UsageRange::Hours(24);
    }
    let days = range.days() as i64;
    let since = today
        .checked_sub(jiff::Span::new().days(days - 1))
        .unwrap_or(today);
    UsageRange::Days {
        since: since.to_string(),
        until: today.to_string(),
    }
}

/// Where a machine's answer is, for the machine menu's states and the foot's sentences.
#[derive(Clone, Debug, PartialEq)]
pub enum MachineState {
    Asking,
    /// It answered with what it has read so far.
    Scanning(ScanProgress),
    Answered,
    /// Not connected: "devbox1 can't be reached; its usage isn't counted."
    CantBeReached,
    /// Its server is older than Stats.
    UpdateRequired,
    Failed(SharedString),
}

impl MachineState {
    /// Its figures are all there.
    pub fn is_done(&self) -> bool {
        *self == Self::Answered
    }
}

pub struct MachineStats {
    pub machine: MachineId,
    pub state: MachineState,
    /// Its last answer for the range, kept while it's asked again.
    pub answer: Option<UsageStats>,
}

/// Stats' answers from every machine, for the range last asked.
pub struct UsageStatsStore {
    range: StatsRange,
    /// The agents whose own homes are read for External, as last asked.
    external: BTreeSet<AgentId>,
    machines: Vec<MachineStats>,
    /// Bumped with each ask, so a late answer to an older one is dropped.
    asked: u64,
    _asking: Vec<Task<()>>,
}

impl UsageStatsStore {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self {
            range: StatsRange::default(),
            external: BTreeSet::new(),
            machines: Vec::new(),
            asked: 0,
            _asking: Vec::new(),
        })
    }

    #[cfg(test)]
    pub(crate) fn set_machines_for_test(&mut self, machines: Vec<MachineStats>) {
        self.machines = machines;
    }

    /// Every machine, in the machines' order, with its state and answer.
    pub fn machines(&self) -> &[MachineStats] {
        &self.machines
    }

    /// The machines whose figures aren't all in, which the foot names.
    pub fn partial(&self) -> impl Iterator<Item = &MachineStats> {
        self.machines
            .iter()
            .filter(|machine| !machine.state.is_done())
    }

    /// Asks every machine for `range`, reading the own homes of `external`'s agents, as
    /// Stats opens or its range or "Include work outside agentZ" changes; `refresh` is
    /// Refresh's, which has each machine scan again now.
    pub fn ask(
        &mut self,
        range: StatsRange,
        external: BTreeSet<AgentId>,
        refresh: bool,
        cx: &mut Context<Self>,
    ) {
        if range != self.range {
            self.machines.clear();
        }
        self.range = range;
        self.external = external;
        self.ask_again_now(refresh, cx);
    }

    /// Asks every machine again what it was last asked, as after Set price.
    pub fn ask_again_now(&mut self, refresh: bool, cx: &mut Context<Self>) {
        self.asked += 1;
        self._asking.clear();
        let clients: Vec<Entity<ServerClient>> = Machines::global(cx).read(cx).clients().to_vec();
        let mut machines = Vec::new();
        for client in clients {
            let machine = client.read(cx).machine();
            let answer = self
                .machines
                .iter_mut()
                .find(|stats| stats.machine == machine)
                .and_then(|stats| stats.answer.take());
            let state = first_state(client.read(cx));
            if state == MachineState::Asking {
                self.ask_machine(client, refresh, cx);
            }
            machines.push(MachineStats {
                machine,
                state,
                answer,
            });
        }
        self.machines = machines;
        cx.notify();
    }

    /// Asks a machine that connected, or connected again, since it was last to be asked, and
    /// notes one that went away before it had answered. One no longer set up is left out.
    pub fn machines_changed(&mut self, cx: &mut Context<Self>) {
        let clients: Vec<Entity<ServerClient>> = Machines::global(cx).read(cx).clients().to_vec();
        let known_before = self.machines.len();
        self.machines.retain(|stats| {
            clients
                .iter()
                .any(|client| client.read(cx).machine() == stats.machine)
        });
        let mut changed = self.machines.len() != known_before;
        for client in clients {
            let machine = client.read(cx).machine();
            let state = first_state(client.read(cx));
            let known = self
                .machines
                .iter_mut()
                .find(|stats| stats.machine == machine);
            let is_stale = match known.as_ref().map(|stats| &stats.state) {
                None => true,
                Some(MachineState::CantBeReached | MachineState::UpdateRequired) => true,
                // Not asked again while it stays connected: it would only fail again.
                Some(
                    MachineState::Asking | MachineState::Scanning(_) | MachineState::Failed(_),
                ) => state == MachineState::CantBeReached,
                Some(MachineState::Answered) => false,
            };
            if !is_stale || known.as_ref().is_some_and(|stats| stats.state == state) {
                continue;
            }
            match known {
                Some(stats) => stats.state = state.clone(),
                None => self.machines.push(MachineStats {
                    machine,
                    state: state.clone(),
                    answer: None,
                }),
            }
            changed = true;
            if state == MachineState::Asking {
                self.ask_machine(client, false, cx);
            }
        }
        if changed {
            cx.notify();
        }
    }

    fn ask_machine(&mut self, client: Entity<ServerClient>, refresh: bool, cx: &mut Context<Self>) {
        let query = query(self.range, &self.external, refresh);
        let machine = client.read(cx).machine();
        let asked = self.asked;
        let response = client.read(cx).usage_stats(query);
        self._asking.push(cx.spawn(async move |this, cx| {
            let result = response.await;
            this.update(cx, |this, cx| {
                if this.asked != asked {
                    return;
                }
                let mut scanning = this.answered(machine, result);
                // Cut off by the connection, it's asked again once the machine is back.
                if !client.read(cx).is_online() {
                    this.lost(machine);
                    scanning = false;
                }
                cx.notify();
                if scanning {
                    this.ask_again(client, cx);
                }
            })
            .log_err();
        }));
    }

    /// Keeps a machine's answer; true while it's still scanning.
    fn answered(&mut self, machine: MachineId, result: Result<UsageStats>) -> bool {
        let Some(stats) = self
            .machines
            .iter_mut()
            .find(|stats| stats.machine == machine)
        else {
            return false;
        };
        match result {
            Ok(answer) => {
                stats.state = match answer.scanning {
                    Some(progress) => MachineState::Scanning(progress),
                    None => MachineState::Answered,
                };
                stats.answer = Some(answer);
            }
            Err(error) => {
                log::warn!("couldn't read {machine:?}'s usage: {error:#}");
                stats.state = MachineState::Failed(format!("{error:#}").into());
            }
        }
        matches!(stats.state, MachineState::Scanning(_))
    }

    /// A request to a machine that has gone away: what failed with it isn't the machine's word.
    fn lost(&mut self, machine: MachineId) {
        if let Some(stats) = self
            .machines
            .iter_mut()
            .find(|stats| stats.machine == machine && !stats.state.is_done())
        {
            stats.state = MachineState::CantBeReached;
        }
    }

    fn ask_again(&mut self, client: Entity<ServerClient>, cx: &mut Context<Self>) {
        let asked = self.asked;
        self._asking.push(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SCANNING_ASK_AGAIN).await;
            this.update(cx, |this, cx| {
                let machine = client.read(cx).machine();
                // A machine that dropped meanwhile is asked as it comes back.
                let is_scanning = this.machines.iter().any(|stats| {
                    stats.machine == machine && matches!(stats.state, MachineState::Scanning(_))
                });
                if this.asked == asked && is_scanning {
                    this.ask_machine(client, false, cx);
                }
            })
            .log_err();
        }));
    }

    /// Whether every machine has answered and none of its agents used anything in the range,
    /// counting their use outside agentZ or not. One that `is_shown` leaves out and can't
    /// answer isn't waited for.
    pub fn has_no_usage(
        &self,
        include_external: bool,
        is_shown: impl Fn(&MachineId) -> bool,
    ) -> bool {
        let counts =
            |account: &UsageAccount| include_external || *account != UsageAccount::External;
        !self.machines.is_empty()
            && self.machines.iter().all(|machine| {
                let cant_answer = matches!(
                    machine.state,
                    MachineState::CantBeReached | MachineState::UpdateRequired
                );
                (machine.state.is_done() || (cant_answer && !is_shown(&machine.machine)))
                    && machine.answer.as_ref().is_none_or(|answer| {
                        !answer
                            .buckets
                            .iter()
                            .any(|bucket| bucket.calls > 0 && counts(&bucket.account))
                            && !answer
                                .sessions
                                .iter()
                                .any(|session| counts(&session.account))
                    })
            })
    }

    /// The answers added up, as `filter` picks.
    pub fn merged(&self, filter: &StatsFilter, cx: &App) -> MergedStats {
        let machines = Machines::global(cx).read(cx);
        let mut groups: HashMap<MachineId, HashMap<projects::ProjectId, _>> = HashMap::new();
        for group in machines.project_groups(cx) {
            for (machine, project) in &group.members {
                groups
                    .entry(*machine)
                    .or_default()
                    .insert(project.id, (group.key.clone(), group.label.clone()));
            }
        }
        let accounts: HashMap<MachineId, BTreeMap<AgentId, _>> = self
            .machines
            .iter()
            .filter_map(|stats| {
                let client = machines.client(stats.machine, cx)?;
                Some((stats.machine, client.read(cx).all_accounts().clone()))
            })
            .collect();
        let no_groups = HashMap::new();
        let no_accounts = BTreeMap::new();
        let answers: Vec<Answer> = self
            .machines
            .iter()
            .filter_map(|stats| {
                Some(Answer {
                    machine: stats.machine,
                    stats: stats.answer.as_ref()?,
                    accounts: accounts.get(&stats.machine).unwrap_or(&no_accounts),
                    groups: groups.get(&stats.machine).unwrap_or(&no_groups),
                })
            })
            .collect();
        merge(&answers, filter)
    }
}

/// Where a machine stands before it's asked: not connected, too old, or to be asked now.
fn first_state(client: &ServerClient) -> MachineState {
    if !client.is_online() {
        MachineState::CantBeReached
    } else if !client.has_capability(CAPABILITY_USAGE_STATS) {
        MachineState::UpdateRequired
    } else {
        MachineState::Asking
    }
}

/// The query for `range` in the app's time zone, reading `external`'s agents' own homes.
fn query(range: StatsRange, external: &BTreeSet<AgentId>, refresh: bool) -> UsageStatsQuery {
    let now = jiff::Zoned::now();
    UsageStatsQuery {
        range: usage_range(range, now.date()),
        time_zone: now.time_zone().iana_name().unwrap_or("UTC").to_string(),
        external: external.clone(),
        refresh,
    }
}

impl ServerClient {
    /// What the machine's agents used ([`Request::UsageStats`]).
    pub fn usage_stats(&self, query: UsageStatsQuery) -> BoxFuture<'static, Result<UsageStats>> {
        let response = self.request(Request::UsageStats(query));
        async move {
            match response.await? {
                Response::UsageStats(stats) => Ok(stats),
                response => Err(anyhow!("expected usage stats, got {response:?}")),
            }
        }
        .boxed()
    }

    /// Set Price, on this machine ([`Request::SetModelPrice`]): `None` goes back to the
    /// published price.
    pub fn set_model_price(
        &self,
        model: String,
        price: Option<ModelPrice>,
    ) -> BoxFuture<'static, Result<()>> {
        let response = self.request(Request::SetModelPrice { model, price });
        async move {
            response.await?;
            Ok(())
        }
        .boxed()
    }
}
