//! What an opened "Read agents' usage" shows: each account with its limits, as the usage
//! sheet words them, as of the reading the answer brought.

use std::time::{Duration, SystemTime};

use agentz_protocol::accounts::LimitWindow;
use chrono::DateTime;
use serde_json::Value;

use super::row_parts::{OwnPart, Span};
use super::text_in;
use crate::times::format_moment;
use crate::usage_limits::format_resets_in;

pub(super) fn parts(output: &Value, now: SystemTime) -> Vec<OwnPart> {
    let mut parts = Vec::new();
    for agent in list(output, "agents") {
        let Some(name) = text_in(agent.get("name")) else {
            continue;
        };
        for account in list(agent, "accounts") {
            parts.extend(account_parts(&name, account, now));
        }
    }
    parts
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn account_parts(agent: &str, account: &Value, now: SystemTime) -> Vec<OwnPart> {
    let mut heading = vec![Span::bright(agent)];
    heading.extend(
        ["name", "email", "account"]
            .iter()
            .find_map(|key| text_in(account.get(*key)))
            .map(Span::plain),
    );
    heading.extend(text_in(account.get("plan")).map(Span::dim));
    let pools = list(account, "otherPools");
    let has_windows = !list(account, "windows").is_empty()
        || pools.iter().any(|pool| !list(pool, "windows").is_empty());
    if account.get("loggedIn").and_then(Value::as_bool) == Some(false) {
        heading.push(Span::plain("not logged in"));
    } else if !has_windows {
        heading.push(Span::plain("no limits read"));
    }
    heading.extend(used_up(account, now));
    let mut parts = vec![OwnPart::Line(heading)];
    let pool = text_in(account.get("pool"));
    parts.extend(window_parts(account, pool.as_deref(), now));
    for pool in pools {
        let label = text_in(pool.get("label"));
        parts.extend(window_parts(pool, label.as_deref(), now));
        if let Some(used_up) = used_up(pool, now) {
            let name = Span::dim(label.unwrap_or_default());
            parts.push(OwnPart::Line(vec![name, used_up]));
        }
    }
    parts
}

fn used_up(limits: &Value, now: SystemTime) -> Option<Span> {
    if limits.get("usedUp").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let until = moment(limits.get("usedUpUntil"));
    Some(Span::error(match until {
        Some(until) if until > now => format!("used up until {}", format_moment(until, now)),
        _ => "used up".to_string(),
    }))
}

/// A line per window: "5-hour · Gemini", "42% left", "resets in 2h 13m".
fn window_parts(limits: &Value, pool: Option<&str>, now: SystemTime) -> Vec<OwnPart> {
    list(limits, "windows")
        .iter()
        .filter_map(|given| {
            let window = LimitWindow {
                label: text_in(given.get("label"))?,
                used_percent: given.get("usedPercent").and_then(Value::as_f64)?,
                resets_at: moment(given.get("resetsAt")),
                length: given
                    .get("lengthSeconds")
                    .and_then(Value::as_u64)
                    .map(Duration::from_secs),
            };
            let mut spans = vec![Span::dim(match pool {
                Some(pool) => format!("{} · {pool}", window.label),
                None => window.label.clone(),
            })];
            // The window had started over by the time it was asked about, so what the reading
            // says of it was out of date already.
            if given.get("resetSinceRead").and_then(Value::as_bool) == Some(true) {
                spans.push(Span::plain("reset since it was read"));
                return Some(OwnPart::Line(spans));
            }
            spans.push(Span::plain(format!("{}% left", window.left_percent())));
            // An old call's reset has long passed, and says nothing any more.
            if window.resets_at.is_some_and(|resets_at| resets_at > now) {
                spans.extend(format_resets_in(&window, now).map(Span::dim));
            }
            Some(OwnPart::Line(spans))
        })
        .collect()
}

fn moment(given: Option<&Value>) -> Option<SystemTime> {
    DateTime::parse_from_rfc3339(&text_in(given)?)
        .ok()
        .map(SystemTime::from)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn lines(output: &Value, now: &str) -> Vec<String> {
        let now = moment(Some(&json!(now))).expect("a time");
        parts(output, now)
            .iter()
            .map(|part| match part {
                OwnPart::Line(spans) => spans
                    .iter()
                    .map(|span| span.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" | "),
                other => panic!("not a line: {other:?}"),
            })
            .collect()
    }

    /// Every account with what's left of each limit, none of the fields written for the agent.
    #[test]
    fn usage_reads_as_each_accounts_limits() {
        let output = json!({
            "agents": [
                {"agentId": "claude", "name": "Claude Agent", "defaultAccount": "1", "accounts": [
                    {"account": "1", "name": null, "email": "ana@example.com", "plan": "Max",
                     "loggedIn": true, "usedUp": false, "usedUpUntil": null, "otherPools": [],
                     "windows": [
                        {"label": "5-hour", "usedPercent": 58.0,
                         "resetsAt": "2026-12-29T12:13:00Z", "resetSinceRead": false},
                        {"label": "Weekly", "usedPercent": 90.0,
                         "resetsAt": "2026-12-29T09:00:00Z", "resetSinceRead": true},
                     ]},
                    {"account": "2", "name": "Work", "loggedIn": false, "windows": []},
                    {"account": "3", "name": "Spare", "loggedIn": true, "windows": []},
                ]},
                {"agentId": "agy", "name": "Antigravity", "accounts": [
                    {"account": "1", "name": "Home", "loggedIn": true, "pool": "Gemini",
                     "windows": [{"label": "5-hour", "usedPercent": 10.0}],
                     "otherPools": [{"label": "Claude", "usedUp": true,
                        "windows": [{"label": "5-hour", "usedPercent": 100.0}]}]},
                ]},
            ],
            "checkedAt": "2026-12-29T10:00:00Z",
            "note": "Each account's last reading",
        });
        assert_eq!(
            lines(&output, "2026-12-29T10:00:00Z"),
            [
                "Claude Agent | ana@example.com | Max",
                "5-hour | 42% left | resets in 2h 13m",
                "Weekly | reset since it was read",
                "Claude Agent | Work | not logged in",
                "Claude Agent | Spare | no limits read",
                "Antigravity | Home",
                "5-hour · Gemini | 90% left",
                "5-hour · Claude | 0% left",
                "Claude | used up",
            ]
        );
        // Read again later, a reset that has passed no longer counts down.
        assert_eq!(
            lines(&output, "2026-12-30T10:00:00Z")[1],
            "5-hour | 42% left"
        );
    }
}
