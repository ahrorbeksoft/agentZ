//! The chart across the Stats page (`design/usage-stats` topic 7 B, ccusage's daily bars;
//! `design/composer-subthreads` topic 14 A): a bar a day, or an hour for the past 24 hours,
//! its height the period's cost or tokens, stacked by agent in their colors, the agents its
//! legend beside its title. Hovering a bar lists the period's agents with their figures.

use gpui::{AnyElement, Context, relative};
use ui::prelude::*;

use super::StatsView;
use super::filters::{StatsMetric, StatsRange};
use super::format::{self, Names};
use crate::usage_stats::{ChartBar, MergedStats};

const CHART_HEIGHT: Pixels = px(210.);
/// The y axis' labels' column, and the period labels' row under the bars.
const AXIS_WIDTH: Pixels = px(40.);
const TICKS_HEIGHT: Pixels = px(20.);

/// A bar's parts, bottom up: each agent, costliest first.
fn parts(bar: &ChartBar, merged: &MergedStats, metric: StatsMetric) -> Vec<(usize, f64)> {
    let mut parts = Vec::new();
    for (index, row) in merged.agents.iter().enumerate() {
        let Some(split) = bar.agents.get(&row.key) else {
            continue;
        };
        parts.push((index, format::value(metric, &split.agentz)));
    }
    parts.retain(|(_, value)| *value > 0.);
    parts
}

/// A gridline's figure. Under $10 it keeps its cents: whole dollars put "$2" on the line at
/// $2.48, half of a $4.96 day, and "$0" on lines over a day of cents.
fn axis_label(metric: StatsMetric, value: f64) -> String {
    match metric {
        StatsMetric::Cost if value < 10. => format!("${value:.2}"),
        StatsMetric::Cost => format!("${value:.0}"),
        StatsMetric::Tokens => format::tokens(value.round() as u64),
    }
}

pub(super) fn render_chart(
    merged: &MergedStats,
    metric: StatsMetric,
    range: StatsRange,
    names: &Names,
    hovered: Option<usize>,
    cx: &mut Context<StatsView>,
) -> AnyElement {
    let colors = cx.theme().colors().clone();
    let bars: Vec<Vec<(usize, f64)>> = merged
        .chart
        .iter()
        .map(|bar| parts(bar, merged, metric))
        .collect();
    let peak = bars
        .iter()
        .map(|parts| parts.iter().map(|(_, value)| value).sum::<f64>())
        .fold(0., f64::max);
    let looks: Vec<_> = merged
        .agents
        .iter()
        .map(|row| names.agent(&row.key))
        .collect();

    let title = match (range, metric) {
        (StatsRange::Day, StatsMetric::Cost) => "Hourly cost",
        (StatsRange::Day, StatsMetric::Tokens) => "Hourly tokens",
        (_, StatsMetric::Cost) => "Daily cost",
        (_, StatsMetric::Tokens) => "Daily tokens",
    };
    let grid = [0.5f32, 1.].map(|fraction| {
        let top = relative(1. - fraction);
        div().absolute().left_0().right_0().top(top).child(
            h_flex()
                .gap_1()
                .child(
                    div().w(AXIS_WIDTH).flex_none().mt(px(-8.)).child(
                        Label::new(if peak > 0. {
                            axis_label(metric, peak * fraction as f64)
                        } else {
                            String::new()
                        })
                        .size(LabelSize::XSmall)
                        .color(Color::Placeholder),
                    ),
                )
                .child(div().flex_1().h_px().bg(colors.border.opacity(0.5))),
        )
    });
    let count = bars.len();
    let columns = bars.iter().enumerate().map(|(index, parts)| {
        let segments = parts.iter().rev().map(|(agent, value)| {
            div()
                .w_full()
                .flex_none()
                .h(relative((*value / peak) as f32))
                .bg(looks[*agent].color)
        });
        div()
            .id(("stats-bar", index))
            .debug_selector(move || format!("stats-bar-{index}"))
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .justify_end()
            .when(hovered == Some(index), |bar| bar.bg(colors.element_hover))
            .on_hover(cx.listener(move |view, hovering: &bool, _, cx| {
                let hovered = &mut view.body.hovered_bar;
                if *hovering {
                    *hovered = Some(index);
                } else if *hovered == Some(index) {
                    *hovered = None;
                }
                cx.notify();
            }))
            .children(segments)
    });
    let ticks = {
        let mut indexes = vec![0, count / 2, count.saturating_sub(1)];
        indexes.dedup();
        indexes
            .into_iter()
            .filter_map(|index| Some((index, merged.chart.get(index)?)))
            .map(|(index, bar)| {
                let label = Label::new(format::period_label(&bar.period))
                    .size(LabelSize::XSmall)
                    .color(Color::Placeholder);
                let place = div().absolute().bottom_0().whitespace_nowrap();
                if index + 1 == count && count > 1 {
                    place.right_0().child(label)
                } else {
                    place
                        .left(relative(index as f32 / count.max(1) as f32))
                        .child(label)
                }
            })
            .collect::<Vec<_>>()
    };
    let popover = hovered
        .and_then(|index| Some((index, merged.chart.get(index)?)))
        .map(|(index, bar)| render_hover(index, count, bar, merged, metric, names, cx));

    let plot = div()
        .debug_selector(|| "stats-chart".into())
        .relative()
        .w_full()
        .h(CHART_HEIGHT)
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom(TICKS_HEIGHT)
                .children(grid),
        )
        .child(
            h_flex()
                .absolute()
                .top_0()
                .left(AXIS_WIDTH + px(4.))
                .right_0()
                .bottom(TICKS_HEIGHT)
                .gap(px(3.))
                .items_end()
                .children(columns)
                .children(popover),
        )
        .child(
            div()
                .absolute()
                .left(AXIS_WIDTH + px(4.))
                .right_0()
                .bottom_0()
                .h(TICKS_HEIGHT)
                .children(ticks),
        );
    let legend = h_flex()
        .debug_selector(|| "stats-legend".into())
        .gap_3()
        .flex_wrap()
        .children(looks.iter().zip(&merged.agents).map(|(look, row)| {
            let selector = format!("stats-agent-{}", row.key);
            h_flex()
                .debug_selector(move || selector)
                .gap_1()
                .child(format::dot(look.color))
                .child(
                    Label::new(look.name.clone())
                        .size(LabelSize::XSmall)
                        .color(Color::Muted),
                )
        }));
    v_flex()
        .w_full()
        .gap_2()
        .child(
            h_flex()
                .gap_3()
                .child(Label::new(title).weight(gpui::FontWeight::MEDIUM))
                .child(div().flex_1())
                .child(legend),
        )
        .child(plot)
        .into_any_element()
}

