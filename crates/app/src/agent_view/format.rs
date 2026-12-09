//! Small text formats shared across the view: durations, times of day, token counts and diff
//! stats.

use std::time::{Duration, SystemTime};

use gpui::App;
use ui::prelude::*;

use crate::theme_colors;

/// Like Zed: `950`, `1.2k`, `45k`, `1.5M`.
pub(crate) fn humanize_token_count(count: u64) -> String {
    match count {
        0..=999 => count.to_string(),
        1_000..=9_999 => {
            let thousands = count / 1_000;
            let hundreds = (count % 1_000 + 50) / 100;
            match hundreds {
                0 => format!("{thousands}k"),
                10 => format!("{}k", thousands + 1),
                _ => format!("{thousands}.{hundreds}k"),
            }
        }
        10_000..=999_999 => format!("{}k", (count + 500) / 1_000),
        _ => {
            let millions = count / 1_000_000;
            let hundred_thousands = (count % 1_000_000 + 50_000) / 100_000;
            match hundred_thousands {
                0 => format!("{millions}M"),
                10 => format!("{}M", millions + 1),
                _ => format!("{millions}.{hundred_thousands}M"),
            }
        }
    }
}

/// The dot in a toolbar button's corner that says something is behind it.
pub(super) fn indicator_dot(cx: &App) -> Div {
    div()
        .absolute()
        .top(px(3.))
        .right(px(3.))
        .size_1p5()
        .rounded_full()
        .bg(Color::Accent.color(cx))
}

/// t3code's durations: "45s", "1m 12s", "1h 3m".
/// A finished turn's length, as t3code words it: milliseconds under a second,
/// tenths under ten seconds, then whole units ("1h 3m", "2m 5s").
pub(super) fn format_duration(duration: Duration) -> String {
    let milliseconds = duration.as_millis();
    if milliseconds < 1_000 {
        return format!("{}ms", milliseconds.max(1));
    }
    if milliseconds < 10_000 {
        let tenths = (milliseconds + 50) / 100;
        return if tenths >= 100 {
            "10s".to_string()
        } else {
            format!("{}.{}s", tenths / 10, tenths % 10)
        };
    }
    let seconds = (milliseconds + 500) / 1_000;
    if seconds < 60 {
        return format!("{seconds}s");
    }
    let mut parts = Vec::new();
    if seconds >= 3_600 {
        parts.push(format!("{}h", seconds / 3_600));
    }
    if seconds % 3_600 >= 60 {
        parts.push(format!("{}m", (seconds % 3_600) / 60));
    }
    if !seconds.is_multiple_of(60) {
        parts.push(format!("{}s", seconds % 60));
    }
    parts.join(" ")
}

/// A message's time as t3code shows it: the time today, "yesterday at" it, or the date
/// before it.
pub(super) fn day_aware_time(time: SystemTime, now: SystemTime) -> String {
    use chrono::Datelike as _;
    let time = chrono::DateTime::<chrono::Local>::from(time);
    let now = chrono::DateTime::<chrono::Local>::from(now);
    let clock = time.format("%H:%M");
    let days_ago = (now.date_naive() - time.date_naive()).num_days();
    if days_ago <= 0 {
        clock.to_string()
    } else if days_ago == 1 {
        format!("yesterday at {clock}")
    } else if time.year() == now.year() {
        format!("{} {clock}", time.format("%-m/%-d"))
    } else {
        format!("{} {clock}", time.format("%-m/%-d/%Y"))
    }
}

/// The running timer counts whole seconds, so it doesn't flicker through tenths.
/// How a background task's kind reads: Claude Agent's "shell" as "Shell".
pub(crate) fn format_elapsed(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds < 60 {
        format!("{seconds}s")
    } else {
        format_duration(Duration::from_secs(seconds))
    }
}

pub(crate) fn diff_stat(added: usize, removed: usize) -> impl IntoElement {
    DiffStat { added, removed }
}

/// Lines added in green and removed in red, a count of zero muted, as t3code's (#25251).
#[derive(IntoElement)]
pub(crate) struct DiffStat {
    added: usize,
    removed: usize,
}

impl RenderOnce for DiffStat {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = theme_colors::diff_colors(cx);
        let added = theme_colors::diff_count_color(self.added, colors.added, cx);
        let removed = theme_colors::diff_count_color(self.removed, colors.deleted, cx);
        h_flex()
            .gap_1()
            .child(
                Label::new(format!("+{}", self.added))
                    .size(LabelSize::Small)
                    .color(Color::Custom(added)),
            )
            .child(
                Label::new(format!("−{}", self.removed))
                    .size(LabelSize::Small)
                    .color(Color::Custom(removed)),
            )
    }
}

/// Text for a one-line row: every run of whitespace, newlines included, as one space, as t3code's
/// `truncate`d rows show a multi-line command. GPUI starts a new line at each newline even in
/// truncated text.
pub(super) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
