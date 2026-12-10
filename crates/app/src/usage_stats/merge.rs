//! Every machine's Stats answer added up (`design/usage-stats/plan.md` › How the app puts
//! machines together): one machine added twice counts once, one login's accounts on several
//! machines are one row, combined projects one row, and External is kept beside agentZ's
//! figures until the view adds it in or leaves it out ([`MergedStats::with_external`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::SystemTime;

use agentz_protocol::accounts::AgentAccounts;
use agentz_protocol::agents::AgentId;
use agentz_protocol::usage_stats::{
    CostByType, PriceSource, SourceStatus, UsageAccount, UsageBucket, UsagePeriod, UsagePlace,
    UsageStats, UsageTokens,
};
use projects::{AccountId, ProjectId};
use ui::SharedString;

use crate::machines::{GroupKey, MachineId};

/// One machine's answer, with what the app knows of the machine to name its figures.
pub struct Answer<'a> {
    pub machine: MachineId,
    pub stats: &'a UsageStats,
    /// The machine's accounts, for telling one login's accounts on several machines.
    pub accounts: &'a BTreeMap<AgentId, AgentAccounts>,
    /// The machine's projects, by the combined project each is in, with its name.
    pub groups: &'a HashMap<ProjectId, (GroupKey, SharedString)>,
}

/// Which figures count: the machine and agent menus' picks. `None` is all of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatsFilter {
    pub machines: Option<BTreeSet<MachineId>>,
    pub agents: Option<BTreeSet<AgentId>>,
}

impl StatsFilter {
    fn keeps(&self, machine: MachineId, agent: &AgentId) -> bool {
        self.machines
            .as_ref()
            .is_none_or(|machines| machines.contains(&machine))
            && self
                .agents
                .as_ref()
                .is_none_or(|agents| agents.contains(agent))
    }
}

/// What some calls used and cost.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Figures {
    pub tokens: UsageTokens,
    /// API-equivalent, in US dollars.
    pub cost_usd: f64,
    pub cost_by_type: CostByType,
    pub cache_savings_usd: f64,
    /// Tokens nothing priced, the share an "API estimate ⓘ" is about.
    pub unpriced_tokens: u64,
    pub calls: u64,
    /// Distinct sessions.
    pub sessions: u64,
}

impl Figures {
    fn add(&mut self, bucket: &UsageBucket) {
        self.tokens.add(&bucket.tokens);
        self.cost_usd += bucket.cost_usd;
        self.cost_by_type.add(&bucket.cost_by_type);
        self.cache_savings_usd += bucket.cache_savings_usd;
        self.unpriced_tokens += bucket.unpriced_tokens;
        self.calls += bucket.calls;
    }

    /// t3code's `cacheHitRate`: cache reads over all input, writes counted as misses.
    pub fn cache_hit_rate(&self) -> Option<f64> {
        self.tokens.cache_hit_rate()
    }

    /// Dollars per million priced tokens, `None` with none priced.
    pub fn cost_per_million_tokens(&self) -> Option<f64> {
        let priced = self.tokens.total().saturating_sub(self.unpriced_tokens);
        (priced > 0).then(|| self.cost_usd / priced as f64 * 1_000_000.0)
    }

    pub fn is_empty(&self) -> bool {
        self.calls == 0 && self.sessions == 0
    }

    /// Adds another's figures: sessions too, as a session is either agentZ's or External's.
    fn absorb(&mut self, other: &Figures) {
        self.tokens.add(&other.tokens);
        self.cost_usd += other.cost_usd;
        self.cost_by_type.add(&other.cost_by_type);
        self.cache_savings_usd += other.cache_savings_usd;
        self.unpriced_tokens += other.unpriced_tokens;
        self.calls += other.calls;
        self.sessions += other.sessions;
    }
}

/// agentZ's figures and External's beside them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Split {
    pub agentz: Figures,
    pub external: Figures,
}

impl Split {
    /// External added into agentZ's figures, or dropped, leaving one side.
    fn fold(&mut self, include: bool) {
        let external = std::mem::take(&mut self.external);
        if include {
            self.agentz.absorb(&external);
        }
    }

    fn side(&mut self, account: &UsageAccount) -> &mut Figures {
        match account {
            UsageAccount::External => &mut self.external,
            _ => &mut self.agentz,
        }
    }
}

