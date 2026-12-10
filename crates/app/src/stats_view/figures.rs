//! The figures at the top of the Stats page (topics 6 A, 8 A, 9 B, 12 A, t3code's
//! `UsagePage`): the big total with its sessions and "API estimate ⓘ", External's "+ $X"
//! under it, a line per agent with its External tagged under it; then Totals, External's in a
//! muted second line, and the cost or tokens by type (t3code's `UsageShareBar`), which the
//! model dialog draws too.

use gpui::{AnyElement, App, Hsla, relative};
use ui::{Tooltip, prelude::*};

use super::filters::StatsMetric;
use super::format::{self, Names};
use crate::usage_stats::{Figures, MergedStats};

/// The total and each agent's line, at the left of the chart.
pub(super) fn render_summary(
    merged: &MergedStats,
    metric: StatsMetric,
    names: &Names,
    cx: &App,
) -> AnyElement {
    let total = &merged.total;
    let unpriced = format::share(
        total.agentz.unpriced_tokens as f64,
        total.agentz.tokens.total() as f64,
    );
    let estimate_note: SharedString = if unpriced > 0. {
        format!(
            "Costs at published API prices, not your bill. Excludes {} of tokens, which have \
             no price.",
            format::percent(unpriced)
        )
        .into()
    } else {
        "Costs at published API prices, not your bill.".into()
    };
    let sessions_line = h_flex()
        .gap_1()
        .child(
            Label::new(format::sessions(total.agentz.sessions))
                .size(LabelSize::XSmall)
                .color(Color::Muted),
        )
        .when(metric == StatsMetric::Cost, |line| {
            line.child(
                Label::new("· API estimate")
                    .size(LabelSize::XSmall)
                    .color(Color::Muted),
            )
            .child(
                div()
                    .id("stats-estimate-info")
                    .child(
                        Icon::new(IconName::Info)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .tooltip(Tooltip::text(estimate_note)),
            )
        });
    let external_line = (!total.external.is_empty()).then(|| {
        h_flex()
            .debug_selector(|| "stats-total-external".into())
            .gap_1p5()
            .child(format::external_tag(cx))
            .child(
                Label::new(format!(
                    "+ {} · {}",
                    format::lead(metric, &total.external),
                    format::sessions(total.external.sessions)
                ))
                .size(LabelSize::XSmall)
                .color(Color::Muted),
            )
    });
    let agents = merged.agents.iter().map(|row| {
        let look = names.agent(&row.key);
        let figures = &row.figures.agentz;
        let whole = format::value(metric, &total.agentz);
        let mut detail = format!(
            "{} · {} of {} · {}",
            format::sessions(figures.sessions),
            format::percent(format::share(format::value(metric, figures), whole)),
            metric.label().to_lowercase(),
            format::other(metric, figures),
        );
        if metric == StatsMetric::Cost && figures.unpriced_tokens > 0 {
            detail.push_str(" · some unpriced");
        }
        let external = &row.figures.external;
        let selector = format!("stats-agent-{}", row.key);
        v_flex()
            .debug_selector(move || selector)
            .gap_0p5()
            .child(
                h_flex()
                    .gap_2()
                    .child(format::dot(look.color))
                    .child(look.icon.size(IconSize::Small))
                    .child(Label::new(look.name.clone()).truncate())
                    .child(div().flex_1())
                    .child(
                        Label::new(format::lead(metric, figures)).weight(gpui::FontWeight::MEDIUM),
                    ),
            )
            .child(
                div().pl(px(38.)).child(
                    Label::new(detail)
                        .size(LabelSize::XSmall)
                        .color(Color::Placeholder)
                        .truncate(),
                ),
            )
            .when(!external.is_empty(), |line| {
                let selector = format!("stats-agent-{}-external", row.key);
                line.child(
                    h_flex()
                        .debug_selector(move || selector)
                        .pl(px(38.))
                        .gap_1p5()
                        .child(
                            div()
                                .w(px(10.))
                                .h(px(7.))
                                .rounded_sm()
                                .bg(format::hatch(look.color)),
                        )
                        .child(format::external_tag(cx))
                        .child(
                            Label::new(format::sessions(external.sessions))
                                .size(LabelSize::XSmall)
                                .color(Color::Placeholder),
                        )
                        .child(div().flex_1())
                        .child(
                            Label::new(format!("+ {}", format::lead(metric, external)))
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        ),
                )
            })
    });
    v_flex()
        .w(px(270.))
        .flex_none()
        .child(
            div()
                .debug_selector(|| "stats-total".into())
                .text_size(px(34.))
                .line_height(px(38.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(cx.theme().colors().text)
                .child(format::lead(metric, &total.agentz)),
        )
        .child(div().mt_1().child(sessions_line))
        .children(external_line.map(|line| div().mt_0p5().child(line)))
        .child(v_flex().mt_4().gap_3().children(agents))
        .into_any_element()
}

/// A figure: its label over its value (the mock's `usFigure`).
pub(super) fn render_figure(label: &str, value: String, size: Pixels, cx: &App) -> AnyElement {
    v_flex()
        .child(
            Label::new(label.to_string())
                .size(LabelSize::XSmall)
                .color(Color::Muted),
        )
        .child(
            div()
                .text_size(size)
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(cx.theme().colors().text)
                .child(value),
        )
        .into_any_element()
}

/// Totals (topic 9 B): t3code's, with the cache hit rate among them; agentZ's, and
/// External's in a muted line under them (topic 12 A).
pub(super) fn render_totals(merged: &MergedStats, cx: &App) -> AnyElement {
    let figures = &merged.total.agentz;
    let hit = |figures: &Figures| {
        figures
            .cache_hit_rate()
            .map_or("—".to_string(), format::percent)
    };
    let items = [
        ("Processed tokens", format::tokens(figures.tokens.total())),
        ("Cached input", format::tokens(figures.tokens.cache_read)),
        ("Uncached input", format::tokens(figures.tokens.input)),
        ("Output", format::tokens(figures.tokens.output)),
        ("Cache hit rate", hit(figures)),
        ("Cache savings", format::money(figures.cache_savings_usd)),
    ];
    let external = &merged.total.external;
    let external_line = (!external.is_empty()).then(|| {
        h_flex()
            .debug_selector(|| "stats-totals-external".into())
            .gap_1p5()
            .child(format::external_tag(cx))
            .child(
                Label::new(format!(
                    "{} processed · {} cached input · {} uncached · {} output · {} cache hit · \
                     {} savings",
                    format::tokens(external.tokens.total()),
                    format::tokens(external.tokens.cache_read),
                    format::tokens(external.tokens.input),
                    format::tokens(external.tokens.output),
                    hit(external),
                    format::money(external.cache_savings_usd),
                ))
                .size(LabelSize::XSmall)
                .color(Color::Placeholder),
            )
    });
    v_flex()
        .debug_selector(|| "stats-totals".into())
        .gap_2()
        .child(Label::new("Totals").weight(gpui::FontWeight::MEDIUM))
        .child(
            h_flex().gap(px(28.)).flex_wrap().children(
                items
                    .into_iter()
                    .map(|(label, value)| render_figure(label, value, px(16.), cx)),
            ),
        )
        .children(external_line)
        .into_any_element()
}

/// A share bar's part: its name, value, the text after its name, and its shade.
pub(super) struct Segment {
    pub name: &'static str,
    pub value: f64,
    pub text: String,
    pub shade: f32,
}

/// t3code's type segments, shaded in the text's color as its `TYPE_COLORS`.
pub(super) fn type_segments(metric: StatsMetric, figures: &Figures) -> Vec<Segment> {
    let segment = |name, value: f64, shade| Segment {
        name,
        value,
        text: format::value_text(metric, value),
        shade,
    };
    match metric {
        StatsMetric::Cost => {
            let cost = &figures.cost_by_type;
            let other = figures.cost_usd - cost.total();
            vec![
                segment("Input", cost.input, 0.6),
                segment("Cache read", cost.cache_read, 0.3),
                segment("Cache write", cost.cache_write, 0.72),
                segment("Output", cost.output, 1.),
                // The part of a cost an agent reported only as a total.
                segment("Other", if other >= 0.005 { other } else { 0. }, 0.44),
            ]
        }
        StatsMetric::Tokens => {
            let tokens = &figures.tokens;
            vec![
                segment("Input", tokens.input as f64, 0.6),
                segment("Cache read", tokens.cache_read as f64, 0.3),
                segment("Cache write", tokens.cache_write as f64, 0.72),
                segment("Output", tokens.output as f64, 1.),
            ]
        }
    }
}

/// t3code's `UsageShareBar`: a label, a bar split by kind, and each kind's figure under it.
pub(super) fn render_share(label: &str, segments: Vec<Segment>, cx: &App) -> AnyElement {
    let text: Hsla = cx.theme().colors().text;
    let segments: Vec<Segment> = segments
        .into_iter()
        .filter(|segment| segment.value > 0.)
        .collect();
    let total: f64 = segments.iter().map(|segment| segment.value).sum();
    v_flex()
        .gap_1p5()
        .child(
            Label::new(label.to_string())
                .size(LabelSize::XSmall)
                .color(Color::Muted),
        )
        .child(
            h_flex()
                .h(px(8.))
                .w_full()
                .gap(px(2.))
                .rounded_sm()
                .overflow_hidden()
                .bg(cx.theme().colors().element_background)
                .children(segments.iter().map(|segment| {
                    div()
                        .h_full()
                        .w(relative((segment.value / total) as f32))
                        .bg(text.opacity(segment.shade))
                })),
        )
        .child(
            h_flex()
                .gap_3()
                .flex_wrap()
                .children(segments.iter().map(|segment| {
                    h_flex()
                        .gap_1()
                        .child(
                            div()
                                .size(px(7.))
                                .rounded_full()
                                .bg(text.opacity(segment.shade)),
                        )
                        .child(
                            Label::new(segment.name)
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        )
                        .child(Label::new(segment.text.clone()).size(LabelSize::XSmall))
                })),
        )
        .into_any_element()
}
