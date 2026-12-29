//! An account's limits, drawn as one meter in two sizes everywhere (`design/december-29`,
//! topic 7a). `full_meter` is the full one: a card with the window's name, what's left, its
//! bar, its pace and when it resets, in Usage, the account's dialog and the account just
//! added. The small one is just the number and the time: the list of accounts' cell here, the
//! thread panel's rows, and `popover`'s, which those rows and the composer's gauge open. The
//! bar (`meter`), its number and its warning share one tone, by whether the window lasts until
//! its reset at the rate it's been used, as OpenUsage's meters judge it. `model_limits` has
//! the tones, and says which of an account's limits a model spends.

#[cfg(test)]
mod drawn_tests;
mod full_meter;
pub(crate) mod meter;
pub(crate) mod model_limits;
mod popover;
pub(crate) mod refresh;

pub(crate) use full_meter::{METER_GAP, render_full_meters};
pub(crate) use popover::{LimitResetAction, UsagePopover};

use std::time::SystemTime;

use agentz_protocol::accounts::{
    AccountStatus, ExtraUsage, LimitResets, LimitWindow, used_up_window,
};
pub(crate) use agentz_protocol::accounts::{Pace, pace};
use gpui::{AnyElement, AnyView, App, ClickEvent, FontWeight};
use ui::{Tooltip, prelude::*};

use crate::app_settings::UsageWindow;
use crate::times::{format_moment, format_span};
use meter::{render_limit_bar, reset_lane};
use model_limits::{tightest, usage_tone};

/// At or under this much left, a bar turns red (critically low).
pub(crate) const CRITICAL_PERCENT: u8 = 10;
/// At or under this much left, a bar whose pace isn't known turns yellow.
pub(crate) const LOW_PERCENT: u8 = 15;
/// The narrowest a full meter is in an account's dialog, before the next goes under it.
const LEAST_METER_WIDTH: Pixels = px(160.);

/// A window's warning: `~4% spare` when it will be close, `Runs out in 9h 12m` when it won't
/// last. Nothing while it's on course.
pub(crate) fn pace_note(pace: Pace) -> Option<String> {
    match pace {
        Pace::OnCourse { .. } => None,
        Pace::Close { spare, .. } => Some(format!("~{spare}% spare")),
        Pace::RunsOut {
            runs_out_in: Some(runs_out_in),
            ..
        } => Some(format!("Runs out in {}", format_span(runs_out_in))),
        Pace::RunsOut {
            runs_out_in: None, ..
        } => Some("Runs out at reset".to_string()),
    }
}

/// OpenUsage's tooltip: where the pace lands at the reset.
pub(crate) fn pace_projection(pace: Pace) -> String {
    match pace {
        Pace::OnCourse { projected_used } => {
            format!("~{}% left at reset", (100. - projected_used).round() as u8)
        }
        Pace::Close { projected_used, .. } => {
            format!("~{}% used at reset", projected_used.round() as u8)
        }
        Pace::RunsOut { projected_used, .. } if projected_used > 100. => format!(
            "~{}% over the limit at reset",
            ((projected_used - 100.).round() as u32).max(1)
        ),
        Pace::RunsOut { .. } => "~100% used at reset".to_string(),
    }
}

/// Past its reset, until the next read: what the last read says is out of date.
pub(crate) fn is_resetting(window: &LimitWindow, now: SystemTime) -> bool {
    window.resets_at.is_some_and(|resets_at| resets_at <= now)
}

/// An account's windows flattened for a view with no pool tabs: each window's label names
/// its pool, since Gemini's and the third-party models' 5-hour windows would otherwise read
/// alike.
pub(crate) fn windows_with_pool_labels(status: &AccountStatus) -> Vec<LimitWindow> {
    let mut windows = Vec::new();
    let mut add = |pool: Option<&str>, window: &LimitWindow| {
        let mut window = window.clone();
        if let Some(pool) = pool {
            window.label = format!("{} · {pool}", window.label);
        }
        windows.push(window);
    };
    for window in &status.windows {
        add(status.pool.as_deref(), window);
    }
    for pool in &status.other_pools {
        for window in &pool.windows {
            add(Some(&pool.label), window);
        }
    }
    windows
}

