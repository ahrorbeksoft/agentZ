//! An answer from the cache (t3code's `usageAggregation.ts`): every call counted once, the
//! accounts' copies before an own home's, then added into buckets by period, agent, account,
//! model and place, and priced per call, since a call's tier depends on its prompt.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use agentz_protocol::agents::AgentId;
use agentz_protocol::usage_stats::UsageAccount;
use agentz_protocol::usage_stats::{
    CostByType, ModelPrice, PriceSource, ScanProgress, UsageBucket, UsagePeriod, UsagePlace,
    UsagePrices, UsageRange, UsageSession, UsageSource, UsageStats, UsageTokens,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use projects::{AccountId, ProjectId};

use super::pricing::{self, ModelRate, RateTable};
use super::scan_cache::{CachedFile, ScanCache};
use super::{Record, TITLE_RUN_MARKER, reads_external_history};
use crate::accounts::HistoryFormat;

const HOUR_MS: i64 = 60 * 60 * 1000;
/// The longest range of days answered; the cache keeps 92.
const MAX_DAYS: usize = 400;

/// What an answer needs besides the cache, taken from the server's state.
pub(crate) struct AnswerPlan {
    pub range: UsageRange,
    pub time_zone: String,
    pub external: BTreeSet<AgentId>,
    pub machine_id: String,
    pub read_at: SystemTime,
    pub scanning: Option<ScanProgress>,
    pub sources: Vec<UsageSource>,
    pub now_ms: i64,
    /// agentZ's accounts on the machine now: those of other calls were removed.
    pub accounts: HashMap<AgentId, HashSet<AccountId>>,
    /// The project of each thread's session, by its agent and session id.
    pub thread_sessions: HashMap<(AgentId, String), ProjectId>,
    /// Projects' folders, their worktrees and pastures included.
    pub folders: Vec<(PathBuf, ProjectId)>,
    pub data_dir: PathBuf,
    pub set_prices: BTreeMap<String, ModelPrice>,
    pub price_source: PriceSource,
    pub prices_updated_at: SystemTime,
}

/// A call counted, with whose it is.
struct Call<'a> {
    file: &'a CachedFile,
    account: UsageAccount,
    record: Record,
}