/// A row of a breakdown.
#[derive(Clone, Debug, PartialEq)]
pub struct Row<K> {
    pub key: K,
    /// The name the app gives it where the key alone doesn't: an account's Rename or email,
    /// a combined project's name.
    pub label: Option<SharedString>,
    /// The machines its figures come from.
    pub machines: BTreeSet<MachineId>,
    pub figures: Split,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ModelKey {
    pub agent: AgentId,
    pub model: String,
}

/// An Account breakdown row: one login on every machine, or an account it can't tell apart.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum AccountKey {
    /// Accounts with the same agent, email (in lower case) and plan, on any machines.
    Login {
        agent: AgentId,
        email: String,
        plan: Option<String>,
    },
    /// An account read with no email (a key login), or not read yet: its own row.
    Account {
        machine: MachineId,
        agent: AgentId,
        account: AccountId,
    },
    Removed {
        machine: MachineId,
        agent: AgentId,
        account: AccountId,
    },
    ThreadTitles(AgentId),
    /// "Claude Agent · External", every machine's added up, after the accounts.
    External(AgentId),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProjectKey {
    /// A combined project ([`crate::machines::Machines::project_groups`]).
    Group(GroupKey),
    /// A project the machine has no more.
    Gone {
        machine: MachineId,
        project: ProjectId,
    },
    Chats,
    Workspaces,
    ThreadTitles,
    NotInProject,
}

/// One period of the chart: each agent's figures, stacked.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartBar {
    pub period: UsagePeriod,
    pub agents: BTreeMap<AgentId, Split>,
}

/// Every machine's answer added up for the view.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MergedStats {
    pub total: Split,
    /// A bar per period of the range, empty ones included.
    pub chart: Vec<ChartBar>,
    pub agents: Vec<Row<AgentId>>,
    pub models: Vec<Row<ModelKey>>,
    /// The accounts, then thread titles, then each agent's External.
    pub accounts: Vec<Row<AccountKey>>,
    pub machines: Vec<Row<MachineId>>,
    pub projects: Vec<Row<ProjectKey>>,
    /// By day, oldest first.
    pub days: Vec<Row<String>>,
    /// Agents with accounts whose history isn't counted (Antigravity's), by machine.
    pub not_counted: BTreeSet<(MachineId, AgentId)>,
    /// The oldest list of prices the figures were priced with, for the foot's "Prices from
    /// LiteLLM, updated Dec 10".
    pub prices_updated_at: Option<SystemTime>,
    /// Some machine priced with the server's built-in copy, not a list it fetched.
    pub built_in_prices: bool,
}

/// A bucket's rows, worked out once per bucket and session.
struct Keys {
    agent: AgentId,
    account: AccountKey,
    account_label: Option<SharedString>,
    project: ProjectKey,
    project_label: Option<SharedString>,
}

