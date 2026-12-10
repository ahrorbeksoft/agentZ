//! The figures at the top of the Stats page (`design/composer-subthreads` topic 14 A, t3code's
//! figures as tiles): a row of tiles, Cost with "API estimate ⓘ", Tokens, Sessions, Cache
//! hit and Cache savings; and the cost or tokens by type (t3code's `UsageShareBar`), which
//! the model dialog draws too.

use gpui::{AnyElement, App, Hsla, relative};
use ui::{Tooltip, prelude::*};

use super::filters::StatsMetric;
use super::format;
use crate::usage_stats::Figures;

/// A tile's narrowest, before the row wraps.
const TILE_MIN_WIDTH: Pixels = px(150.);

/// The tiles, of every figure shown (with work outside agentZ when it's included).
pub(super) fn render_tiles(figures: &Figures, cx: &App) -> AnyElement {
    let unpriced = format::share(
        figures.unpriced_tokens as f64,
        figures.tokens.total() as f64,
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
    let estimate = h_flex()
        .gap_1()
        .child(
            Label::new("API estimate")
                .size(LabelSize::XSmall)
                .color(Color::Placeholder),
        )
        .child(
            div()
                .id("stats-estimate-info")
                .child(
                    Icon::new(IconName::Info)
                        .size(IconSize::XSmall)
                        .color(Color::Placeholder),
                )
                .tooltip(Tooltip::text(estimate_note)),
        )
        .into_any_element();
    let hit = figures
        .cache_hit_rate()
        .map_or("—".to_string(), format::percent);
    let tiles = [
        (
            "stats-total",
            "Cost",
            format::money(figures.cost_usd),
            Some(estimate),
        ),
        (
            "stats-tokens",
            "Tokens",
            format::tokens(figures.tokens.total()),
            None,
        ),
        (
            "stats-sessions",
            "Sessions",
            format::grouped(figures.sessions),
            None,
        ),
        ("stats-cache-hit", "Cache hit", hit, None),
        (
            "stats-cache-savings",
            "Cache savings",
            format::money(figures.cache_savings_usd),
            None,
        ),
    ];
    let colors = cx.theme().colors();
    h_flex()
        .debug_selector(|| "stats-tiles".into())
        .flex_wrap()
        .items_stretch()
        .gap_3()
        .children(tiles.into_iter().map(|(selector, label, value, under)| {
            v_flex()
                .debug_selector(move || selector.to_string())
                .flex_1()
                .min_w(TILE_MIN_WIDTH)
                .px_3()
                .py_2p5()
                .rounded_lg()
                .border_1()
                .border_color(colors.border)
                .child(render_figure(label, value, px(20.), cx))
                .children(under)
        }))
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