/// The hovered period's agents with their figures, beside its bar.
fn render_hover(
    index: usize,
    count: usize,
    bar: &ChartBar,
    merged: &MergedStats,
    metric: StatsMetric,
    names: &Names,
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let mut total = 0.;
    let mut lines = Vec::new();
    for row in &merged.agents {
        let Some(split) = bar.agents.get(&row.key) else {
            continue;
        };
        let look = names.agent(&row.key);
        let value = format::value(metric, &split.agentz);
        if value <= 0. {
            continue;
        }
        total += value;
        lines.push(
            h_flex()
                .gap_1p5()
                .child(div().size(px(8.)).flex_none().rounded_sm().bg(look.color))
                .child(Label::new(look.name).size(LabelSize::Small))
                .child(div().flex_1().min_w(px(12.)))
                .child(Label::new(format::value_text(metric, value)).size(LabelSize::Small)),
        );
    }
    let fraction = index as f32 / count.max(1) as f32;
    let popover = div()
        .debug_selector(|| "stats-chart-hover".into())
        .absolute()
        .top(px(8.))
        .w(px(220.))
        .p_2()
        .rounded_md()
        .border_1()
        .border_color(colors.border)
        .bg(colors.elevated_surface_background)
        .shadow_md()
        .child(
            v_flex()
                .gap_1()
                .child(
                    Label::new(format!(
                        "{} · {}",
                        format::period_label(&bar.period),
                        format::value_text(metric, total)
                    ))
                    .size(LabelSize::Small),
                )
                .children(lines),
        );
    // Beside the bar, on the side with room.
    if fraction < 0.5 {
        popover
            .left(relative((index + 1) as f32 / count.max(1) as f32))
            .ml_1()
    } else {
        popover.right(relative(1. - fraction)).mr_1()
    }
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_costs_keep_their_cents_on_the_axis() {
        assert_eq!(axis_label(StatsMetric::Cost, 2.48), "$2.48");
        assert_eq!(axis_label(StatsMetric::Cost, 0.3), "$0.30");
        assert_eq!(axis_label(StatsMetric::Cost, 42.6), "$43");
        assert_eq!(axis_label(StatsMetric::Tokens, 98_400_000.), "98.4M");
    }
}