/// The answer, and the models it found no price for, for which a newer list is fetched.
pub(crate) fn answer(
    cache: &ScanCache,
    plan: &AnswerPlan,
    table: &RateTable,
) -> (UsageStats, BTreeSet<String>) {
    let time_zone = TimeZone::get(&plan.time_zone).unwrap_or(TimeZone::UTC);
    let window = Window::new(&plan.range, &time_zone, plan.now_ms);
    let calls = counted_once(cache, plan);
    let places = Places::new(plan);
    let mut periods: HashMap<i64, Option<UsagePeriod>> = HashMap::new();
    let mut rates: HashMap<&str, (Option<ModelRate>, bool)> = HashMap::new();
    let mut buckets: HashMap<
        (UsagePeriod, AgentId, UsageAccount, String, UsagePlace),
        UsageBucket,
    > = HashMap::new();
    let mut sessions: HashMap<
        (AgentId, UsageAccount, &str),
        (UsagePlace, BTreeSet<String>, BTreeSet<UsagePeriod>),
    > = HashMap::new();
    let mut unlisted = BTreeSet::new();
    let mut place_of: HashMap<(*const CachedFile, u32), UsagePlace> = HashMap::new();
    for call in &calls {
        let record = &call.record;
        if record.timestamp_ms < window.start_ms || record.timestamp_ms >= window.end_ms {
            continue;
        }
        // Periods change at most every quarter hour, whatever the zone.
        let period = periods
            .entry(record.timestamp_ms.div_euclid(15 * 60 * 1000))
            .or_insert_with(|| window.period(record.timestamp_ms, &time_zone))
            .clone();
        let Some(period) = period else {
            continue;
        };
        let file = call.file;
        let model = file
            .models
            .get(record.model as usize)
            .map(String::as_str)
            .unwrap_or_default();
        let session = file.sessions.get(record.session as usize);
        let place = place_of
            .entry((std::ptr::from_ref(file), record.session))
            .or_insert_with(|| {
                places.place(
                    &file.agent,
                    &call.account,
                    session.map(|session| session.id.as_str()),
                    session.and_then(|session| session.cwd.as_deref()),
                )
            })
            .clone();
        let (rate, set) = rates
            .entry(model)
            .or_insert_with(|| match plan.set_prices.get(model) {
                Some(price) => (ModelRate::from_price(price, table), true),
                None => (table.lookup(model).cloned(), false),
            });
        let priced = pricing::price(
            rate.as_ref(),
            *set,
            &record.tokens,
            record.speed,
            record.calls,
            record.reported_cost,
        );
        if priced.unpriced_tokens > 0 && table.is_unlisted(model) {
            unlisted.insert(model.to_string());
        }
        let bucket = buckets
            .entry((
                period.clone(),
                file.agent.clone(),
                call.account.clone(),
                model.to_string(),
                place.clone(),
            ))
            .or_insert_with(|| UsageBucket {
                period: period.clone(),
                agent: file.agent.clone(),
                account: call.account.clone(),
                model: model.to_string(),
                place: place.clone(),
                tokens: UsageTokens::default(),
                cost_usd: 0.0,
                cost_by_type: CostByType::default(),
                cache_savings_usd: 0.0,
                unpriced_tokens: 0,
                calls: 0,
            });
        let tokens = &record.tokens;
        bucket.tokens.add(&UsageTokens {
            input: tokens.input,
            cache_read: tokens.cache_read,
            cache_write: tokens.cache_write,
            output: tokens.output,
            reasoning: tokens.reasoning,
        });
        bucket.cost_usd += priced.cost;
        bucket.cost_by_type.add(&priced.by_type);
        bucket.cache_savings_usd += priced.cache_savings;
        bucket.unpriced_tokens += priced.unpriced_tokens;
        bucket.calls += u64::from(record.calls.max(1));
        if let Some(session) = session.filter(|session| !session.id.is_empty()) {
            let (_, models, periods) = sessions
                .entry((
                    file.agent.clone(),
                    call.account.clone(),
                    session.id.as_str(),
                ))
                .or_insert_with(|| (place.clone(), BTreeSet::new(), BTreeSet::new()));
            models.insert(model.to_string());
            periods.insert(period);
        }
    }

    let mut buckets: Vec<UsageBucket> = buckets.into_values().collect();
    buckets.sort_by(|a, b| {
        (&a.period, &a.agent, &a.account, &a.model, &a.place)
            .cmp(&(&b.period, &b.agent, &b.account, &b.model, &b.place))
    });
    let mut sessions: Vec<UsageSession> = sessions
        .into_iter()
        .map(
            |((agent, account, _), (place, models, periods))| UsageSession {
                agent,
                account,
                place,
                models: models.into_iter().collect(),
                periods: periods.into_iter().collect(),
            },
        )
        .collect();
    sessions.sort_by(|a, b| {
        (&a.periods, &a.agent, &a.account, &a.place)
            .cmp(&(&b.periods, &b.agent, &b.account, &b.place))
    });
    let stats = UsageStats {
        machine_id: plan.machine_id.clone(),
        read_at: plan.read_at,
        scanning: plan.scanning,
        sources: plan.sources.clone(),
        periods: window.periods,
        buckets,
        sessions,
        prices: UsagePrices {
            source: plan.price_source.clone(),
            updated_at: Some(plan.prices_updated_at),
            set: plan.set_prices.clone(),
        },
        external_homes: BTreeMap::new(),
    };
    (stats, unlisted)
}

