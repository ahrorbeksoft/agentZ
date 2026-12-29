//! The bar a window is drawn with everywhere (`design/december-29`, topic 7a, from
//! `design/usage-panel-2`'s topic 2 A and t3code's `UsageRow`): a track, 3 px in the thread
//! panel and the usage popover, 4 in the list of accounts and 6 in a full meter, the fill in
//! the window's tone (`model_limits::UsageTone`: green, or amber or red once it warns), and,
//! only while it's used faster than it lasts, a 1 px mark where even spending would be. While
//! its row in the panel is hovered, it draws where spending at this rate lands at the reset
//! (topic 5 D): a hatched span over what will be spent, in the same tone.

use std::time::SystemTime;

use agentz_protocol::accounts::{LimitWindow, Pace, pace};
use gpui::{App, Div, Hsla, relative};
use ui::prelude::*;

use super::is_resetting;
use super::model_limits::usage_tone;
use crate::thread_inspector::rows;
use crate::times::format_span;

/// t3code's least fill, `max(fill%, 6px)`, so a little left still shows.
pub(crate) const MIN_FILL: Pixels = px(6.);
/// The tick reaches 3 px above and below the bar (t3code's `-top-[3px] h-[9px]`).
const TICK_REACH: Pixels = px(3.);
/// The hatched span's stripes and the gaps between them.
const HATCH_STRIPE: f32 = 2.;
/// The tint under the stripes, so the span reads on a 3 px bar.
const HATCH_TINT: f32 = 0.35;

/// How a window's row draws: past its reset, used up, or with what's left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MeterState {
    /// Past its reset until the next read: the last read's figure is out of date.
    Resetting,
    /// Nothing left till it resets: the row fades, with no tick.
    UsedUp,
    Left(u8),
}

pub(crate) fn meter_state(window: &LimitWindow, now: SystemTime) -> MeterState {
    if is_resetting(window, now) {
        MeterState::Resetting
    } else if window.left_percent() == 0 {
        MeterState::UsedUp
    } else {
        MeterState::Left(window.left_percent())
    }
}

/// When a used-up window frees up, where the panel's row has its number: `3d 4h`, `under 1m`.
/// `None` without a reset, or past it.
pub(crate) fn reset_lane(window: &LimitWindow, now: SystemTime) -> Option<String> {
    let remaining = window
        .resets_at?
        .duration_since(now)
        .ok()
        .filter(|remaining| !remaining.is_zero())?;
    Some(format_span(remaining))
}

/// Where the hatched span starts, 0 to 1, and its color: from what spending at this rate
/// leaves at the reset to what's left now. `None` with no pace to go on, or nothing to spend.
fn projection(window: &LimitWindow, now: SystemTime, cx: &App) -> Option<(f32, f32, Hsla)> {
    let projected_used = match pace(window, now)? {
        Pace::OnCourse { projected_used }
        | Pace::Close { projected_used, .. }
        | Pace::RunsOut { projected_used, .. } => projected_used,
    };
    let left = f32::from(window.left_percent()) / 100.;
    let left_at_reset = ((100. - projected_used).max(0.) / 100.) as f32;
    (left_at_reset < left).then(|| (left_at_reset, left, usage_tone(window, now).hsla(cx)))
}

/// Where the mark on the window's bar stands, 0 to 1: the share of the window still to come,
/// where even spending would have left the fill. Only while it's used faster than it lasts, so
/// the fill always ends behind it (`design/december-29`, topic 7a A).
pub(crate) fn tick(window: &LimitWindow, now: SystemTime) -> Option<f32> {
    match pace(window, now) {
        Some(Pace::RunsOut { .. }) => window.time_left(now).map(|share| share as f32),
        _ => None,
    }
}

/// What a bar's parts are called in tests.
struct BarNames {
    track: String,
    fill: String,
    tick: String,
    projection: String,
}

/// The thread panel's and the popover's bar for `window`, its parts named `{id}-track`,
/// `{id}-fill`, `{id}-tick` and `{id}-projection` in tests. A window past its reset has none:
/// its row says so instead.
pub(crate) fn render_meter_bar(
    id: &str,
    window: &LimitWindow,
    now: SystemTime,
    projecting: bool,
    cx: &App,
) -> Div {
    let names = BarNames {
        track: format!("{id}-track"),
        fill: format!("{id}-fill"),
        tick: format!("{id}-tick"),
        projection: format!("{id}-projection"),
    };
    render_named_bar(names, window, now, rows::BAR_HEIGHT, projecting, cx)
}

/// The same bar as the full meter and the list of accounts draw it, thicker.
pub(crate) fn render_limit_bar(
    key: &str,
    index: usize,
    window: &LimitWindow,
    now: SystemTime,
    height: Pixels,
    cx: &App,
) -> Div {
    let names = BarNames {
        track: format!("limit-{key}-bar-{index}"),
        fill: format!("limit-{key}-fill-{index}"),
        tick: format!("limit-{key}-hairline-{index}"),
        projection: format!("limit-{key}-projection-{index}"),
    };
    render_named_bar(names, window, now, height, false, cx)
}

