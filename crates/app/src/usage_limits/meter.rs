//! The calm bar a window is drawn with in the thread panel's usage rows and the usage popover
//! (`design/usage-panel-2`, topic 2 A, as t3code's `UsageRow`): a 3 px track, the fill in the
//! rows' text color while there's room and amber or red only when it warns, and a 1 px tick
//! 9 px tall where even spending would be. While its row is hovered, it draws where spending
//! at this rate lands at the reset (topic 5 D): a hatched span over what will be spent.

use std::time::SystemTime;

use agentz_protocol::accounts::{LimitWindow, Pace, pace};
use gpui::{App, Div, Hsla, relative};
use ui::prelude::*;

use super::format_countdown;
use super::is_resetting;
use super::model_limits::{UsageTone, usage_tone};
use crate::thread_inspector::rows;

/// t3code's least fill, `max(fill%, 6px)`, so a little left still shows.
const MIN_FILL: Pixels = px(6.);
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

/// A fill's color: the rows' text while there's room, amber or red when it warns.
pub(crate) fn tone_fill(tone: UsageTone, cx: &App) -> Hsla {
    match tone {
        UsageTone::Healthy => rows::row_text(cx),
        UsageTone::Low | UsageTone::Critical => tone.hsla(cx),
    }
}

/// A value's color, as its fill's.
pub(crate) fn tone_text(tone: UsageTone, cx: &App) -> Color {
    tone.text_color(Color::Custom(rows::row_text(cx)))
}

/// OpenUsage's reset lane: `3d 4h`, `under 1m`. `None` without a reset, or past it.
pub(crate) fn reset_lane(window: &LimitWindow, now: SystemTime) -> Option<String> {
    let remaining = window
        .resets_at?
        .duration_since(now)
        .ok()
        .filter(|remaining| !remaining.is_zero())?;
    Some(format_countdown(remaining))
}

/// Where the hatched span starts, 0 to 1, and its color: from what spending at this rate
/// leaves at the reset to what's left now. `None` with no pace to go on, or nothing to spend.
fn projection(window: &LimitWindow, now: SystemTime, cx: &App) -> Option<(f32, f32, Hsla)> {
    let pace = pace(window, now)?;
    let (projected_used, color) = match pace {
        Pace::OnCourse { projected_used } => (projected_used, rows::row_text(cx)),
        Pace::Close { projected_used, .. } => (projected_used, cx.theme().status().warning),
        Pace::RunsOut { projected_used, .. } => (projected_used, cx.theme().status().error),
    };
    let left = f32::from(window.left_percent()) / 100.;
    let left_at_reset = ((100. - projected_used).max(0.) / 100.) as f32;
    (left_at_reset < left).then_some((left_at_reset, left, color))
}

/// The bar for `window`, its parts named `{id}-track`, `{id}-fill`, `{id}-tick` and
/// `{id}-projection` in tests. A window past its reset has none: its row says so instead.
pub(crate) fn render_meter_bar(
    id: &str,
    window: &LimitWindow,
    now: SystemTime,
    projecting: bool,
    cx: &App,
) -> Div {
    let state = meter_state(window, now);
    let left = match state {
        MeterState::Left(left) => left,
        MeterState::UsedUp | MeterState::Resetting => 0,
    };
    let fill = tone_fill(usage_tone(window, now), cx);
    let tick = window.time_left(now).filter(|_| left > 0);
    let projection = projecting.then(|| projection(window, now, cx)).flatten();
    // Spent by the reset at this rate, the fill stops where the hatching starts.
    let solid = projection.map_or(f32::from(left) / 100., |(start, _, _)| start);
    let (track, fill_selector, tick_selector, projection_selector) = (
        format!("{id}-track"),
        format!("{id}-fill"),
        format!("{id}-tick"),
        format!("{id}-projection"),
    );
    div()
        .debug_selector(move || track)
        .relative()
        .w_full()
        .h(rows::BAR_HEIGHT)
        .rounded_full()
        .bg(rows::bar_track(cx))
        .when(left > 0 && solid > 0., |track| {
            track.child(
                div()
                    .debug_selector(move || fill_selector)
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
                    .debug_selector(move || projection_selector)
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
        .when_some(tick, |track, share| {
            track.child(
                div()
                    .debug_selector(move || tick_selector)
                    .absolute()
                    .top(-TICK_REACH)
                    .bottom(-TICK_REACH)
                    .left(relative(share as f32))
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
}