/// Every call once (dedupe across all of an agent's files): a call found in several files
/// counts where it was found first, the accounts' files before an own home's, so a call in
/// both is the account's. Copies merge into it: each channel's largest, since a message's
/// copies carry its usage as it grew, but Grok's smallest, since its copies are complete.
fn counted_once<'a>(cache: &'a ScanCache, plan: &AnswerPlan) -> Vec<Call<'a>> {
    let account_of = |file: &CachedFile| match &file.account {
        UsageAccount::Account(id)
            if !plan
                .accounts
                .get(&file.agent)
                .is_some_and(|accounts| accounts.contains(id)) =>
        {
            UsageAccount::Removed(*id)
        }
        account => account.clone(),
    };
    let rank = |account: &UsageAccount| match account {
        UsageAccount::Account(id) | UsageAccount::Removed(id) => (0, id.0),
        UsageAccount::ThreadTitles => (1, 0),
        _ => (2, 0),
    };
    let mut files: Vec<(&PathBuf, &CachedFile, UsageAccount)> = cache
        .files
        .iter()
        .filter(|(_, file)| {
            file.account != UsageAccount::External
                || reads_external_history(&plan.external, &file.agent)
        })
        .map(|(path, file)| (path, file.as_ref(), account_of(file)))
        .collect();
    files.sort_by(|a, b| (&a.1.agent, rank(&a.2), a.0).cmp(&(&b.1.agent, rank(&b.2), b.0)));

    let mut calls: Vec<Call> = Vec::new();
    let mut held: HashMap<(&AgentId, u64), usize> = HashMap::new();
    for (_, file, account) in files {
        let smallest = file.format == HistoryFormat::Grok;
        for record in &file.records {
            if record.key != 0 {
                if let Some(&index) = held.get(&(&file.agent, record.key)) {
                    calls[index].record.merge_copy(record, smallest);
                    continue;
                }
                held.insert((&file.agent, record.key), calls.len());
            }
            calls.push(Call {
                file,
                account: account.clone(),
                record: record.clone(),
            });
        }
    }
    calls
}

/// The range in time, and its periods.
struct Window {
    start_ms: i64,
    end_ms: i64,
    hourly: bool,
    periods: Vec<UsagePeriod>,
}

impl Window {
    fn new(range: &UsageRange, time_zone: &TimeZone, now_ms: i64) -> Self {
        let empty = Self {
            start_ms: 0,
            end_ms: 0,
            hourly: false,
            periods: Vec::new(),
        };
        match range {
            UsageRange::Days { since, until } => {
                let (Ok(since), Ok(until)) = (
                    since.parse::<jiff::civil::Date>(),
                    until.parse::<jiff::civil::Date>(),
                ) else {
                    return empty;
                };
                let start = since.to_zoned(time_zone.clone());
                let end = until
                    .tomorrow()
                    .and_then(|after| after.to_zoned(time_zone.clone()));
                let (Ok(start), Ok(end)) = (start, end) else {
                    return empty;
                };
                let mut periods = Vec::new();
                let mut day = since;
                while day <= until && periods.len() < MAX_DAYS {
                    periods.push(UsagePeriod {
                        day: day.to_string(),
                        hour: None,
                    });
                    let Ok(next) = day.tomorrow() else {
                        break;
                    };
                    day = next;
                }
                Self {
                    start_ms: start.timestamp().as_millisecond(),
                    end_ms: end.timestamp().as_millisecond(),
                    hourly: false,
                    periods,
                }
            }
            UsageRange::Hours(hours) => {
                let hours = i64::from((*hours).clamp(1, 24 * super::RETENTION_DAYS as u32));
                let Ok(now) = Timestamp::from_millisecond(now_ms) else {
                    return empty;
                };
                let now = now.to_zoned(time_zone.clone());
                let Ok(hour_start) = now.with().minute(0).second(0).subsec_nanosecond(0).build()
                else {
                    return empty;
                };
                let end_ms = hour_start.timestamp().as_millisecond() + HOUR_MS;
                let start_ms = end_ms - hours * HOUR_MS;
                let mut window = Self {
                    start_ms,
                    end_ms,
                    hourly: true,
                    periods: Vec::new(),
                };
                for hour in 0..hours {
                    if let Some(period) = window.period(start_ms + hour * HOUR_MS, time_zone)
                        && window.periods.last() != Some(&period)
                    {
                        window.periods.push(period);
                    }
                }
                window
            }
            UsageRange::Unknown(_) => empty,
        }
    }