fn render_named_bar(
    names: BarNames,
    window: &LimitWindow,
    now: SystemTime,
    height: Pixels,
    projecting: bool,
    cx: &App,
) -> Div {
    let left = match meter_state(window, now) {
        MeterState::Left(left) => left,
        MeterState::UsedUp | MeterState::Resetting => 0,
    };
    let fill = usage_tone(window, now).hsla(cx);
    let projection = projecting.then(|| projection(window, now, cx)).flatten();
    // Spent by the reset at this rate, the fill stops where the hatching starts.
    let solid = projection.map_or(f32::from(left) / 100., |(start, _, _)| start);
    div()
        .debug_selector(move || names.track)
        .relative()
        .w_full()
        .h(height)
        .rounded_full()
        .bg(rows::bar_track(cx))
        .when(left > 0 && solid > 0., |track| {
            track.child(
                div()
                    .debug_selector(move || names.fill)
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .min_w(MIN_FILL)
                    .rounded_full()
                    .bg(fill)
                    .w(relative(solid)),
            )
        })
        .when_some(projection, |track, (start, end, color)| {
            track.child(
                div()
                    .debug_selector(move || names.projection)
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(relative(start))
                    .w(relative(end - start))
                    .rounded_full()
                    .bg(color.opacity(HATCH_TINT))
                    .child(div().size_full().rounded_full().bg(gpui::pattern_slash(
                        color,
                        HATCH_STRIPE,
                        HATCH_STRIPE,
                    ))),
            )
        })
        .when_some(tick(window, now), |track, share| {
            track.child(
                div()
                    .debug_selector(move || names.tick)
                    .absolute()
                    .top(-TICK_REACH)
                    .bottom(-TICK_REACH)
                    .left(relative(share))
                    .w(px(1.))
                    .bg(rows::bar_tick(cx)),
            )
        })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_used_up_window_fades_and_one_past_its_reset_resets() {
        let now = crate::clock::now();
        let hour = Duration::from_secs(3600);
        let mut window = LimitWindow {
            label: "Weekly".into(),
            used_percent: 100.,
            resets_at: Some(now + 15 * hour + Duration::from_secs(48 * 60 + 30)),
            length: Some(168 * hour),
        };
        assert_eq!(meter_state(&window, now), MeterState::UsedUp);
        assert_eq!(reset_lane(&window, now).as_deref(), Some("15h 48m"));
        window.resets_at = Some(now - hour);
        assert_eq!(meter_state(&window, now), MeterState::Resetting);
        assert_eq!(reset_lane(&window, now), None);
        window.used_percent = 37.;
        window.resets_at = Some(now + hour);
        assert_eq!(meter_state(&window, now), MeterState::Left(63));
    }

    /// The mark shows only while the window runs out before its reset, where the time left is,
    /// and what's left is then behind it.
    #[test]
    fn the_mark_shows_only_when_it_runs_out_first() {
        let now = crate::clock::now();
        let hour = Duration::from_secs(3600);
        // A 10-hour window with `elapsed` gone.
        let window = |used_percent: f64, elapsed: Duration| LimitWindow {
            label: "5-hour".into(),
            used_percent,
            resets_at: Some(now + 10 * hour - elapsed),
            length: Some(10 * hour),
        };
        let runs_out = window(80., 4 * hour);
        let mark = tick(&runs_out, now).expect("it runs out before its reset");
        assert!((mark - 0.6).abs() < 0.001, "the mark is at {mark}");
        assert!(f32::from(runs_out.left_percent()) / 100. < mark);
        // Landing right at the limit runs out too.
        assert!(tick(&window(49.8, 5 * hour), now).is_some());

        // On course, and close with some to spare.
        assert!(matches!(
            pace(&window(40., 5 * hour), now),
            Some(Pace::OnCourse { .. })
        ));
        assert_eq!(tick(&window(40., 5 * hour), now), None);
        assert!(matches!(
            pace(&window(48., 5 * hour), now),
            Some(Pace::Close { .. })
        ));
        assert_eq!(tick(&window(48., 5 * hour), now), None);

        // Too young for a pace to be trusted, though less is left than the time is.
        let young = window(4., Duration::from_secs(10 * 60));
        assert!(f64::from(young.left_percent()) / 100. < young.time_left(now).unwrap_or(0.));
        assert_eq!(tick(&young, now), None);
        // Used up, past its reset, and with no length to tell the time by.
        assert_eq!(tick(&window(100., 5 * hour), now), None);
        assert_eq!(tick(&runs_out, now + 7 * hour), None);
        let without_length = LimitWindow {
            length: None,
            ..runs_out
        };
        assert_eq!(tick(&without_length, now), None);
    }
}
