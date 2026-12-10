//! The chart beside the total (topic 7 B, ccusage's daily bars): a bar a day, or an hour for
//! the past 24 hours, its height the period's cost or tokens, stacked by agent in their
//! colors with each agent's External hatched above it (topic 12 A). Hovering a bar lists the
//! period's agents with their figures.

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

/// A bar's parts, bottom up: each agent, costliest first, then its External.
fn parts(bar: &ChartBar, merged: &MergedStats, metric: StatsMetric) -> Vec<(usize, bool, f64)> {
    let mut parts = Vec::new();
    for (index, row) in merged.agents.iter().enumerate() {
        let Some(split) = bar.agents.get(&row.key) else {
            continue;
        };
        parts.push((index, false, format::value(metric, &split.agentz)));
        parts.push((index, true, format::value(metric, &split.external)));
    }
    parts.retain(|(_, _, value)| *value > 0.);
    parts
}

fn axis_label(metric: StatsMetric, value: f64) -> String {
    match metric {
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
    let bars: Vec<Vec<(usize, bool, f64)>> = merged
        .chart
        .iter()
        .map(|bar| parts(bar, merged, metric))
        .collect();
    let peak = bars
        .iter()
        .map(|parts| parts.iter().map(|(_, _, value)| value).sum::<f64>())
        .fold(0., f64::max);
    let looks: Vec<_> = merged
        .agents
        .iter()
        .map(|row| names.agent(&row.key))
        .collect();
    let has_external = !merged.total.external.is_empty();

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
        let segments = parts.iter().rev().map(|(agent, external, value)| {
            let color = looks[*agent].color;
            let segment = div()
                .w_full()
                .flex_none()
                .h(relative((*value / peak) as f32));
            if *external {
                segment.bg(format::hatch(color))
            } else {
                segment.bg(color)
            }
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
        .gap_3()
        .flex_wrap()
        .children(looks.iter().map(|look| {
            h_flex().gap_1().child(format::dot(look.color)).child(
                Label::new(look.name.clone())
                    .size(LabelSize::XSmall)
                    .color(Color::Muted),
            )
        }));
    v_flex()
        .min_w_0()
        .flex_1()
        .gap_2()
        .child(
            h_flex()
                .child(Label::new(title).weight(gpui::FontWeight::MEDIUM))
                .child(div().flex_1())
                .when(has_external, |row| {
                    row.child(
                        h_flex()
                            .gap_1()
                            .child(
                                div()
                                    .w(px(12.))
                                    .h(px(8.))
                                    .rounded_sm()
                                    .bg(format::hatch(colors.text_muted)),
                            )
                            .child(
                                Label::new("External")
                                    .size(LabelSize::XSmall)
                                    .color(Color::Muted),
                            ),
                    )
                }),
        )
        .child(plot)
        .child(legend)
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
        for (external, figures) in [(false, &split.agentz), (true, &split.external)] {
            let value = format::value(metric, figures);
            if value <= 0. {
                continue;
            }
            total += value;
            let swatch = div().size(px(8.)).flex_none().rounded_sm();
            lines.push(
                h_flex()
                    .gap_1p5()
                    .child(if external {
                        swatch.bg(format::hatch(look.color))
                    } else {
                        swatch.bg(look.color)
                    })
                    .child(Label::new(look.name.clone()).size(LabelSize::Small))
                    .when(external, |line| line.child(format::external_tag(cx)))
                    .child(div().flex_1().min_w(px(12.)))
                    .child(Label::new(format::value_text(metric, value)).size(LabelSize::Small)),
            );
        }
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
