//! Stats' model (`design/usage-stats`): every connected machine is asked what its agents
//! used in the range ([`Request::UsageStats`]), each answer kept as it arrives with the
//! machine's state for the partial line (round topic 17 A), and the answers are added up by
//! [`merge`]. A machine still scanning is asked again until it's done.

// The Stats sheet's body is built on this next (`design/usage-stats`, the usage-sheet work):
// until then only the tests use it, and this goes once the sheet does.
#![allow(dead_code, unused_imports)]

mod merge;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use agentz_protocol::agents::AgentId;
use agentz_protocol::usage_stats::{
    ModelPrice, ScanProgress, UsageRange, UsageStats, UsageStatsQuery,
};
use agentz_protocol::{CAPABILITY_USAGE_STATS, Request, Response};
use anyhow::{Result, anyhow};
use futures::FutureExt as _;
use futures::future::BoxFuture;
use gpui::{App, AppContext as _, Context, Entity, Task};
use serde::{Deserialize, Serialize};
use ui::SharedString;
use util::ResultExt as _;

use crate::app_settings::AppSettingsStore;
use crate::machines::{MachineId, Machines};
use crate::server_client::ServerClient;

pub use merge::{
    AccountKey, Answer, ChartBar, Figures, MergedStats, ModelKey, ProjectKey, Row, Split,
    StatsFilter, merge,
};

/// How soon a machine that answered while scanning is asked again.
const SCANNING_ASK_AGAIN: Duration = Duration::from_secs(1);

/// Stats' range (t3code's Past 24h, 7 days, 30 days, 90 days).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatsRange {
    PastDay,
    #[default]
    Week,
    Month,
    Quarter,
}

impl StatsRange {
    pub const ALL: [StatsRange; 4] = [Self::PastDay, Self::Week, Self::Month, Self::Quarter];

    pub fn label(self) -> &'static str {
        match self {
            Self::PastDay => "Past 24h",
            Self::Week => "7 days",
            Self::Month => "30 days",
            Self::Quarter => "90 days",
        }
    }

    /// The range in the app's time zone, up to today: hours for Past 24h, else days.
    fn usage_range(self, today: jiff::civil::Date) -> UsageRange {
        let days = match self {
            Self::PastDay => return UsageRange::Hours(24),
            Self::Week => 7,
            Self::Month => 30,
            Self::Quarter => 90,
        };
        let since = today
            .checked_sub(jiff::Span::new().days(days - 1))
            .unwrap_or(today);
        UsageRange::Days {
            since: since.to_string(),
            until: today.to_string(),
        }
    }
}

/// Where a machine's answer is, for the machine menu's states and the partial line.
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
    machines: Vec<MachineStats>,
    /// Bumped with each ask, so a late answer to an older one is dropped.
    asked: u64,
    _asking: Vec<Task<()>>,
}

impl UsageStatsStore {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self {
            range: StatsRange::default(),
            machines: Vec::new(),
            asked: 0,
            _asking: Vec::new(),
        })
    }

    pub fn range(&self) -> StatsRange {
        self.range
    }

    /// Every machine, in the machines' order, with its state and answer.
    pub fn machines(&self) -> &[MachineStats] {
        &self.machines
    }

    /// The machines whose figures aren't all in: the partial line's.
    pub fn partial(&self) -> impl Iterator<Item = &MachineStats> {
        self.machines
            .iter()
            .filter(|machine| !machine.state.is_done())
    }

    /// Asks every machine for `range`, as Stats opens or its range changes; `refresh` is
    /// Refresh's, which has each machine scan again now.
    pub fn ask(&mut self, range: StatsRange, refresh: bool, cx: &mut Context<Self>) {
        if range != self.range {
            self.machines.clear();
        }
        self.range = range;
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
            let state = {
                let client = client.read(cx);
                if !client.is_online() {
                    MachineState::CantBeReached
                } else if !client.has_capability(CAPABILITY_USAGE_STATS) {
                    MachineState::UpdateRequired
                } else {
                    MachineState::Asking
                }
            };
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

    fn ask_machine(&mut self, client: Entity<ServerClient>, refresh: bool, cx: &mut Context<Self>) {
        let query = query(
            self.range,
            &AppSettingsStore::global(cx)
                .read(cx)
                .settings()
                .external_usage,
            refresh,
        );
        let machine = client.read(cx).machine();
        let asked = self.asked;
        let response = client.read(cx).usage_stats(query);
        self._asking.push(cx.spawn(async move |this, cx| {
            let result = response.await;
            this.update(cx, |this, cx| {
                if this.asked != asked {
                    return;
                }
                let scanning = this.answered(machine, result);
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

    fn ask_again(&mut self, client: Entity<ServerClient>, cx: &mut Context<Self>) {
        let asked = self.asked;
        self._asking.push(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SCANNING_ASK_AGAIN).await;
            this.update(cx, |this, cx| {
                if this.asked == asked {
                    this.ask_machine(client, false, cx);
                }
            })
            .log_err();
        }));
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

/// The query for `range` in the app's time zone, reading the agents whose External is on.
fn query(range: StatsRange, external: &BTreeSet<AgentId>, refresh: bool) -> UsageStatsQuery {
    let now = jiff::Zoned::now();
    UsageStatsQuery {
        range: range.usage_range(now.date()),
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