/// The account's windows as full meters, for its dialog and the account just added. `key` tells
/// the account's meters apart in tests.
pub(crate) fn render_limit_windows(
    key: &str,
    windows: &[LimitWindow],
    now: SystemTime,
    cx: &App,
) -> AnyElement {
    render_full_meters(
        &format!("limit-{key}"),
        key,
        windows,
        LEAST_METER_WIDTH,
        false,
        now,
        cx,
    )
    .into_any_element()
}

/// The small meter in the list of accounts: what's left and when it resets, over a thin bar.
/// `key` and `index` name its bar in tests, as a row's.
pub(crate) fn render_limit_cell(
    key: &str,
    index: usize,
    window: &LimitWindow,
    now: SystemTime,
    cx: &App,
) -> AnyElement {
    let left = window.left_percent();
    let (text, color) = if is_resetting(window, now) {
        ("Resetting".to_string(), Color::Muted)
    } else if left == 0 {
        ("Used up".to_string(), Color::Error)
    } else {
        (format!("{left}%"), usage_tone(window, now).text_color())
    };
    v_flex()
        .min_w_0()
        .gap_1()
        .child(
            h_flex()
                .gap_1p5()
                .child(
                    Label::new(text)
                        .size(LabelSize::Small)
                        .weight(FontWeight::MEDIUM)
                        .color(color),
                )
                .child(div().flex_1())
                .children(format_short_resets_in(window, now).map(|resets| {
                    div().flex_none().child(
                        Label::new(resets)
                            .size(LabelSize::XSmall)
                            .color(Color::Placeholder),
                    )
                })),
        )
        .child(render_bar(key, index, window, now, px(4.), cx))
        .into_any_element()
}

/// t3code's `ResetCredits` under an account's limits: how many limit resets it has and when
/// the next expires, with Use Reset, which asks first.
pub(crate) fn render_limit_resets(
    key: &str,
    resets: LimitResets,
    using: bool,
    now: SystemTime,
    on_use: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let selector = format!("limit-resets-{key}");
    let button_selector = format!("use-limit-reset-{key}");
    h_flex()
        .debug_selector(move || selector)
        .gap_2()
        .child(
            Icon::new(IconName::RotateCcw)
                .size(IconSize::Small)
                .color(Color::Muted),
        )
        // Wraps rather than pushing the button out of a narrow popover.
        .child(
            div().flex_1().min_w_0().child(
                Label::new(limit_resets_summary(resets, now))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            ),
        )
        .child(
            div()
                .flex_none()
                .debug_selector(move || button_selector)
                .child(
                    Button::new(
                        SharedString::from(format!("use-limit-reset-{key}")),
                        if using { "Using Reset…" } else { "Use Reset" },
                    )
                    .style(ButtonStyle::Outlined)
                    .label_size(LabelSize::Small)
                    .disabled(using)
                    .on_click(on_use),
                ),
        )
        .into_any_element()
}

