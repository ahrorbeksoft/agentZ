//! Stats (`design/usage-stats`): what agents used on a machine, in tokens and an estimate of
//! their cost at API prices, as its server reads them from the agents' own history files
//! ([`crate::Request::UsageStats`]). The app asks every machine and adds their answers up.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::SystemTime;

use projects::{AccountId, ProjectId};
use serde::{Deserialize, Serialize};

use crate::agents::AgentId;

/// What [`crate::Request::UsageStats`] asks for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsageStatsQuery {
    pub range: UsageRange,
    /// The app's time zone, by its IANA name ("Asia/Tashkent"): days and hours are its. A
    /// name the machine doesn't know counts in UTC.
    pub time_zone: String,
    /// The agents whose own home (External) is read too, as switched on in Stats' agent menu.
    /// A machine reads an agent's own home only while it's named here.
    #[serde(default)]
    pub external: BTreeSet<AgentId>,
    /// Refresh: scan now, rather than answer from a scan of the last minute.
    #[serde(default)]
    pub refresh: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum UsageRange {
    /// Whole days from `since` to `until`, both included, as `YYYY-MM-DD`: a bucket a day.
    Days { since: String, until: String },
    /// The past hours up to now, the current one included: a bucket an hour (24 for Past
    /// 24h).
    Hours(u32),
    /// From a newer version.
    #[serde(untagged)]
    Unknown(serde_json::Value),
}

/// A machine's answer: its buckets, to be added up with the other machines'.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsageStats {
    /// The machine's `machine-id`, so one machine added under two names counts once.
    pub machine_id: String,
    /// When the scan the figures come from ended.
    pub read_at: SystemTime,
    /// Set while a scan runs: the figures are what was read so far (none on a first scan),
    /// and the app asks again.
    pub scanning: Option<ScanProgress>,
    /// Every place history was looked for, by agent and account.
    pub sources: Vec<UsageSource>,
    /// Every period of the range, in order, buckets or not, for the chart's slots.
    pub periods: Vec<UsagePeriod>,
    pub buckets: Vec<UsageBucket>,
    /// The sessions that used anything in the range, which can't be added up from buckets.
    pub sessions: Vec<UsageSession>,
    pub prices: UsagePrices,
    /// Every agent whose own home the machine can read for External, with that home as Stats'
    /// agent menu names it (the user's home as `~`), whether External is on or not.
    #[serde(default)]
    pub external_homes: BTreeMap<AgentId, String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanProgress {
    pub files_read: u64,
    pub files: u64,
}

/// A folder of an agent's history the machine reads, or would.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsageSource {
    pub agent: AgentId,
    pub account: UsageAccount,
    pub folder: PathBuf,
    pub status: SourceStatus,
    /// The history files counted, those kept from deleted files included.
    pub files: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SourceStatus {
    Read,
    /// The folder isn't there: the agent wrote nothing there yet.
    Missing,
    /// agentZ doesn't read this agent's history (yet): Antigravity's, or a custom agent's
    /// that names no format.
    NotCounted,
    /// The same folder as this account's, counted once, as its.
    SameAs(UsageAccount),
    /// Read, but some files couldn't be, for this reason.
    Partial(String),
    Failed(String),
    /// From a newer version.
    #[serde(untagged)]
    Unknown(serde_json::Value),
}

/// Whose use a figure is.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UsageAccount {
    /// One of agentZ's accounts on the machine.
    Account(AccountId),
    /// An account removed since, whose history is kept until it's 92 days old.
    Removed(AccountId),
    /// The agent's own home: its use on its own login, outside agentZ, and agentZ's threads
    /// from before it kept every login. Never added into agentZ's figures.
    External,
    /// agentZ's thread titles, written by the agent's CLI on its own login, counted as
    /// agentZ's.
    ThreadTitles,
    /// From a newer version.
    #[serde(untagged)]
    Unknown(serde_json::Value),
}

/// Where a figure's session worked.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UsagePlace {
    /// A project's thread or folder, its worktrees and pastures included, or a chat
    /// ([`ProjectId::CHATS`]) or a Workspaces view thread ([`ProjectId::WORKSPACES`]).
    Project(ProjectId),
    ThreadTitles,
    NotInProject,
    /// From a newer version.
    #[serde(untagged)]
    Unknown(serde_json::Value),
}

impl UsageAccount {
    /// Accounts by id, then titles, then External: the order the Account breakdown lists them.
    fn order(&self) -> (u8, u64, String) {
        match self {
            Self::Account(id) => (0, id.0, String::new()),
            Self::Removed(id) => (1, id.0, String::new()),
            Self::ThreadTitles => (2, 0, String::new()),
            Self::External => (3, 0, String::new()),
            Self::Unknown(value) => (4, 0, value.to_string()),
        }
    }
}

