//! Stats' reading of the agents' history files (`design/usage-stats/plan.md`, ported from
//! t3code's `apps/server/src/usage/`): each account's home, and an agent's own home only
//! while the app names it in `external`. Reading is read-only, of usage fields only: no file
//! is written, copied or run there, and no message text leaves the parsers.
//!
//! - `files` walks a source's folder and reads JSON lines incrementally.
//! - `claude`, `codex`, `grok` and `devin` parse each format into [`Parsed`] calls.
//! - `scan` reads every source of a [`ScanPlan`] against the last [`ScanCache`]
//!   (`scan_cache`), so only what changed is read again.
//! - `aggregate` counts each call once and adds them into the buckets of an answer, priced by
//!   `pricing` with the prices `price_list` keeps.

mod aggregate;
mod antigravity;
mod claude;
mod codex;
mod devin;
mod files;
mod grok;
pub(crate) mod price_list;
pub(crate) mod pricing;
mod scan;
mod scan_cache;
#[cfg(test)]
mod tests;

use agentz_protocol::agents::AgentId;
use serde::{Deserialize, Serialize};

pub(crate) use aggregate::{AnswerPlan, answer};
pub(crate) use scan::{Progress, ScanPlan, SourcePlan, TitleRuns, scan};
pub(crate) use scan_cache::ScanCache;

/// How long records are kept, as t3code keeps them (`usageHistoryRetentionDays`): the views
/// show up to 90 days, and Claude Code deletes transcripts after 30.
pub(crate) const RETENTION_DAYS: u64 = 92;

/// The folders agentZ's thread titles run their CLI in (`title_generation::generate`).
pub(crate) const TITLE_RUN_MARKER: &str = "agentz-title-";

/// Whether an agent's own history is read for a Stats request. Work outside agentZ needn't
/// be on an agent agentZ has installed, so the switch's consent covers every built-in agent
/// whose history Stats knows; a custom agent's home is read only when it's named.
pub(crate) fn reads_external_history(
    external: &std::collections::BTreeSet<AgentId>,
    agent_id: &AgentId,
) -> bool {
    external.contains(agent_id)
        || (!external.is_empty()
            && crate::accounts::BUILT_IN_DESCRIPTIONS.contains(&agent_id.0.as_str()))
}

/// Tokens of one model call, or of several added up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tokens {
    /// Input not read from the cache.
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// The part of `cache_write` kept for an hour, priced higher.
    pub cache_write_1h: u64,
    /// Output, reasoning included.
    pub output: u64,
    pub reasoning: u64,
}

impl Tokens {
    pub fn total(&self) -> u64 {
        self.input + self.cache_read + self.cache_write + self.output
    }

    /// Each channel's larger value: copies of one call carry its usage as it grew
    /// (t3code's `mergeUsageCopies`).
    fn max(&self, other: &Self) -> Self {
        Self {
            input: self.input.max(other.input),
            cache_read: self.cache_read.max(other.cache_read),
            cache_write: self.cache_write.max(other.cache_write),
            cache_write_1h: self.cache_write_1h.max(other.cache_write_1h),
            output: self.output.max(other.output),
            reasoning: self.reasoning.max(other.reasoning),
        }
    }

    /// Each channel's smaller value (t3code's `smallestGrokCopy`).
    fn min(&self, other: &Self) -> Self {
        Self {
            input: self.input.min(other.input),
            cache_read: self.cache_read.min(other.cache_read),
            cache_write: self.cache_write.min(other.cache_write),
            cache_write_1h: self.cache_write_1h.min(other.cache_write_1h),
            output: self.output.min(other.output),
            reasoning: self.reasoning.min(other.reasoning),
        }
    }
}

/// The rate a call was billed at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Speed {
    #[default]
    Standard,
    /// Claude's fast mode, Codex's priority tier.
    Fast,
    Ultrafast,
}

/// One model call as a parser read it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Parsed {
    pub timestamp_ms: i64,
    pub model: String,
    pub session: String,
    /// The folder the session worked in, where the line says.
    pub cwd: Option<String>,
    pub tokens: Tokens,
    /// What the agent said the call cost, which beats a computed price.
    pub reported_cost: Option<f64>,
    pub speed: Speed,
    /// The same call in another file or line has the same key ([`dedupe_key`]); 0 for none.
    pub key: u64,
    /// Model calls a record stands for: Grok's turns add up several.
    pub calls: u32,
}