/// decisions.md §10's line under an account's limits: what's left of its extra usage, and
/// Manage, which opens the vendor's page for it. agentZ never turns paid usage on itself.
pub(crate) fn render_extra_usage(
    key: &str,
    extra_usage: &ExtraUsage,
    manage_page: Option<String>,
) -> AnyElement {
    let selector = format!("extra-usage-{key}");
    let button_selector = format!("extra-usage-manage-{key}");
    let summary_selector = format!("extra-usage-summary-{key}");
    h_flex()
        .debug_selector(move || selector)
        .gap_2()
        .child(
            Icon::new(IconName::Coins)
                .size(IconSize::Small)
                .color(Color::Muted),
        )
        .child(
            Label::new(extra_usage.label.clone())
                .size(LabelSize::Small)
                .color(Color::Muted),
        )
        .child(
            div().flex_1().min_w_0().child(
                h_flex().child(
                    div()
                        .id(SharedString::from(format!("extra-usage-summary-{key}")))
                        .debug_selector(move || summary_selector)
                        .min_w_0()
                        .child(
                            Label::new(extra_usage.summary.clone())
                                .size(LabelSize::Small)
                                .truncate(),
                        )
                        .when_some(extra_usage.note.clone(), |summary, note| {
                            summary.tooltip(Tooltip::text(note))
                        }),
                ),
            ),
        )
        .children(manage_page.map(|url| {
            div()
                .flex_none()
                .debug_selector(move || button_selector)
                .child(
                    Button::new(
                        SharedString::from(format!("extra-usage-manage-{key}")),
                        "Manage",
                    )
                    .label_size(LabelSize::Small)
                    .color(Color::Accent)
                    .end_icon(
                        Icon::new(IconName::ArrowUpRight)
                            .size(IconSize::XSmall)
                            .color(Color::Accent),
                    )
                    .on_click(move |_, _, cx| cx.open_url(&url)),
                )
        }))
        .into_any_element()
}

/// `1 limit reset available · expires in 27d 23h`.
pub(crate) fn limit_resets_summary(resets: LimitResets, now: SystemTime) -> String {
    let count = if resets.available == 1 {
        "1 limit reset available".to_string()
    } else {
        format!("{} limit resets available", resets.available)
    };
    let expires_in = resets
        .next_expires_at
        .and_then(|expires_at| expires_at.duration_since(now).ok())
        .filter(|remaining| !remaining.is_zero())
        .map(format_span);
    match expires_in {
        Some(expires_in) if resets.available == 1 => format!("{count} · expires in {expires_in}"),
        Some(expires_in) => format!("{count} · the next expires in {expires_in}"),
        None => count,
    }
}

/// The list of accounts' bar: `meter`'s, with a little room around it to hover its tooltip.
fn render_bar(
    key: &str,
    index: usize,
    window: &LimitWindow,
    now: SystemTime,
    height: Pixels,
    cx: &App,
) -> AnyElement {
    h_flex()
        .id(SharedString::from(format!("limit-{key}-hover-{index}")))
        .w_full()
        .h(height * 2.)
        .child(render_limit_bar(key, index, window, now, height, cx))
        .tooltip(limit_tooltip(window, now))
        .into_any_element()
}

/// A meter's exact figures, its pace and its reset's time, and what the mark on its bar is
/// while it has one.
pub(crate) fn limit_tooltip(
    window: &LimitWindow,
    now: SystemTime,
) -> impl Fn(&mut Window, &mut App) -> AnyView + use<> {
    let resetting = is_resetting(window, now);
    let summary = if resetting {
        "Resetting".to_string()
    } else {
        let left = window.left_percent();
        match window.time_left(now) {
            Some(share) => format!(
                "{left}% left · {}% of the window left",
                (share * 100.).round() as u8
            ),
            None => format!("{left}% left"),
        }
    };
    let projection = pace(window, now).map(|pace| match pace_note(pace) {
        Some(note) => format!("{note} · {}", pace_projection(pace)),
        None => pace_projection(pace),
    });
    let has_mark = meter::tick(window, now).is_some();
    let resets = window.resets_at.map(|resets_at| {
        let mut text = format!("Resets {}", format_moment(resets_at, now));
        if let Some(resets_in) = format_resets_in(window, now).filter(|_| !resetting) {
            text.push_str(&format!(" · {resets_in}"));
        }
        text
    });
    let notes: Vec<SharedString> = projection
        .into_iter()
        .chain(has_mark.then(|| "The line is where even spending would be.".to_string()))
        .chain(resets)
        .map(SharedString::from)
        .collect();
    let summary = SharedString::from(summary);
    Tooltip::element(move |_, _| {
        v_flex()
            .gap_0p5()
            .child(Label::new(summary.clone()).size(LabelSize::Small))
            .children(
                notes
                    .iter()
                    .cloned()
                    .map(|note| Label::new(note).size(LabelSize::Small).color(Color::Muted)),
            )
            .into_any_element()
    })
}

