//! An account's limits from the quota its agent reports over ACP (`quota/status` and its
//! updates): pools of meters, mapped onto the windows the readers give. Each meter with a
//! percentage is a window, named by its length as the readers name theirs ("5-hour",
//! "Weekly"), and one of a later pool after that pool ("Weekly · Opus", as Claude's reader
//! names a model's week). A pool of money (Claude's extra usage, Codex's credits) is the
//! account's extra usage, in the readers' words. The snapshot leaves what the reader found of the login (email,
//! plan, limit resets) as it was.
//!
//! Every thread runs its own agent, and each pushes the limits as it last saw them, which for
//! one that's been idle a while is minutes old; ACP's snapshot says nothing of when it was
//! read. So a snapshot never lowers a window that hasn't reset: within one window, usage only
//! grows (`merge_window`).

use std::time::{Duration, SystemTime};

use agent_client_protocol::v1::schema as acp;
use agent_thread::parse_quota_time;
use agentz_protocol::accounts::{AccountStatus, ExtraUsage, LimitWindow};

use super::claude::{format_money, is_personal_plan, usage_credits_line, usage_credits_off};
use super::codex::credits_left;

/// The pool Claude Agent reports its usage credits in, and Codex its credits.
const CLAUDES_EXTRA_USAGE: &str = "extra_usage";
const CODEXS_CREDITS: &str = "credits";

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;

/// Two resets this close are the same window's, as the vendor and the agent round them.
const SAME_RESET: Duration = Duration::from_secs(10 * 60);

/// Replaces the status's limits with the agent's snapshot, never lowering a window that hasn't
/// reset since. An empty one says nothing.
pub fn apply_quota(status: &mut AccountStatus, pools: &[acp::QuotaPool]) {
    apply_quota_at(status, pools, SystemTime::now());
}