/// A model call as the cache keeps it, its model and session by their index in its file's
/// tables. Serialized as an array, as t3code's compact records are.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "RecordRow", into = "RecordRow")]
pub(crate) struct Record {
    pub timestamp_ms: i64,
    pub model: u32,
    pub session: u32,
    pub tokens: Tokens,
    pub reported_cost: Option<f64>,
    pub speed: Speed,
    pub key: u64,
    pub calls: u32,
}

type RecordRow = (i64, u32, u32, [u64; 6], Option<f64>, Speed, u64, u32);

impl From<RecordRow> for Record {
    fn from(
        (timestamp_ms, model, session, tokens, reported_cost, speed, key, calls): RecordRow,
    ) -> Self {
        let [
            input,
            cache_read,
            cache_write,
            cache_write_1h,
            output,
            reasoning,
        ] = tokens;
        Self {
            timestamp_ms,
            model,
            session,
            tokens: Tokens {
                input,
                cache_read,
                cache_write,
                cache_write_1h,
                output,
                reasoning,
            },
            reported_cost,
            speed,
            key,
            calls,
        }
    }
}

impl From<Record> for RecordRow {
    fn from(record: Record) -> Self {
        let tokens = record.tokens;
        (
            record.timestamp_ms,
            record.model,
            record.session,
            [
                tokens.input,
                tokens.cache_read,
                tokens.cache_write,
                tokens.cache_write_1h,
                tokens.output,
                tokens.reasoning,
            ],
            record.reported_cost,
            record.speed,
            record.key,
            record.calls,
        )
    }
}

impl Record {
    /// A copy of the same call folded into this one, which keeps its time, model and
    /// session, so the call stays where it was first counted.
    fn merge_copy(&mut self, copy: &Record, smallest: bool) {
        self.reported_cost = match (self.reported_cost, copy.reported_cost) {
            (Some(held), Some(copy)) if smallest => Some(held.min(copy)),
            (Some(held), Some(copy)) => Some(held.max(copy)),
            (held, copy) => held.or(copy),
        };
        if smallest {
            self.tokens = self.tokens.min(&copy.tokens);
            self.calls = self.calls.min(copy.calls);
        } else {
            self.tokens = self.tokens.max(&copy.tokens);
            self.calls = self.calls.max(copy.calls);
        }
    }
}

/// A stable 64-bit key for the parts that name one model call, the same on every scan and
/// machine (FNV-1a), so the cache keeps eight bytes rather than the ids. Never 0, which
/// stands for no key.
pub(crate) fn dedupe_key(parts: &[&str]) -> u64 {
    let mut hash = FNV_OFFSET;
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            // A separator, so ("ab", "c") isn't ("a", "bc").
            hash = fnv1a(&[0x1f], hash);
        }
        hash = fnv1a(part.as_bytes(), hash);
    }
    hash.max(1)
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

fn fnv1a(bytes: &[u8], mut hash: u64) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Milliseconds since the epoch of an RFC 3339 time or a number of seconds or
/// milliseconds.
pub(crate) fn timestamp_ms(value: &serde_json::Value) -> Option<i64> {
    match value {
        serde_json::Value::String(text) => parse_time(text),
        serde_json::Value::Number(number) => {
            let number = number.as_f64()?;
            // Seconds until 2286, milliseconds after.
            Some(if number > 1e10 {
                number
            } else {
                number * 1000.0
            } as i64)
        }
        _ => None,
    }
}

pub(crate) fn parse_time(text: &str) -> Option<i64> {
    let timestamp: jiff::Timestamp = text.parse().ok()?;
    Some(timestamp.as_millisecond())
}

/// A count of tokens from a JSON value: a non-negative whole number, else 0.
pub(crate) fn token_count(value: Option<&serde_json::Value>) -> u64 {
    value
        .and_then(|value| {
            value
                .as_u64()
                .or_else(|| value.as_f64().filter(|n| *n >= 0.0).map(|n| n as u64))
        })
        .unwrap_or(0)
}