/// The window the gauge and the pickers show, as the setting says. "5-hour" is the shortest
/// window, whatever its length, but a window that's used up stops the account until it resets,
/// so it shows in its place, however much the shortest has left. Without any window's length,
/// the shortest can't be told, and the tightest shows.
pub(crate) fn shown_window(
    windows: &[LimitWindow],
    which: UsageWindow,
    now: SystemTime,
) -> Option<&LimitWindow> {
    match which {
        UsageWindow::Tightest => tightest(windows, now),
        UsageWindow::Session => used_up_window(windows, now)
            .or_else(|| {
                windows
                    .iter()
                    .filter(|window| !is_resetting(window, now))
                    .filter(|window| window.length.is_some_and(|length| !length.is_zero()))
                    .min_by_key(|window| window.length)
            })
            .or_else(|| tightest(windows, now)),
    }
}

/// `resets in 2h 13m`, `resets in under 1m`, then `resetting` until the next read, or `None`
/// when the window has no reset.
pub(crate) fn format_resets_in(window: &LimitWindow, now: SystemTime) -> Option<String> {
    let resets_at = window.resets_at?;
    Some(match resets_at.duration_since(now) {
        Ok(remaining) if !remaining.is_zero() => {
            format!("resets in {}", format_span(remaining))
        }
        _ => "resetting".to_string(),
    })
}

/// t3code's countdown in a table's cell: `↻ 2h 13m`, `↻ under 1m`. Past the reset the cell
/// says it's resetting instead.
pub(crate) fn format_short_resets_in(window: &LimitWindow, now: SystemTime) -> Option<String> {
    reset_lane(window, now).map(|lane| format!("↻ {lane}"))
}