pub fn merge(answers: &[Answer], filter: &StatsFilter) -> MergedStats {
    let mut merged = MergedStats::default();
    let mut agents: BTreeMap<AgentId, Row<AgentId>> = BTreeMap::new();
    let mut models: BTreeMap<ModelKey, Row<ModelKey>> = BTreeMap::new();
    let mut accounts: BTreeMap<AccountKey, Row<AccountKey>> = BTreeMap::new();
    let mut machines: BTreeMap<MachineId, Row<MachineId>> = BTreeMap::new();
    let mut projects: BTreeMap<ProjectKey, Row<ProjectKey>> = BTreeMap::new();
    let mut days: BTreeMap<String, Row<String>> = BTreeMap::new();
    let mut chart: BTreeMap<UsagePeriod, BTreeMap<AgentId, Split>> = BTreeMap::new();
    // One machine added under two names answers twice: its sources count for the first.
    let mut claimed: HashMap<(String, AgentId, UsageAccount), MachineId> = HashMap::new();

    for answer in answers {
        let stats = answer.stats;
        for period in &stats.periods {
            chart.entry(period.clone()).or_default();
        }
        let mut counts = |agent: &AgentId, account: &UsageAccount| -> bool {
            filter.keeps(answer.machine, agent)
                && *claimed
                    .entry((stats.machine_id.clone(), agent.clone(), account.clone()))
                    .or_insert(answer.machine)
                    == answer.machine
        };
        let mut counted_buckets = Vec::new();
        for bucket in &stats.buckets {
            if counts(&bucket.agent, &bucket.account) {
                counted_buckets.push(bucket);
            }
        }
        let mut counted_sessions = Vec::new();
        for session in &stats.sessions {
            if counts(&session.agent, &session.account) {
                counted_sessions.push(session);
            }
        }
        for source in &stats.sources {
            if source.status == SourceStatus::NotCounted
                && filter.keeps(answer.machine, &source.agent)
            {
                merged
                    .not_counted
                    .insert((answer.machine, source.agent.clone()));
            }
        }
        merged.prices_updated_at = match (merged.prices_updated_at, stats.prices.updated_at) {
            (Some(held), Some(this)) => Some(held.min(this)),
            (held, this) => held.or(this),
        };
        merged.built_in_prices |= stats.prices.source == PriceSource::BuiltIn;

        for bucket in counted_buckets {
            let keys = keys(answer, &bucket.agent, &bucket.account, &bucket.place);
            let side = |split: &mut Split| split.side(&bucket.account).add(bucket);
            side(&mut merged.total);
            side(
                chart
                    .entry(bucket.period.clone())
                    .or_default()
                    .entry(bucket.agent.clone())
                    .or_default(),
            );
            side(&mut row(&mut agents, keys.agent.clone(), None, answer.machine).figures);
            let model = ModelKey {
                agent: keys.agent.clone(),
                model: bucket.model.clone(),
            };
            side(&mut row(&mut models, model, None, answer.machine).figures);
            side(
                &mut row(
                    &mut accounts,
                    keys.account,
                    keys.account_label,
                    answer.machine,
                )
                .figures,
            );
            side(&mut row(&mut machines, answer.machine, None, answer.machine).figures);
            side(
                &mut row(
                    &mut projects,
                    keys.project,
                    keys.project_label,
                    answer.machine,
                )
                .figures,
            );
            side(&mut row(&mut days, bucket.period.day.clone(), None, answer.machine).figures);
        }

        for session in counted_sessions {
            let keys = keys(answer, &session.agent, &session.account, &session.place);
            let add = |split: &mut Split| split.side(&session.account).sessions += 1;
            add(&mut merged.total);
            add(&mut row(&mut agents, keys.agent.clone(), None, answer.machine).figures);
            for model in &session.models {
                let model = ModelKey {
                    agent: keys.agent.clone(),
                    model: model.clone(),
                };
                add(&mut row(&mut models, model, None, answer.machine).figures);
            }
            add(&mut row(
                &mut accounts,
                keys.account,
                keys.account_label,
                answer.machine,
            )
            .figures);
            add(&mut row(&mut machines, answer.machine, None, answer.machine).figures);
            add(&mut row(
                &mut projects,
                keys.project,
                keys.project_label,
                answer.machine,
            )
            .figures);
            let session_days: BTreeSet<&String> =
                session.periods.iter().map(|period| &period.day).collect();
            for day in session_days {
                add(&mut row(&mut days, day.clone(), None, answer.machine).figures);
            }
        }
    }

    merged.chart = chart
        .into_iter()
        .map(|(period, agents)| ChartBar { period, agents })
        .collect();
    merged.agents = by_cost(agents.into_values().collect());
    merged.models = by_cost(models.into_values().collect());
    let mut accounts = by_cost(accounts.into_values().collect());
    sort_accounts(&mut accounts);
    merged.accounts = accounts;
    merged.machines = by_cost(machines.into_values().collect());
    merged.projects = by_cost(projects.into_values().collect());
    merged.days = days.into_values().collect();
    merged
}

impl MergedStats {
    /// Stats' "Include work outside agentZ" (`design/composer-subthreads` topic 14 A): on,
    /// External is added into every figure; off, it's left out. Either way `external` is
    /// empty after, and the rows are in order again.
    pub fn with_external(mut self, include: bool) -> Self {
        self.total.fold(include);
        for bar in &mut self.chart {
            for split in bar.agents.values_mut() {
                split.fold(include);
            }
        }
        self.agents = fold_rows(std::mem::take(&mut self.agents), include);
        self.models = fold_rows(std::mem::take(&mut self.models), include);
        self.accounts = fold_rows(std::mem::take(&mut self.accounts), include);
        sort_accounts(&mut self.accounts);
        self.machines = fold_rows(std::mem::take(&mut self.machines), include);
        self.projects = fold_rows(std::mem::take(&mut self.projects), include);
        for day in &mut self.days {
            day.figures.fold(include);
        }
        self
    }
}

