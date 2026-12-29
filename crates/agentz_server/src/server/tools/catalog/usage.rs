//! `agentz_usage_stats`: what agents used on this machine, added up from Stats' buckets
//! (`usage_history/aggregate.rs`) to what an agent can read at once — a row for each agent,
//! account and model, and the totals.

use std::collections::BTreeMap;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde_json::{Map, Value, json};

use agentz_protocol::agents::AgentId;
use agentz_protocol::usage_stats::{
    UsageAccount, UsageRange, UsageStats, UsageStatsQuery, UsageTokens,
};
use agentz_protocol::{Request, Response};

use super::{CatalogAction, Failure, answered, arg, bare, invalid};

pub(super) fn usage_stats(arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let time_zone = arg::opt_text(arguments, "timeZone").unwrap_or_default();
    // The days are counted in this zone, so today is its too, or UTC as they are without one.
    let today = jiff::Timestamp::now()
        .to_zoned(TimeZone::get(&time_zone).unwrap_or(TimeZone::UTC))
        .date();
    let range = usage_range(arg::opt_text(arguments, "range").as_deref(), today)?;
    let external = arguments
        .get("external")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|agent| AgentId::new(agent.to_string()))
        .collect();
    Ok(bare(
        String::new(),
        Vec::new(),
        String::new(),
        answered(
            Request::UsageStats(UsageStatsQuery {
                range,
                time_zone,
                external,
                refresh: arg::boolean(arguments, "refresh"),
            }),
            |_, response| match response {
                Response::UsageStats(stats) => Some(usage_summary(&stats)),
                _ => None,
            },
        ),
    ))
}

/// The range a call names, as Stats' own ranges are: a day is the past 24 hours, the others
/// whole days up to `today`.
fn usage_range(range: Option<&str>, today: Date) -> Result<UsageRange, Failure> {
    let days: i64 = match range {
        Some("day") => return Ok(UsageRange::Hours(24)),
        None | Some("week") => 7,
        Some("month") => 30,
        Some("year") => 365,
        Some(range) => return Err(invalid(format!("{range} isn't a range."))),
    };
    let since = today
        .checked_sub(jiff::Span::new().days(days - 1))
        .unwrap_or(today);
    Ok(UsageRange::Days {
        since: since.to_string(),
        until: today.to_string(),
    })
}

/// What was used, added up.
#[derive(Default)]
struct Used {
    tokens: UsageTokens,
    cost_usd: f64,
    calls: u64,
    unpriced_tokens: u64,
}

impl Used {
    fn add(&mut self, other: &Used) {
        self.tokens.add(&other.tokens);
        self.cost_usd += other.cost_usd;
        self.calls += other.calls;
        self.unpriced_tokens += other.unpriced_tokens;
    }

    fn value(&self) -> Value {
        json!({
            "tokens": {
                "input": self.tokens.input,
                "cacheRead": self.tokens.cache_read,
                "cacheWrite": self.tokens.cache_write,
                "output": self.tokens.output,
            },
            "costUsd": (self.cost_usd * 10_000.).round() / 10_000.,
            "calls": self.calls,
            "unpricedTokens": self.unpriced_tokens,
        })
    }
}

/// An agent's own home is never added into agentZ's figures, here as in Stats: it has a total
/// of its own.
fn usage_summary(stats: &UsageStats) -> Value {
    let mut rows: BTreeMap<(&AgentId, &UsageAccount, &str), Used> = BTreeMap::new();
    for bucket in &stats.buckets {
        rows.entry((&bucket.agent, &bucket.account, bucket.model.as_str()))
            .or_default()
            .add(&Used {
                tokens: bucket.tokens,
                cost_usd: bucket.cost_usd,
                calls: bucket.calls,
                unpriced_tokens: bucket.unpriced_tokens,
            });
    }
    let total = |is_external: bool| {
        let mut total = Used::default();
        for ((_, account, _), used) in &rows {
            if (**account == UsageAccount::External) == is_external {
                total.add(used);
            }
        }
        let mut total = total.value();
        total["sessions"] = json!(
            stats
                .sessions
                .iter()
                .filter(|session| (session.account == UsageAccount::External) == is_external)
                .count()
        );
        total
    };
    let has_external = rows
        .keys()
        .any(|(_, account, _)| **account == UsageAccount::External);
    json!({
        "machineId": stats.machine_id,
        "scanning": stats.scanning.is_some(),
        "total": total(false),
        "externalTotal": has_external.then(|| total(true)),
        "usage": rows
            .iter()
            .map(|((agent, account, model), used)| {
                let mut row = used.value();
                row["agentId"] = json!(agent.to_string());
                row["account"] = account_value(account);
                row["model"] = json!(model);
                row
            })
            .collect::<Vec<_>>(),
    })
}

