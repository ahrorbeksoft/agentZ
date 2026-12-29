//! The chart across the Stats page (`design/usage-stats-2` topic 6 A): an elevated soft card
//! holding taller rounded stacked bars per agent, clean round Y-axis gridlines, 4-hour X-axis
//! ticks on 24 h (and ~6 ticks on multi-day ranges), and each agent's period total right in the
//! legend.

use gpui::{AnyElement, Context, FontWeight, relative};
use ui::prelude::*;

use super::StatsView;
use super::filters::{StatsMetric, StatsRange};
use super::format::{self, Names};
use crate::settings_page::{SETTINGS_CORNER_RADIUS, render_section_title};
use crate::theme_colors::soft_card_shadow;
use crate::usage_stats::{ChartBar, MergedStats};

const CHART_HEIGHT: Pixels = px(250.);
/// The y axis' labels' column, and the period labels' row under the bars.
const AXIS_WIDTH: Pixels = px(52.);
const TICKS_HEIGHT: Pixels = px(24.);
/// The room over the highest line, for its figure.
const CHART_TOP: Pixels = px(8.);
const AXIS_FIGURE_HEIGHT: Pixels = px(16.);
/// The least height a bar's part has with a gap under it: a lower one would be gone.
const GAPPED_PART: Pixels = px(2.);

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

/// Rounds a positive peak up to a clean 3-step ceiling (e.g. `276M` -> `300M`, `$42` -> `$45`)
/// so Y-axis gridlines land on readable whole increments.
fn nice_ceiling(peak: f64) -> f64 {
    if peak <= 0. {
        return 0.;
    }
    let step = peak / 3.;
    let mag = 10f64.powf(step.log10().floor());
    let norm = step / mag;
    let nice_step = if norm <= 1. {
        1.
    } else if norm <= 1.5 {
        1.5
    } else if norm <= 2. {
        2.
    } else if norm <= 2.5 {
        2.5
    } else if norm <= 5. {
        5.
    } else {
        10.
    } * mag;
    nice_step * 3.
}

/// A gridline's figure, with cents when the gridlines aren't whole dollars apart, so all of them
/// read alike; zero renders as "0".
fn axis_label(metric: StatsMetric, value: f64, step: f64) -> String {
    if value <= 0. {
        return "0".to_string();
    }
    match metric {
        StatsMetric::Cost if (step - step.round()).abs() > 1e-6 => format!("${value:.2}"),
        StatsMetric::Cost => format!("${value:.0}"),
        StatsMetric::Tokens => format::tokens(value.round() as u64),
    }
}

/// X-axis tick indexes: every 4 hours on 24 h (`00:00, 04:00, ..., 23:00`), or ~6 evenly spaced
/// ticks across multi-day ranges. On a phone, where their labels would run into each other, half
/// as many.
fn x_tick_indexes(count: usize, range: StatsRange, is_phone: bool) -> Vec<usize> {
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![0];
    }
    if range == StatsRange::Day && count == 24 {
        return if is_phone {
            vec![0, 8, 16, 23]
        } else {
            vec![0, 4, 8, 12, 16, 20, 23]
        };
    }
    if count <= 7 && !is_phone {
        return (0..count).collect();
    }
    let steps = if is_phone { 3 } else { 5 }.min(count - 1);
    let mut indexes: Vec<usize> = (0..=steps)
        .map(|i| (i * (count - 1) + steps / 2) / steps)
        .collect();
    indexes.dedup();
    indexes
}