    fn period(&self, timestamp_ms: i64, time_zone: &TimeZone) -> Option<UsagePeriod> {
        let zoned = Timestamp::from_millisecond(timestamp_ms)
            .ok()?
            .to_zoned(time_zone.clone());
        Some(UsagePeriod {
            day: zoned.date().to_string(),
            hour: self.hourly.then(|| zoned.hour() as u8),
        })
    }
}

/// Where a session belongs: its thread's project, else the project whose folder it worked
/// in, else nowhere. Worked out at answer time, so a project renamed or moved is current.
struct Places<'a> {
    plan: &'a AnswerPlan,
    /// Longest first, each as given and resolved, since agents record either.
    folders: Vec<(PathBuf, ProjectId)>,
    /// The projects by their folder's name, for `worktrees/<repo>/…` and `pastures/<repo>/…`
    /// whose workspace is gone; `None` where two projects share the name.
    repositories: HashMap<String, Option<ProjectId>>,
}

impl<'a> Places<'a> {
    fn new(plan: &'a AnswerPlan) -> Self {
        let mut folders = Vec::new();
        let mut repositories: HashMap<String, Option<ProjectId>> = HashMap::new();
        for (folder, project) in &plan.folders {
            folders.push((folder.clone(), *project));
            if let Ok(resolved) = std::fs::canonicalize(folder)
                && resolved != *folder
            {
                folders.push((resolved, *project));
            }
        }
        for (folder, project) in &plan.folders {
            if folder.starts_with(&plan.data_dir) {
                continue;
            }
            if let Some(name) = folder.file_name() {
                repositories
                    .entry(name.to_string_lossy().into_owned())
                    .and_modify(|held| {
                        if *held != Some(*project) {
                            *held = None;
                        }
                    })
                    .or_insert(Some(*project));
            }
        }
        folders.sort_by_key(|(folder, _)| std::cmp::Reverse(folder.as_os_str().len()));
        Self {
            plan,
            folders,
            repositories,
        }
    }

    fn place(
        &self,
        agent: &AgentId,
        account: &UsageAccount,
        session: Option<&str>,
        cwd: Option<&str>,
    ) -> UsagePlace {
        if *account == UsageAccount::ThreadTitles {
            return UsagePlace::ThreadTitles;
        }
        if let Some(project) = session.and_then(|session| {
            self.plan
                .thread_sessions
                .get(&(agent.clone(), session.to_string()))
        }) {
            return UsagePlace::Project(*project);
        }
        let Some(cwd) = cwd else {
            return UsagePlace::NotInProject;
        };
        if cwd.contains(TITLE_RUN_MARKER) {
            return UsagePlace::ThreadTitles;
        }
        let cwd = Path::new(cwd);
        if let Some((_, project)) = self
            .folders
            .iter()
            .find(|(folder, _)| cwd.starts_with(folder))
        {
            return UsagePlace::Project(*project);
        }
        let data_dir = &self.plan.data_dir;
        for workspaces in ["worktrees", "pastures"] {
            if let Ok(rest) = cwd.strip_prefix(data_dir.join(workspaces))
                && let Some(repository) = rest.components().next()
                && let Some(Some(project)) = self
                    .repositories
                    .get(repository.as_os_str().to_string_lossy().as_ref())
            {
                return UsagePlace::Project(*project);
            }
        }
        if cwd.starts_with(data_dir.join("chats")) {
            return UsagePlace::Project(ProjectId::CHATS);
        }
        UsagePlace::NotInProject
    }
}