/// Each row with External folded, those left with nothing dropped, by cost again.
fn fold_rows<K: Ord>(rows: Vec<Row<K>>, include: bool) -> Vec<Row<K>> {
    by_cost(
        rows.into_iter()
            .map(|mut row| {
                row.figures.fold(include);
                row
            })
            .filter(|row| !row.figures.agentz.is_empty() || row.figures.agentz.tokens.total() > 0)
            .collect(),
    )
}

/// The accounts first, then titles, then External: by kind, stable within it.
fn sort_accounts(accounts: &mut [Row<AccountKey>]) {
    accounts.sort_by_key(|row| match row.key {
        AccountKey::Login { .. } | AccountKey::Account { .. } | AccountKey::Removed { .. } => 0,
        AccountKey::ThreadTitles(_) => 1,
        AccountKey::External(_) => 2,
    });
}

fn row<K: Ord + Clone>(
    rows: &mut BTreeMap<K, Row<K>>,
    key: K,
    label: Option<SharedString>,
    machine: MachineId,
) -> &mut Row<K> {
    let row = rows.entry(key.clone()).or_insert_with(|| Row {
        key,
        label: None,
        machines: BTreeSet::new(),
        figures: Split::default(),
    });
    // The first machine's name for it (answers come in the machines' order).
    if row.label.is_none() {
        row.label = label;
    }
    row.machines.insert(machine);
    row
}

/// The costliest first, External's after agentZ's.
fn by_cost<K: Ord>(mut rows: Vec<Row<K>>) -> Vec<Row<K>> {
    rows.sort_by(|a, b| {
        let cost = |row: &Row<K>| (row.figures.agentz.cost_usd, row.figures.external.cost_usd);
        let tokens = |row: &Row<K>| {
            (
                row.figures.agentz.tokens.total(),
                row.figures.external.tokens.total(),
            )
        };
        cost(b)
            .partial_cmp(&cost(a))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| tokens(b).cmp(&tokens(a)))
            .then_with(|| a.key.cmp(&b.key))
    });
    rows
}

fn keys(answer: &Answer, agent: &AgentId, account: &UsageAccount, place: &UsagePlace) -> Keys {
    let (account, account_label) = account_key(answer, agent, account);
    let (project, project_label) = match place {
        UsagePlace::Project(ProjectId::CHATS) => (ProjectKey::Chats, None),
        UsagePlace::Project(ProjectId::WORKSPACES) => (ProjectKey::Workspaces, None),
        UsagePlace::Project(project) => match answer.groups.get(project) {
            Some((group, label)) => (ProjectKey::Group(group.clone()), Some(label.clone())),
            None => (
                ProjectKey::Gone {
                    machine: answer.machine,
                    project: *project,
                },
                None,
            ),
        },
        UsagePlace::ThreadTitles => (ProjectKey::ThreadTitles, None),
        _ => (ProjectKey::NotInProject, None),
    };
    Keys {
        agent: agent.clone(),
        account,
        account_label,
        project,
        project_label,
    }
}

/// One login's accounts are one row when the agent, email (in lower case) and plan match,
/// the key `AgentAccounts::listed_with_login` uses to refuse a second account of a login.
fn account_key(
    answer: &Answer,
    agent: &AgentId,
    account: &UsageAccount,
) -> (AccountKey, Option<SharedString>) {
    match account {
        UsageAccount::Account(id) => {
            let accounts = answer.accounts.get(agent);
            let kept = accounts.and_then(|accounts| accounts.account(*id));
            let label = kept.and_then(|kept| kept.choices.label.clone());
            let status = accounts.and_then(|accounts| accounts.status(Some(*id)));
            match status.and_then(|read| Some((read.status.email.as_deref()?, &read.status.plan))) {
                Some((email, plan)) => (
                    AccountKey::Login {
                        agent: agent.clone(),
                        email: email.to_lowercase(),
                        plan: plan.clone(),
                    },
                    Some(label.unwrap_or_else(|| email.to_string()).into()),
                ),
                None => (
                    AccountKey::Account {
                        machine: answer.machine,
                        agent: agent.clone(),
                        account: *id,
                    },
                    label.map(SharedString::from),
                ),
            }
        }
        UsageAccount::Removed(id) => (
            AccountKey::Removed {
                machine: answer.machine,
                agent: agent.clone(),
                account: *id,
            },
            None,
        ),
        UsageAccount::ThreadTitles => (AccountKey::ThreadTitles(agent.clone()), None),
        _ => (AccountKey::External(agent.clone()), None),
    }
}