pub(super) fn render_chart(
    merged: &MergedStats,
    metric: StatsMetric,
    range: StatsRange,
    names: &Names,
    hovered: Option<usize>,
    is_phone: bool,
    cx: &mut Context<StatsView>,
) -> AnyElement {
    let colors = cx.theme().colors().clone();
    let bars: Vec<Vec<(usize, f64)>> = merged
        .chart
        .iter()
        .map(|bar| parts(bar, merged, metric))
        .collect();
    let raw_peak = bars
        .iter()
        .map(|parts| parts.iter().map(|(_, value)| value).sum::<f64>())
        .fold(0., f64::max);
    let ceiling = nice_ceiling(raw_peak);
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

    let grid = [0.0f32, 1. / 3., 2. / 3., 1.0].map(|fraction| {
        let top = relative(1. - fraction);
        let is_zero = fraction == 0.;
        let line_color = if is_zero {
            colors.text.opacity(0.18)
        } else {
            colors.border
        };
        // The line is at its figure's height, the lowest one at the bars' foot, and the figure
        // centered on it.
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(top)
            .h_px()
            .debug_selector(move || format!("stats-line-{fraction:.2}"))
            .child(
                h_flex()
                    .absolute()
                    .left_0()
                    .w(AXIS_WIDTH)
                    .top(-AXIS_FIGURE_HEIGHT / 2.)
                    .h(AXIS_FIGURE_HEIGHT)
                    .justify_end()
                    .child(
                        Label::new(if ceiling > 0. {
                            axis_label(metric, ceiling * fraction as f64, ceiling / 3.)
                        } else {
                            String::new()
                        })
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(AXIS_WIDTH + px(8.))
                    .right_0()
                    .h_px()
                    .bg(line_color),
            )
    });

    let count = bars.len();
    let plot_height = CHART_HEIGHT - CHART_TOP - TICKS_HEIGHT;
    let columns = bars.iter().enumerate().map(|(index, parts)| {
        let segments = parts.iter().rev().enumerate().map(|(pos, (agent, value))| {
            let is_top = pos == 0;
            let is_lowest = pos + 1 == parts.len();
            let height = if ceiling > 0. {
                (*value / ceiling) as f32
            } else {
                0.
            };
            // The parts are told apart by more than their colors: by a gap in the card's between
            // them.
            let has_gap = !is_lowest && plot_height * height >= GAPPED_PART;
            div()
                .w_full()
                .flex_none()
                .h(relative(height))
                .when(is_top, |bar| bar.rounded_t(px(3.5)))
                .when(has_gap, |bar| {
                    bar.border_b_1().border_color(colors.panel_background)
                })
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
            .when(hovered == Some(index), |bar| {
                bar.bg(colors.ghost_element_hover)
            })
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

    let ticks = x_tick_indexes(count, range, is_phone)
        .into_iter()
        .filter_map(|index| Some((index, merged.chart.get(index)?)))
        .map(|(index, bar)| {
            let label = Label::new(format::period_label(&bar.period))
                .size(LabelSize::Small)
                .color(Color::Muted);
            let place = div().absolute().bottom_0().whitespace_nowrap();
            if index + 1 == count && count > 1 {
                place.right_0().child(label)
            } else {
                place
                    .left(relative(index as f32 / count.max(1) as f32))
                    .child(label)
            }
        })
        .collect::<Vec<_>>();

    let popover = hovered
        .and_then(|index| Some((index, merged.chart.get(index)?)))
        .map(|(index, bar)| render_hover(index, count, bar, merged, metric, names, cx));

    let plot = div()
        .debug_selector(|| "stats-chart".into())
        .relative()
        .w_full()
        .h(CHART_HEIGHT)
        .pt(CHART_TOP)
        .child(
            div()
                .absolute()
                .top(CHART_TOP)
                .left_0()
                .right_0()
                .bottom(TICKS_HEIGHT)
                .children(grid),
        )
        .child(
            h_flex()
                .absolute()
                .top(CHART_TOP)
                .left(AXIS_WIDTH + px(8.))
                .right_0()
                .bottom(TICKS_HEIGHT)
                .gap(px(5.))
                .items_end()
                .children(columns)
                .children(popover),
        )
        .child(
            div()
                .absolute()
                .left(AXIS_WIDTH + px(8.))
                .right_0()
                .bottom_0()
                .h(TICKS_HEIGHT)
                .children(ticks),
        );

    let legend = h_flex()
        .debug_selector(|| "stats-legend".into())
        .gap_4()
        .flex_wrap()
        .children(looks.iter().zip(&merged.agents).map(|(look, row)| {
            let selector = format!("stats-agent-{}", row.key);
            let total = format::value_text(metric, format::value(metric, &row.figures.agentz));
            h_flex()
                .debug_selector(move || selector)
                .gap_1p5()
                .child(format::dot(look.color))
                .child(
                    Label::new(look.name.clone())
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .child(
                    Label::new(total)
                        .size(LabelSize::Small)
                        .weight(FontWeight::SEMIBOLD),
                )
        }));

    v_flex()
        .w_full()
        .p(px(16.))
        .gap(px(14.))
        .rounded(SETTINGS_CORNER_RADIUS)
        // As Settings' groups of rows.
        .bg(colors.panel_background)
        .border_1()
        .border_color(colors.border)
        .shadow(soft_card_shadow(cx))
        .child(
            h_flex()
                .gap_3()
                .flex_wrap()
                .child(render_section_title(title))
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
                .child(
                    Label::new(format::value_text(metric, value))
                        .size(LabelSize::Small)
                        .weight(FontWeight::SEMIBOLD),
                ),
        );
    }
    let fraction = index as f32 / count.max(1) as f32;
    let popover = div()
        .debug_selector(|| "stats-chart-hover".into())
        .absolute()
        .top(px(8.))
        .w(px(230.))
        .p_2p5()
        .rounded_lg()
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
                    .size(LabelSize::Small)
                    .weight(FontWeight::SEMIBOLD),
                )
                .children(lines),
        );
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
    fn the_axis_has_cents_on_every_figure_or_on_none() {
        let axis = |ceiling: f64| {
            [1., 2., 3.].map(|line| {
                let step = ceiling / 3.;
                axis_label(StatsMetric::Cost, step * line, step)
            })
        };
        assert_eq!(axis(15.), ["$5", "$10", "$15"]);
        assert_eq!(axis(4.5), ["$1.50", "$3.00", "$4.50"]);
        assert_eq!(axis(22.5), ["$7.50", "$15.00", "$22.50"]);
        assert_eq!(axis(0.9), ["$0.30", "$0.60", "$0.90"]);
        assert_eq!(axis_label(StatsMetric::Cost, 0., 5.), "0");
        assert_eq!(
            axis_label(StatsMetric::Tokens, 98_400_000., 98_400_000.),
            "98.4M"
        );
    }

    #[test]
    fn ceiling_rounds_to_clean_three_step_ticks() {
        assert_eq!(nice_ceiling(276_000_000.), 300_000_000.);
        assert_eq!(nice_ceiling(42.), 45.);
        assert_eq!(nice_ceiling(0.), 0.);
    }

    #[test]
    fn hourly_chart_has_four_hour_ticks() {
        assert_eq!(
            x_tick_indexes(24, StatsRange::Day, false),
            vec![0, 4, 8, 12, 16, 20, 23]
        );
        assert_eq!(
            x_tick_indexes(30, StatsRange::Month, true),
            vec![0, 10, 19, 29]
        );
    }
}
