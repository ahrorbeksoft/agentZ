//! The full meter (`design/december-29`, topic 7a, from `design/usage-stats-2` topic 3 A and
//! `design/usage-3` topics 1 A and 2 B): a window as a recessed card with its name, what's left,
//! a 6 px bar, its pace and when it resets. Usage's rows, the account's dialog and the account
//! just added lay their windows out as these cards.

use std::time::SystemTime;

use agentz_protocol::accounts::LimitWindow;
use gpui::{AnyElement, App, Div, FontWeight, relative};
use ui::prelude::*;

use super::meter::{MeterState, meter_state, render_limit_bar};
use super::model_limits::usage_tone;
use super::{format_resets_in, limit_tooltip, pace, pace_note};
use crate::controls::render_figure_text;
use crate::theme_colors::words_on_tint;

pub(crate) const METER_GAP: Pixels = px(8.);
const METER_HEIGHT: Pixels = px(6.);
/// How much of the red the "Used up" pill has behind its words.
const USED_UP_TINT: f32 = 0.16;

/// The windows side by side in cards of one width: one across, two for two or four windows, else
/// three, and fewer where they'd be narrower than `least_width`. `card` starts the cards'
/// names in tests and `key` their bars' (`{card}-window-0`, `limit-{key}-bar-0`). A card says
/// more as it's pointed at; `in_hover_row`, only its bar does, since the row around it opens a
/// card of its own.
pub(crate) fn render_full_meters(
    card: &str,
    key: &str,
    windows: &[LimitWindow],
    least_width: Pixels,
    in_hover_row: bool,
    now: SystemTime,
    cx: &App,
) -> Div {
    let columns: usize = match windows.len() {
        0 | 1 => 1,
        2 | 4 => 2,
        _ => 3,
    };
    // Each has the gap at its right and under it, which the row takes back at its edges: a gap
    // of the row's own would push the last card of a full line to the next.
    let cell = || {
        div()
            .flex()
            .flex_grow_1()
            .w(relative(1. / columns as f32))
            .min_w(least_width + METER_GAP)
            .pr(METER_GAP)
    };
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .mr(-METER_GAP)
        .mb(-METER_GAP)
        .children(windows.iter().enumerate().map(|(index, window)| {
            cell().pb(METER_GAP).child(render_full_meter(
                card,
                key,
                index,
                window,
                in_hover_row,
                now,
                cx,
            ))
        }))
        // Of no height: they hold the places a last line leaves free, so its cards are as wide
        // as those over them.
        .children((1..columns).map(|_| cell()))
}

/// The pace and the reset share a line while they fit, and the reset wraps under the pace when
/// they don't, so neither is cut off.
fn render_full_meter(
    card: &str,
    key: &str,
    index: usize,
    window: &LimitWindow,
    in_hover_row: bool,
    now: SystemTime,
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let state = meter_state(window, now);
    let tone = usage_tone(window, now);
    let number = match state {
        MeterState::Resetting => {
            render_figure_text("Resetting", HeadlineSize::XSmall, Color::Muted, cx)
        }
        MeterState::UsedUp => {
            let red = cx.theme().status().error;
            div()
                .px(px(9.))
                .py(px(2.))
                .rounded_full()
                .bg(red.opacity(USED_UP_TINT))
                .child(
                    Label::new("Used up")
                        .size(LabelSize::Small)
                        .weight(FontWeight::SEMIBOLD)
                        .color(Color::Custom(words_on_tint(red, USED_UP_TINT, cx))),
                )
        }
        MeterState::Left(left) => render_figure_text(
            format!("{left}% left"),
            HeadlineSize::XSmall,
            tone.text_color(),
            cx,
        ),
    };
    let warning = pace(window, now).and_then(pace_note);
    let pace_selector = if warning.is_some() {
        format!("limit-{key}-pace-{index}")
    } else {
        format!("{card}-status-{index}")
    };
    let pace_words = match (warning, state) {
        (Some(warning), _) => Label::new(warning)
            .weight(FontWeight::SEMIBOLD)
            .color(tone.text_color()),
        (None, MeterState::Resetting) => Label::new("Waiting for next read").color(Color::Muted),
        (None, MeterState::UsedUp) => Label::new("Empty until reset").color(Color::Muted),
        (None, MeterState::Left(_)) => Label::new("On pace").color(Color::Muted),
    };
    let selector = format!("{card}-window-{index}");
    let label_selector = format!("{selector}-label");
    let left_selector = format!("{selector}-left");
    let note_selector = format!("{selector}-note");

    v_flex()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector)
        .w_full()
        .px(px(10.))
        .py(px(8.))
        .gap(px(6.))
        .rounded(px(8.))
        .bg(colors.editor_background)
        .border_1()
        .border_color(colors.border)
        .when(!in_hover_row, |card| {
            card.tooltip(limit_tooltip(window, now))
        })
        .child(
            h_flex()
                // The pill is lower than a figure; the bars side by side line up all the same.
                .min_h(HeadlineSize::XSmall.line_height())
                .gap_2()
                .justify_between()
                .child(
                    div()
                        .debug_selector(move || label_selector)
                        .flex_1()
                        .min_w_0()
                        .child(
                            Label::new(window.label.clone())
                                .size(LabelSize::Small)
                                .weight(FontWeight::MEDIUM)
                                .color(Color::Muted),
                        ),
                )
                .child(
                    div()
                        .debug_selector(move || left_selector)
                        .flex_none()
                        .child(number),
                ),
        )
        .child(
            div()
                .id(SharedString::from(format!("{card}-bar-{index}")))
                .when(in_hover_row, |bar| bar.tooltip(limit_tooltip(window, now)))
                .child(render_limit_bar(key, index, window, now, METER_HEIGHT, cx)),
        )
        .child(
            h_flex()
                .flex_wrap()
                .gap_x_2()
                .justify_between()
                .child(
                    div()
                        .debug_selector(move || pace_selector)
                        .min_w_0()
                        .child(pace_words.size(LabelSize::Small)),
                )
                .children(format_resets_in(window, now).map(|resets| {
                    div()
                        .debug_selector(move || note_selector)
                        .flex_none()
                        .child(
                            Label::new(resets)
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        )
                })),
        )
        .into_any_element()
}