impl Ord for UsageAccount {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.order().cmp(&other.order())
    }
}

impl PartialOrd for UsageAccount {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl UsagePlace {
    fn order(&self) -> (u8, u64, String) {
        match self {
            Self::Project(id) => (0, id.0, String::new()),
            Self::ThreadTitles => (1, 0, String::new()),
            Self::NotInProject => (2, 0, String::new()),
            Self::Unknown(value) => (3, 0, value.to_string()),
        }
    }
}

impl Ord for UsagePlace {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.order().cmp(&other.order())
    }
}

impl PartialOrd for UsagePlace {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// A day, or an hour of one, in the query's time zone.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct UsagePeriod {
    /// `YYYY-MM-DD`.
    pub day: String,
    /// 0 to 23, for [`UsageRange::Hours`].
    pub hour: Option<u8>,
}

/// What an agent used in a period, on an account, with a model, in a place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsageBucket {
    pub period: UsagePeriod,
    pub agent: AgentId,
    pub account: UsageAccount,
    pub model: String,
    pub place: UsagePlace,
    pub tokens: UsageTokens,
    /// The API-equivalent cost in US dollars, priced per model call, or as the agent reported
    /// it.
    pub cost_usd: f64,
    /// The part of the cost split by token type: less than `cost_usd` where an agent reported
    /// only a total for a model with no published price.
    pub cost_by_type: CostByType,
    /// What the cache reads would have cost more as uncached input.
    pub cache_savings_usd: f64,
    /// Tokens of calls no price was found for, which add nothing to the cost.
    pub unpriced_tokens: u64,
    /// The model calls counted.
    pub calls: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageTokens {
    /// Input that wasn't read from the cache.
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// Output, reasoning included.
    pub output: u64,
    /// The reasoning in `output`, where the agent tells it apart.
    pub reasoning: u64,
}

impl UsageTokens {
    /// Every token processed: input, cache reads and writes, and output.
    pub fn total(&self) -> u64 {
        self.input + self.cache_read + self.cache_write + self.output
    }

    pub fn add(&mut self, other: &Self) {
        self.input += other.input;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.output += other.output;
        self.reasoning += other.reasoning;
    }

    /// Cache reads over all input, cache writes counted as misses since that input was
    /// processed in full (t3code's `cacheHitRate`). `None` without input.
    pub fn cache_hit_rate(&self) -> Option<f64> {
        let input = self.input + self.cache_read + self.cache_write;
        (input > 0).then(|| self.cache_read as f64 / input as f64)
    }
}

/// Dollars by token type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CostByType {
    pub input: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    pub output: f64,
}

impl CostByType {
    pub fn total(&self) -> f64 {
        self.input + self.cache_read + self.cache_write + self.output
    }

    pub fn add(&mut self, other: &Self) {
        self.input += other.input;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.output += other.output;
    }
}

/// A session that used anything in the range, for counting sessions however the figures are
/// grouped.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsageSession {
    pub agent: AgentId,
    pub account: UsageAccount,
    pub place: UsagePlace,
    /// The models it used in the range.
    pub models: Vec<String>,
    /// The periods it used them in.
    pub periods: Vec<UsagePeriod>,
}

/// Where the machine's prices come from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsagePrices {
    pub source: PriceSource,
    /// When LiteLLM's list was fetched, or the server's copy of it made.
    pub updated_at: Option<SystemTime>,
    /// Prices set on this machine (Set Price), by model, which beat the published ones.
    pub set: BTreeMap<String, ModelPrice>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PriceSource {
    /// LiteLLM's published prices, as fetched.
    LiteLlm,
    /// The copy of them built into the server, before one could be fetched.
    BuiltIn,
    /// From a newer version.
    #[serde(untagged)]
    Unknown(serde_json::Value),
}

/// A model's price set by the user ([`crate::Request::SetModelPrice`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ModelPrice {
    /// Dollars per million tokens. Cache reads and writes cost what input does unless given.
    PerMillion {
        input: f64,
        output: f64,
        cache_read: Option<f64>,
        cache_write: Option<f64>,
    },
    /// Priced as this other model is.
    SameAs(String),
    /// From a newer version.
    #[serde(untagged)]
    Unknown(serde_json::Value),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_hit_rate_counts_writes_as_misses() {
        let tokens = UsageTokens {
            input: 10,
            cache_read: 80,
            cache_write: 10,
            output: 5,
            reasoning: 0,
        };
        assert_eq!(tokens.cache_hit_rate(), Some(0.8));
        assert_eq!(tokens.total(), 105);
        assert_eq!(UsageTokens::default().cache_hit_rate(), None);
    }
}
