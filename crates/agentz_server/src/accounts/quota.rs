//! An account's limits from the quota its agent reports over ACP (`quota/status` and its
//! updates): pools of meters, mapped onto the windows the readers give. Each meter with a
//! percentage is a window, named by its length as the readers name theirs ("Session",
//! "Weekly"), and one of a later pool after that pool ("Weekly · Opus", as Claude's reader
//! names a model's week). A pool of money (Claude's extra usage, Codex's credits) is the
//! account's extra usage. The snapshot leaves what the reader found of the login (email,
//! plan, limit resets) as it was.

use std::time::Duration;

use agent_client_protocol::v1::schema as acp;
use agent_thread::parse_quota_time;
use agentz_protocol::accounts::{AccountStatus, ExtraUsage, LimitWindow};

use super::claude::format_money;

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;

/// Replaces the status's limits with the agent's snapshot. An empty one says nothing.
pub fn apply_quota(status: &mut AccountStatus, pools: &[acp::QuotaPool]) {
    if pools.is_empty() {
        return;
    }
    let mut windows = Vec::new();
    let mut extra_usage = None;
    let mut first_pool = true;
    for pool in pools {
        if let Some(extra) = extra_usage_of(pool) {
            extra_usage = extra_usage.or(Some(extra));
            continue;
        }
        let pool_windows: Vec<LimitWindow> = pool
            .meters
            .iter()
            .filter_map(|meter| window(pool, meter, first_pool))
            .collect();
        if !pool_windows.is_empty() {
            first_pool = false;
            windows.extend(pool_windows);
        }
    }
    status.windows = windows;
    status.pool = None;
    status.other_pools.clear();
    if extra_usage.is_some() {
        status.extra_usage = extra_usage;
    }
}

fn window(pool: &acp::QuotaPool, meter: &acp::QuotaMeter, first_pool: bool) -> Option<LimitWindow> {
    if meter.unit.as_deref().is_some_and(is_currency) {
        return None;
    }
    let exceeded = matches!(meter.status, Some(acp::QuotaMeterStatus::Exceeded));
    let measured = meter.used_percent.or_else(|| {
        let (used, limit) = (meter.used?, meter.limit?);
        (limit > 0.).then(|| used / limit * 100.)
    });
    let used_percent = match (measured, exceeded) {
        (Some(percent), true) => percent.max(100.),
        (Some(percent), false) => percent,
        (None, true) => 100.,
        (None, false) => return None,
    };
    let length = meter.window.as_deref().and_then(parse_duration);
    let base = length
        .and_then(length_name)
        .map(str::to_string)
        .or_else(|| meter.label.clone())
        .or_else(|| pool.label.clone())
        .unwrap_or_else(|| meter.meter_id.0.to_string());
    let label = match pool.label.as_deref().filter(|_| !first_pool) {
        Some(pool_label) => format!("{base} · {}", pool_name(pool_label, &base)),
        None => base,
    };
    Some(LimitWindow {
        label,
        used_percent,
        resets_at: meter.resets_at.as_deref().and_then(parse_quota_time),
        length,
    })
}

/// The readers' names for windows by their length.
fn length_name(length: Duration) -> Option<&'static str> {
    match length.as_secs() {
        secs if secs > 0 && secs <= 12 * HOUR => Some("Session"),
        DAY => Some("Daily"),
        secs if secs == 7 * DAY => Some("Weekly"),
        secs if (28 * DAY..=31 * DAY).contains(&secs) => Some("Monthly"),
        _ => None,
    }
}

/// A later pool's label without the words its window's name already says: Claude's
/// "Opus weekly" is "Opus" beside "Weekly".
fn pool_name(pool_label: &str, base: &str) -> String {
    let base = base.to_lowercase();
    let name: Vec<&str> = pool_label
        .split_whitespace()
        .filter(|word| word.to_lowercase() != base)
        .collect();
    if name.is_empty() {
        pool_label.to_string()
    } else {
        name.join(" ")
    }
}

/// A pool of money, or one that's off with nothing to measure, as the extra usage the readers
/// show: "$228.60 of $500.00 left this month", "$12.00 spent", or why it's off.
fn extra_usage_of(pool: &acp::QuotaPool) -> Option<ExtraUsage> {
    let label = pool.label.clone().unwrap_or_else(|| "Extra usage".into());
    if pool.meters.is_empty() {
        let off = matches!(pool.state, Some(acp::QuotaPoolState::Unavailable));
        return off.then(|| ExtraUsage {
            label,
            summary: pool.description.clone().unwrap_or_else(|| "Off".into()),
        });
    }
    let meter = pool
        .meters
        .iter()
        .find(|meter| meter.unit.as_deref().is_some_and(is_currency))?;
    let currency = meter.unit.as_deref().unwrap_or("USD");
    let money = |amount: f64| format_money(amount * 100., currency);
    let period = match meter.window.as_deref().and_then(parse_duration) {
        Some(length) if length_name(length) == Some("Monthly") => " this month",
        _ => "",
    };
    let left = meter.remaining.or_else(|| Some(meter.limit? - meter.used?));
    let summary = match (meter.limit, left, meter.used) {
        (Some(limit), Some(left), _) => {
            format!("{} of {} left{period}", money(left), money(limit))
        }
        (_, Some(left), None) => format!("{} left", money(left)),
        (None, _, Some(used)) => format!("{} spent", money(used)),
        _ => return None,
    };
    Some(ExtraUsage { label, summary })
}

/// ISO 4217's three capital letters, as ACP names a currency unit.
fn is_currency(unit: &str) -> bool {
    unit.len() == 3 && unit.chars().all(|letter| letter.is_ascii_uppercase())
}