/// When a limit resets, in a sentence: "at 16:10" today, else its day before it, "Mon 16:10".
pub(crate) fn reset_phrase(at: SystemTime, now: SystemTime) -> String {
    let moment = format_moment(at, now);
    if moment.contains(' ') {
        moment
    } else {
        format!("at {moment}")
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn pooled_windows_are_flattened_with_their_pool_in_the_label() {
        let window = |label: &str| LimitWindow {
            label: label.into(),
            used_percent: 0.,
            resets_at: None,
            length: None,
        };
        let status = AccountStatus {
            windows: vec![window("5-hour"), window("Weekly")],
            pool: Some("Gemini Models".into()),
            other_pools: vec![agentz_protocol::accounts::LimitPool {
                label: "Claude and GPT models".into(),
                windows: vec![window("5-hour")],
            }],
            ..AccountStatus::default()
        };
        let labels: Vec<String> = windows_with_pool_labels(&status)
            .into_iter()
            .map(|window| window.label)
            .collect();
        assert_eq!(
            labels,
            [
                "5-hour · Gemini Models".to_string(),
                "Weekly · Gemini Models".to_string(),
                "5-hour · Claude and GPT models".to_string(),
            ]
        );
    }

    #[test]
    fn a_window_counts_down_to_its_reset() {
        let minutes = |minutes: u64| Duration::from_secs(minutes * 60);
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let window = LimitWindow {
            label: "5-hour".into(),
            used_percent: 38.,
            resets_at: Some(now + minutes(130)),
            length: None,
        };
        assert_eq!(
            format_resets_in(&window, now).as_deref(),
            Some("resets in 2h 10m")
        );
        assert_eq!(
            format_short_resets_in(&window, now).as_deref(),
            Some("↻ 2h 10m")
        );
        // Under a minute it never says 0m, and past the reset it doesn't count down.
        let almost = now + minutes(130) - Duration::from_secs(30);
        assert_eq!(
            format_resets_in(&window, almost).as_deref(),
            Some("resets in under 1m")
        );
        assert_eq!(
            format_short_resets_in(&window, almost).as_deref(),
            Some("↻ under 1m")
        );
        assert!(!is_resetting(&window, almost));
        let past = now + minutes(200);
        assert_eq!(
            format_resets_in(&window, past).as_deref(),
            Some("resetting")
        );
        assert_eq!(format_short_resets_in(&window, past), None);
        assert!(is_resetting(&window, past));
        let without_reset = LimitWindow {
            resets_at: None,
            ..window
        };
        assert_eq!(format_resets_in(&without_reset, now), None);
    }

    #[test]
    fn the_session_window_shows_unless_a_longer_one_is_used_up() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let hours = |hours: u64| Duration::from_secs(hours * 3600);
        let window = |label: &str, used_percent: f64, length: Option<Duration>| LimitWindow {
            label: label.into(),
            used_percent,
            resets_at: length.map(|length| now + length / 2),
            length,
        };
        let shown = |windows: &[LimitWindow], which| {
            shown_window(windows, which, now).map(|window| window.label.clone())
        };
        let weekly_first = |session: f64, weekly: f64| {
            vec![
                window("Weekly", weekly, Some(hours(24 * 7))),
                window("5-hour", session, Some(hours(5))),
            ]
        };

        // The session shows whatever order the windows come in, though the weekly has less left.
        let windows = weekly_first(10., 80.);
        assert_eq!(
            shown(&windows, UsageWindow::Session).as_deref(),
            Some("5-hour")
        );
        assert_eq!(
            shown(&windows, UsageWindow::Tightest).as_deref(),
            Some("Weekly")
        );

        // A weekly window at 0 stops everything, so it shows with the session nearly full.
        let windows = weekly_first(10., 100.);
        assert_eq!(
            shown(&windows, UsageWindow::Session).as_deref(),
            Some("Weekly")
        );
        // The session at 0 shows itself.
        let windows = weekly_first(100., 50.);
        assert_eq!(
            shown(&windows, UsageWindow::Session).as_deref(),
            Some("5-hour")
        );
        // Both at 0: the one that resets last.
        let windows = weekly_first(100., 100.);
        assert_eq!(
            shown(&windows, UsageWindow::Session).as_deref(),
            Some("Weekly")
        );

        // A used-up weekly whose reset has passed is out of date, and the session shows.
        let mut windows = weekly_first(10., 100.);
        windows[0].resets_at = Some(now - Duration::from_secs(60));
        assert_eq!(
            shown(&windows, UsageWindow::Session).as_deref(),
            Some("5-hour")
        );

        // Without lengths the session can't be told, so the tightest shows.
        let windows = vec![window("A", 20., None), window("B", 60., None)];
        assert_eq!(shown(&windows, UsageWindow::Session).as_deref(), Some("B"));
        assert_eq!(shown(&[], UsageWindow::Session), None);
    }

    /// OpenUsage's pace: the use so far, projected to the reset at the same rate.
    #[test]
    fn pace_projects_the_rate_to_the_reset() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let hours = |hours: u64| Duration::from_secs(hours * 3600);
        // A 10-hour window with `elapsed` hours gone.
        let window = |used_percent: f64, elapsed: u64| LimitWindow {
            label: "5-hour".into(),
            used_percent,
            resets_at: Some(now + hours(10 - elapsed)),
            length: Some(hours(10)),
        };
        let pace_of = |used_percent, elapsed| pace(&window(used_percent, elapsed), now);

        // 40% in 5 hours lands at 80%: on course, with nothing to say.
        let on_course = pace_of(40., 5).expect("a pace");
        assert!(matches!(on_course, Pace::OnCourse { .. }));
        assert_eq!(pace_note(on_course), None);
        assert_eq!(pace_projection(on_course), "~20% left at reset");

        // 48% in 5 hours lands at 96%: close, 4% to spare.
        let close = pace_of(48., 5).expect("a pace");
        assert!(matches!(close, Pace::Close { spare: 4, .. }));
        assert_eq!(pace_note(close).as_deref(), Some("~4% spare"));
        assert_eq!(pace_projection(close), "~96% used at reset");

        // 80% in 4 hours lands at 200%, and the rest goes in an hour.
        let runs_out = pace_of(80., 4).expect("a pace");
        let Pace::RunsOut {
            runs_out_in: Some(runs_out_in),
            projected_used,
        } = runs_out
        else {
            panic!("expected it to run out, not {runs_out:?}");
        };
        assert!(runs_out_in.abs_diff(hours(1)) < Duration::from_secs(1));
        assert!((projected_used - 200.).abs() < 0.001);
        assert_eq!(pace_projection(runs_out), "~100% over the limit at reset");
        let in_nine_hours = Pace::RunsOut {
            runs_out_in: Some(hours(9) + Duration::from_secs(12 * 60)),
            projected_used: 150.,
        };
        assert_eq!(
            pace_note(in_nine_hours).as_deref(),
            Some("Runs out in 9h 12m")
        );
        let in_seconds = Pace::RunsOut {
            runs_out_in: Some(Duration::from_secs(20)),
            projected_used: 150.,
        };
        assert_eq!(
            pace_note(in_seconds).as_deref(),
            Some("Runs out in under 1m")
        );

        // Landing at the limit with under 1% spare runs out too, with no time.
        let at_the_limit = pace_of(49.8, 5).expect("a pace");
        assert!(matches!(
            at_the_limit,
            Pace::RunsOut {
                runs_out_in: None,
                ..
            }
        ));
        assert_eq!(
            pace_note(at_the_limit).as_deref(),
            Some("Runs out at reset")
        );
        assert_eq!(pace_projection(at_the_limit), "~100% used at reset");

        // No pace with nothing to go on: used up, nothing used, too early (the first 1% of the
        // window), past the reset, a warning from under 5% used, or no length.
        assert_eq!(pace_of(100., 5), None);
        assert_eq!(pace_of(0., 5), None);
        let early = LimitWindow {
            resets_at: Some(now + hours(10) - Duration::from_secs(300)),
            ..window(30., 0)
        };
        assert_eq!(pace(&early, now), None);
        assert_eq!(pace(&window(40., 5), now + hours(6)), None);
        // 4% in 20 minutes projects a run-out, but under 5% used is too little to warn on.
        let barely_used = LimitWindow {
            resets_at: Some(now + hours(10) - Duration::from_secs(20 * 60)),
            ..window(4., 0)
        };
        assert_eq!(pace(&barely_used, now), None);
        assert!(matches!(pace_of(4., 5), Some(Pace::OnCourse { .. })));
        let without_length = LimitWindow {
            length: None,
            ..window(40., 5)
        };
        assert_eq!(pace(&without_length, now), None);
    }

    #[test]
    fn limit_resets_say_how_many_and_when_the_next_expires() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let hours = |hours: u64| Duration::from_secs(hours * 3600);
        let one = LimitResets {
            available: 1,
            next_expires_at: Some(now + hours(27 * 24 + 23)),
        };
        assert_eq!(
            limit_resets_summary(one, now),
            "1 limit reset available · expires in 27d 23h"
        );
        let two = LimitResets {
            available: 2,
            next_expires_at: Some(now + hours(5)),
        };
        assert_eq!(
            limit_resets_summary(two, now),
            "2 limit resets available · the next expires in 5h 0m"
        );
        // Past its expiry, or without one, only the count.
        assert_eq!(
            limit_resets_summary(two, now + hours(6)),
            "2 limit resets available"
        );
        let never = LimitResets {
            next_expires_at: None,
            ..one
        };
        assert_eq!(limit_resets_summary(never, now), "1 limit reset available");
    }
}