fn apply_quota_at(status: &mut AccountStatus, pools: &[acp::QuotaPool], now: SystemTime) {
    if pools.is_empty() {
        return;
    }
    let mut windows = Vec::new();
    let mut extra_usage = None;
    let mut first_pool = true;
    for pool in pools {
        if let Some(extra) = extra_usage_of(pool, status.plan.as_deref()) {
            extra_usage = extra_usage.or(Some(extra));
        }
        // Not a limit of the plan's, even when the agent says it's used up.
        if &*pool.pool_id.0 == CLAUDES_EXTRA_USAGE {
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
    status.windows = merge_windows(&status.windows, windows, now);
    status.pool = None;
    status.other_pools.clear();
    match extra_usage {
        Some(ExtraUsageRead::Line(line)) => status.extra_usage = Some(line),
        Some(ExtraUsageRead::Nothing) => status.extra_usage = None,
        None => {}
    }
}

/// The snapshot's windows over those already known: each of the snapshot's merged with the
/// known one of its name, then the known ones it left out that haven't reset (an agent that
/// hasn't seen a window yet doesn't report it).
fn merge_windows(
    known: &[LimitWindow],
    snapshot: Vec<LimitWindow>,
    now: SystemTime,
) -> Vec<LimitWindow> {
    let current = |window: &&LimitWindow| window.resets_at.is_some_and(|resets_at| resets_at > now);
    let mut windows: Vec<LimitWindow> = snapshot
        .into_iter()
        .map(|window| {
            match known
                .iter()
                .filter(current)
                .find(|known| known.label == window.label)
            {
                Some(known) => merge_window(known, window),
                None => window,
            }
        })
        .collect();
    for known in known.iter().filter(current) {
        if !windows.iter().any(|window| window.label == known.label) {
            windows.push(known.clone());
        }
    }
    windows
}

/// A window the snapshot reports, given the one already known, which hasn't reset: the later
/// window when their resets differ (the earlier one has ended), else the larger use, as an
/// agent idle since sends what it saw before others' turns.
fn merge_window(known: &LimitWindow, reported: LimitWindow) -> LimitWindow {
    let Some(reported_reset) = reported.resets_at else {
        return LimitWindow {
            used_percent: reported.used_percent.max(known.used_percent),
            ..known.clone()
        };
    };
    let Some(known_reset) = known.resets_at else {
        return reported;
    };
    let gap = reported_reset
        .duration_since(known_reset)
        .or_else(|_| known_reset.duration_since(reported_reset))
        .unwrap_or_default();
    if gap > SAME_RESET {
        return if reported_reset > known_reset {
            reported
        } else {
            known.clone()
        };
    }
    LimitWindow {
        used_percent: reported.used_percent.max(known.used_percent),
        length: reported.length.or(known.length),
        ..reported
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
        // A balance that's spent isn't a limit the account waits for.
        (None, true) if is_window(meter) => 100.,
        (None, _) => return None,
    };
    let length = meter.window.as_deref().and_then(parse_duration);
    let base = length
        .and_then(length_name)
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
fn length_name(length: Duration) -> Option<String> {
    match length.as_secs() {
        secs if secs > 0 && secs <= 12 * HOUR => Some(hours_name(length)),
        DAY => Some("Daily".into()),
        secs if secs == 7 * DAY => Some("Weekly".into()),
        secs if (28 * DAY..=31 * DAY).contains(&secs) => Some("Monthly".into()),
        _ => None,
    }
}

/// A short window's name, "5-hour": the one name for it whichever agent has it, and whether
/// its reader or the running agent reported it.
pub(super) fn hours_name(length: Duration) -> String {
    format!("{}-hour", length.as_secs().div_ceil(HOUR))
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

/// What a snapshot says of the account's extra usage.
enum ExtraUsageRead {
    Line(ExtraUsage),
    /// There's none to show, so what was read before goes.
    Nothing,
}

/// The pool as the account's extra usage, worded as the readers word theirs: the two take
/// turns on one account, the agent's while a thread of it runs. `None` for a pool that isn't
/// money, or that says less than a reader does.
fn extra_usage_of(pool: &acp::QuotaPool, plan: Option<&str>) -> Option<ExtraUsageRead> {
    match &*pool.pool_id.0 {
        CLAUDES_EXTRA_USAGE => {
            let is_personal = plan.is_some_and(is_personal_plan);
            let is_on = !matches!(pool.state, Some(acp::QuotaPoolState::Unavailable));
            let line = match pool.meters.first() {
                None if is_on => return None,
                None => usage_credits_off(is_personal, pool.description.clone()),
                Some(meter) => usage_credits_line(
                    is_personal,
                    is_on,
                    meter.limit,
                    meter.used,
                    // Without one, the agent has only heard whether they can be used.
                    meter.unit.as_deref()?,
                ),
            };
            Some(line.map_or(ExtraUsageRead::Nothing, ExtraUsageRead::Line))
        }
        CODEXS_CREDITS => {
            let balance = pool
                .meters
                .iter()
                .find(|meter| meter.unit.as_deref() == Some("credits") && !is_window(meter))
                .and_then(|meter| {
                    let is_spent = matches!(meter.status, Some(acp::QuotaMeterStatus::Exceeded));
                    Some(if is_spent { 0. } else { meter.remaining? })
                });
            match balance {
                Some(balance) if balance > 0. => Some(ExtraUsageRead::Line(credits_left(balance))),
                // Without credits, a cap on what may be spent is what's left to show.
                _ => money_of(pool)
                    .map(ExtraUsageRead::Line)
                    .or_else(|| balance.map(|_| ExtraUsageRead::Nothing)),
            }
        }
        _ => money_of(pool).map(ExtraUsageRead::Line),
    }
}

/// Another agent's pool of money, or one that's off with nothing to measure: "$228.60 of
/// $500.00 left this month", "$12.00 spent", or why it's off.
fn money_of(pool: &acp::QuotaPool) -> Option<ExtraUsage> {
    let label = pool.label.clone().unwrap_or_else(|| "Extra usage".into());
    if pool.meters.is_empty() {
        let off = matches!(pool.state, Some(acp::QuotaPoolState::Unavailable));
        return off.then(|| ExtraUsage {
            label,
            summary: pool.description.clone().unwrap_or_else(|| "Off".into()),
            note: None,
        });
    }
    let meter = pool
        .meters
        .iter()
        .find(|meter| meter.unit.as_deref().is_some_and(is_currency))?;
    let currency = meter.unit.as_deref().unwrap_or("USD");
    let money = |amount: f64| format_money(amount, currency);
    let period = match meter.window.as_deref().and_then(parse_duration) {
        Some(length) if length_name(length).as_deref() == Some("Monthly") => " this month",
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
    Some(ExtraUsage {
        label,
        summary,
        note: None,
    })
}

/// Whether the meter runs over a time and starts again, as a plan's limits do and a balance
/// doesn't.
fn is_window(meter: &acp::QuotaMeter) -> bool {
    meter.window.is_some()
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
                {"poolId": "extra_usage", "label": "Extra usage", "state": "available", "meters": [
                    {"meterId": "monthly_cap", "label": "Monthly spend limit", "usedPercent": 40,
                     "used": 200, "limit": 500, "unit": "USD"},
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
                ("5-hour", 42.5, Some(5 * HOUR)),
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
                label: "Usage credits".into(),
                summary: "$300.00 of $500.00 left this month".into(),
                note: None,
            })
        );
        assert_eq!(status.email.as_deref(), Some("me@example.com"));
        assert_eq!(status.plan.as_deref(), Some("Max"));
    }

    #[test]
    fn an_empty_snapshot_keeps_what_was_read() {
        let mut status = AccountStatus {
            windows: vec![LimitWindow {
                label: "5-hour".into(),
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

    fn window(label: &str, used_percent: f64, resets_at: Option<SystemTime>) -> LimitWindow {
        LimitWindow {
            label: label.into(),
            used_percent,
            resets_at,
            length: None,
        }
    }

    fn session_pools(used_percent: f64, resets_at: &str) -> Vec<acp::QuotaPool> {
        pools(serde_json::json!([
            {"poolId": "plan", "meters": [{"meterId": "five_hour", "usedPercent": used_percent,
                                           "window": "PT5H", "resetsAt": resets_at}]},
        ]))
    }

    fn used(status: &AccountStatus) -> Vec<(&str, f64)> {
        status
            .windows
            .iter()
            .map(|window| (window.label.as_str(), window.used_percent))
            .collect()
    }

    /// Several threads' agents push what each last saw: one idle since sends an older,
    /// lower number, which must not take the window back.
    #[test]
    fn an_older_snapshot_never_lowers_a_window() {
        let now = parse_quota_time("2026-12-17T12:00:00Z").expect("a time");
        let resets_at = "2026-12-17T15:00:00Z";
        let mut status = AccountStatus::default();
        apply_quota_at(&mut status, &session_pools(80., resets_at), now);
        apply_quota_at(&mut status, &session_pools(60., resets_at), now);
        assert_eq!(used(&status), [("5-hour", 80.)]);
        // The vendor rounds its reset a little differently from the agent's events.
        apply_quota_at(
            &mut status,
            &session_pools(70., "2026-12-17T15:00:30Z"),
            now,
        );
        assert_eq!(used(&status), [("5-hour", 80.)]);
        apply_quota_at(&mut status, &session_pools(85., resets_at), now);
        assert_eq!(used(&status), [("5-hour", 85.)]);
    }

    #[test]
    fn a_new_window_starts_from_its_own_use() {
        let now = parse_quota_time("2026-12-17T16:00:00Z").expect("a time");
        let mut status = AccountStatus {
            windows: vec![window(
                "5-hour",
                90.,
                parse_quota_time("2026-12-17T15:00:00Z"),
            )],
            ..AccountStatus::default()
        };
        apply_quota_at(&mut status, &session_pools(5., "2026-12-17T20:00:00Z"), now);
        assert_eq!(used(&status), [("5-hour", 5.)]);

        // An agent that still has the ended window's reset doesn't bring it back.
        let earlier = parse_quota_time("2026-12-17T12:00:00Z").expect("a time");
        let mut status = AccountStatus {
            windows: vec![window(
                "5-hour",
                5.,
                parse_quota_time("2026-12-17T20:00:00Z"),
            )],
            ..AccountStatus::default()
        };
        apply_quota_at(
            &mut status,
            &session_pools(90., "2026-12-17T15:00:00Z"),
            earlier,
        );
        assert_eq!(used(&status), [("5-hour", 5.)]);
    }

    #[test]
    fn a_window_a_snapshot_leaves_out_stays_until_it_resets() {
        let now = parse_quota_time("2026-12-17T12:00:00Z").expect("a time");
        let mut status = AccountStatus {
            windows: vec![
                window("5-hour", 10., parse_quota_time("2026-12-17T15:00:00Z")),
                window("Weekly", 40., parse_quota_time("2026-12-20T09:00:00Z")),
                window(
                    "Weekly · Opus",
                    7.,
                    parse_quota_time("2026-12-17T11:00:00Z"),
                ),
            ],
            ..AccountStatus::default()
        };
        apply_quota_at(
            &mut status,
            &session_pools(12., "2026-12-17T15:00:00Z"),
            now,
        );
        assert_eq!(used(&status), [("5-hour", 12.), ("Weekly", 40.)]);
    }

    /// The account's extra usage after a snapshot of `pool`, over a line read before.
    fn extra_usage_after(plan: &str, pool: serde_json::Value) -> Option<String> {
        let mut status = AccountStatus {
            plan: Some(plan.into()),
            extra_usage: Some(ExtraUsage {
                label: "Read before".into(),
                summary: String::new(),
                note: None,
            }),
            ..AccountStatus::default()
        };
        apply_quota(
            &mut status,
            &pools(serde_json::json!([
                {"poolId": "plan", "meters": [{"meterId": "five_hour", "usedPercent": 5,
                                               "window": "PT5H"}]},
                pool,
            ])),
        );
        assert_eq!(used(&status), [("5-hour", 5.)]);
        status.extra_usage.map(|extra| match extra.note {
            Some(note) => format!("{} · {} · {note}", extra.label, extra.summary),
            None => format!("{} · {}", extra.label, extra.summary),
        })
    }

    /// Claude Agent's extra usage pool says what its reader says, in the same words
    /// (`accounts/claude.rs`' `usage_credits_are_read_as_claude_code_shows_them`).
    #[test]
    fn claudes_usage_credits_read_as_its_readers() {
        let on = |amounts: serde_json::Value| {
            let mut meter = serde_json::json!({"meterId": "monthly_cap",
                "label": "Monthly spend limit"});
            let fields = amounts.as_object().expect("fields").clone();
            meter.as_object_mut().expect("a meter").extend(fields);
            serde_json::json!({"poolId": "extra_usage", "label": "Extra usage",
                "state": "available", "meters": [meter]})
        };
        let off = serde_json::json!({"poolId": "extra_usage", "label": "Extra usage",
            "state": "unavailable", "description": "Extra usage is not set up", "meters": []});
        assert_eq!(
            extra_usage_after("Ultra", off.clone()).as_deref(),
            Some("Usage credits · Off · Extra usage is not set up")
        );
        assert_eq!(extra_usage_after("Team Premium", off.clone()), None);
        let mut disabled = off;
        disabled["description"] = "Disabled by your organization".into();
        assert_eq!(
            extra_usage_after("Team Premium", disabled).as_deref(),
            Some("Usage credits · Off · Disabled by your organization")
        );
        assert_eq!(
            extra_usage_after("Pro", on(serde_json::json!({"used": 12, "unit": "USD"}))).as_deref(),
            Some("Usage credits · Unlimited")
        );
        assert_eq!(
            extra_usage_after("Team", on(serde_json::json!({"used": 12, "unit": "CHF"})))
                .as_deref(),
            Some("Usage credits · CHF 12.00 spent")
        );
        // A yen has no cents.
        assert_eq!(
            extra_usage_after(
                "Max",
                on(serde_json::json!({"used": 1200, "limit": 500000, "unit": "JPY"}))
            )
            .as_deref(),
            Some("Usage credits · ¥498,800 of ¥500,000 left this month")
        );
        // Only whether it can be used is known: no amounts, and no limit used up either.
        assert_eq!(
            extra_usage_after("Max", on(serde_json::json!({"status": "exceeded"}))).as_deref(),
            Some("Read before · ")
        );
    }

    /// Codex's credits as codex-acp reports them: a balance, with a cap on them beside it.
    #[test]
    fn codexs_credits_are_no_limit() {
        let credits = |meters: serde_json::Value| {
            extra_usage_after(
                "Plus",
                serde_json::json!({"poolId": "credits", "label": "Credits", "meters": meters}),
            )
        };
        let balance = |remaining: f64| serde_json::json!({"meterId": "balance", "unit": "credits", "remaining": remaining});
        let spent = serde_json::json!({"meterId": "balance", "unit": "credits", "remaining": 0,
            "status": "exceeded"});
        let cap = serde_json::json!({"meterId": "spend_cap", "label": "Monthly spend limit",
            "window": "P1M", "unit": "USD", "used": 5, "limit": 20});
        assert_eq!(
            credits(serde_json::json!([balance(1240.)])).as_deref(),
            Some("Credits · 1,240 left")
        );
        assert_eq!(credits(serde_json::json!([spent])), None);
        // Unlimited credits have no meter, and the reader names them.
        assert_eq!(
            credits(serde_json::json!([])).as_deref(),
            Some("Read before · ")
        );
        assert_eq!(
            credits(serde_json::json!([balance(3.), cap])).as_deref(),
            Some("Credits · 3 left")
        );
        assert_eq!(
            credits(serde_json::json!([spent, cap])).as_deref(),
            Some("Credits · $15.00 of $20.00 left this month")
        );

        // A cap counted in credits is a limit that resets.
        let mut status = AccountStatus::default();
        apply_quota(
            &mut status,
            &pools(serde_json::json!([
                {"poolId": "codex", "meters": [{"meterId": "primary", "usedPercent": 5,
                                                "window": "PT5H"}]},
                {"poolId": "credits", "label": "Credits", "meters": [
                    balance(30.),
                    {"meterId": "spend_cap", "window": "P1M", "unit": "credits", "used": 5,
                     "limit": 20},
                ]},
            ])),
        );
        assert_eq!(used(&status), [("5-hour", 5.), ("Monthly · Credits", 25.)]);
        assert!(status.extra_usage.is_some());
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