/// An ISO 8601 duration such as `PT5H`, `P7D` or `P1M` (a month as 30 days, a year as 365).
fn parse_duration(text: &str) -> Option<Duration> {
    let rest = text.strip_prefix('P')?;
    let (date, time) = rest.split_once('T').unwrap_or((rest, ""));
    let mut secs = 0u64;
    let mut read = |part: &str, units: &[(char, u64)]| -> Option<()> {
        let mut number = String::new();
        for character in part.chars() {
            if character.is_ascii_digit() {
                number.push(character);
                continue;
            }
            let (_, scale) = units.iter().find(|(unit, _)| *unit == character)?;
            secs += number.parse::<u64>().ok()? * scale;
            number.clear();
        }
        number.is_empty().then_some(())
    };
    read(
        date,
        &[
            ('Y', 365 * DAY),
            ('M', 30 * DAY),
            ('W', 7 * DAY),
            ('D', DAY),
        ],
    )?;
    read(time, &[('H', HOUR), ('M', 60), ('S', 1)])?;
    (secs > 0).then(|| Duration::from_secs(secs))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pools(json: serde_json::Value) -> Vec<acp::QuotaPool> {
        serde_json::from_value(json).expect("pools")
    }

    /// Claude Agent's snapshot: its plan's windows, a model's week, and its extra usage.
    #[test]
    fn claudes_pools_are_its_readers_windows() {
        let mut status = AccountStatus {
            email: Some("me@example.com".into()),
            plan: Some("Max".into()),
            ..AccountStatus::default()
        };
        apply_quota(
            &mut status,
            &pools(serde_json::json!([
                {"poolId": "plan", "label": "Plan usage", "state": "available", "meters": [
                    {"meterId": "five_hour", "label": "5-hour limit", "usedPercent": 42.5,
                     "window": "PT5H", "resetsAt": "2026-12-17T15:00:00Z"},
                    {"meterId": "seven_day", "label": "Weekly limit", "usedPercent": 97,
                     "window": "P7D", "resetsAt": "2026-12-20T09:00:00Z", "status": "exceeded"},
                ]},
                {"poolId": "seven_day_opus", "label": "Opus weekly", "meters": [
                    {"meterId": "seven_day", "label": "Weekly limit", "usedPercent": 10,
                     "window": "P7D"},
                ]},
                {"poolId": "extra_usage", "label": "Extra usage", "meters": [
                    {"meterId": "monthly_cap", "label": "Monthly spend limit", "usedPercent": 40,
                     "used": 200, "limit": 500, "unit": "USD", "window": "P1M"},
                ]},
            ])),
        );
        let windows: Vec<(&str, f64, Option<u64>)> = status
            .windows
            .iter()
            .map(|window| {
                (
                    window.label.as_str(),
                    window.used_percent,
                    window.length.map(|length| length.as_secs()),
                )
            })
            .collect();
        assert_eq!(
            windows,
            [
                ("Session", 42.5, Some(5 * HOUR)),
                // Exceeded is used up, whatever the percentage says.
                ("Weekly", 100., Some(7 * DAY)),
                ("Weekly · Opus", 10., Some(7 * DAY)),
            ]
        );
        assert_eq!(
            status.windows[0].resets_at,
            parse_quota_time("2026-12-17T15:00:00Z")
        );
        assert_eq!(
            status.extra_usage,
            Some(ExtraUsage {
                label: "Extra usage".into(),
                summary: "$300.00 of $500.00 left this month".into(),
            })
        );
        assert_eq!(status.email.as_deref(), Some("me@example.com"));
        assert_eq!(status.plan.as_deref(), Some("Max"));
    }

    #[test]
    fn an_empty_snapshot_keeps_what_was_read() {
        let mut status = AccountStatus {
            windows: vec![LimitWindow {
                label: "Session".into(),
                used_percent: 20.,
                resets_at: None,
                length: None,
            }],
            ..AccountStatus::default()
        };
        let before = status.clone();
        apply_quota(&mut status, &[]);
        assert_eq!(status, before);
    }

    #[test]
    fn a_pool_that_is_off_is_extra_usage_off() {
        let mut status = AccountStatus::default();
        apply_quota(
            &mut status,
            &pools(serde_json::json!([
                {"poolId": "plan", "meters": [{"meterId": "five_hour", "usedPercent": 5,
                                               "window": "PT5H"}]},
                {"poolId": "extra_usage", "label": "Extra usage", "state": "unavailable",
                 "description": "Extra usage is not set up", "meters": []},
            ])),
        );
        assert_eq!(status.windows.len(), 1);
        assert_eq!(
            status.extra_usage.map(|extra| extra.summary),
            Some("Extra usage is not set up".to_string())
        );
    }

    #[test]
    fn reads_iso_durations() {
        assert_eq!(parse_duration("PT5H"), Some(Duration::from_secs(5 * HOUR)));
        assert_eq!(parse_duration("P7D"), Some(Duration::from_secs(7 * DAY)));
        assert_eq!(parse_duration("P1M"), Some(Duration::from_secs(30 * DAY)));
        assert_eq!(
            parse_duration("P1DT12H"),
            Some(Duration::from_secs(36 * HOUR))
        );
        assert_eq!(parse_duration("PT90M"), Some(Duration::from_secs(90 * 60)));
        assert_eq!(parse_duration("5H"), None);
        assert_eq!(parse_duration("P"), None);
        assert_eq!(parse_duration("PT5X"), None);
    }
}