/// An account by its number, as the accounts' tools take it, and the rest in words.
fn account_value(account: &UsageAccount) -> Value {
    match account {
        UsageAccount::Account(id) => json!(id.0),
        UsageAccount::Removed(id) => json!(format!("removed account {}", id.0)),
        UsageAccount::External => json!("external"),
        UsageAccount::ThreadTitles => json!("thread titles"),
        UsageAccount::Unknown(_) => json!("unknown"),
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use agentz_protocol::accounts::AccountId;
    use agentz_protocol::usage_stats::{
        CostByType, PriceSource, UsageBucket, UsagePeriod, UsagePlace, UsagePrices, UsageSession,
    };

    use super::*;

    fn bucket(account: UsageAccount, day: &str, cost_usd: f64) -> UsageBucket {
        UsageBucket {
            period: UsagePeriod {
                day: day.to_string(),
                hour: None,
            },
            agent: AgentId::new("mock"),
            account,
            model: "sonnet".to_string(),
            place: UsagePlace::NotInProject,
            tokens: UsageTokens {
                input: 10,
                cache_read: 20,
                cache_write: 30,
                output: 5,
                reasoning: 1,
            },
            cost_usd,
            cost_by_type: CostByType::default(),
            cache_savings_usd: 0.,
            unpriced_tokens: 2,
            calls: 1,
        }
    }

    fn session(account: UsageAccount) -> UsageSession {
        UsageSession {
            agent: AgentId::new("mock"),
            account,
            place: UsagePlace::NotInProject,
            models: vec!["sonnet".to_string()],
            periods: Vec::new(),
        }
    }

    #[test]
    fn figures_add_up_by_account_and_external_stays_apart() {
        let account = UsageAccount::Account(AccountId(1));
        let summary = usage_summary(&UsageStats {
            machine_id: "machine".to_string(),
            read_at: SystemTime::UNIX_EPOCH,
            scanning: None,
            sources: Vec::new(),
            periods: Vec::new(),
            buckets: vec![
                bucket(account.clone(), "2026-12-01", 0.25),
                bucket(account.clone(), "2026-12-02", 0.5),
                bucket(UsageAccount::ThreadTitles, "2026-12-02", 0.125),
                bucket(UsageAccount::External, "2026-12-02", 7.),
            ],
            sessions: vec![session(account), session(UsageAccount::External)],
            prices: UsagePrices {
                source: PriceSource::BuiltIn,
                updated_at: None,
                set: BTreeMap::new(),
            },
            external_homes: BTreeMap::new(),
        });
        let rows = summary["usage"].as_array().expect("rows");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["account"], json!(1));
        assert_eq!(rows[0]["costUsd"], json!(0.75));
        assert_eq!(rows[0]["calls"], json!(2));
        assert_eq!(
            rows[0]["tokens"],
            json!({"input": 20, "cacheRead": 40, "cacheWrite": 60, "output": 10})
        );
        assert_eq!(summary["total"]["costUsd"], json!(0.875));
        assert_eq!(summary["total"]["sessions"], json!(1));
        assert_eq!(summary["externalTotal"]["costUsd"], json!(7.0));
    }

    #[test]
    fn a_day_is_the_past_24_hours_and_a_week_ends_today() {
        let today = jiff::civil::date(2026, 12, 29);
        assert_eq!(
            usage_range(Some("day"), today).ok(),
            Some(UsageRange::Hours(24))
        );
        assert_eq!(
            usage_range(None, today).ok(),
            Some(UsageRange::Days {
                since: "2026-12-23".to_string(),
                until: "2026-12-29".to_string(),
            })
        );
    }
}
