//! The figures at the top of the Stats sheet (`design/usage-stats-2` topics 5 A, 7 A): an
//! accented Hero primary card for the active metric (`Cost` or `Tokens`) beside four elevated
//! stat cards, and the 4-color `Tokens by type` / `Cost by type` breakdown card with a 14 px
//! segmented bar and 4 stat blocks with percentages.

use gpui::{AnyElement, App, FontWeight, Hsla, relative};
use ui::{Tooltip, prelude::*};

use super::filters::StatsMetric;
use super::format;
use crate::theme_colors::{parse_hex, soft_card_bg, soft_card_shadow};
use crate::usage_stats::Figures;

/// Secondary tile's narrowest, before the row wraps.
const TILE_MIN_WIDTH: Pixels = px(140.);
const HERO_MIN_WIDTH: Pixels = px(200.);

/// Accented Hero primary card + 4 elevated stat cards (`design/usage-stats-2` topic 5 A).
pub(super) fn render_tiles(figures: &Figures, metric: StatsMetric, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let status = cx.theme().status();
    let accent = colors.text_accent;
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
    let estimate_info = div()
        .id("stats-estimate-info")
        .child(
            Icon::new(IconName::Info)
                .size(IconSize::XSmall)
                .color(Color::Muted),
        )
        .tooltip(Tooltip::text(estimate_note))
        .into_any_element();

    let cost_text = format::money(figures.cost_usd);
    let tokens_text = format::tokens(figures.tokens.total());
    let sessions_text = format::grouped(figures.sessions);
    let hit_text = figures
        .cache_hit_rate()
        .map_or("—".to_string(), format::percent);
    let savings_text = format::money(figures.cache_savings_usd);

    let (
        hero_selector,
        hero_label,
        hero_value,
        hero_sub,
        second_selector,
        second_label,
        second_value,
        second_sub,
    ) = match metric {
        StatsMetric::Cost => (
            "stats-total",
            "Estimated cost",
            cost_text,
            format!("{tokens_text} tokens · API rates"),
            "stats-tokens",
            "Tokens",
            tokens_text,
            "All models".to_string(),
        ),
        StatsMetric::Tokens => (
            "stats-tokens",
            "Tokens processed",
            tokens_text,
            format!("≈ {cost_text} API estimate"),
            "stats-total",
            "Cost (API est.)",
            cost_text,
            "Published rates".to_string(),
        ),
    };

    let hero = v_flex()
        .debug_selector(move || hero_selector.to_string())
        .flex_grow(1.5)
        .flex_shrink_0()
        .min_w(HERO_MIN_WIDTH)
        .px(px(18.))
        .py(px(16.))
        .gap_1()
        .rounded(px(14.))
        .bg(soft_card_bg(cx))
        .border_1()
        .border_color(accent.opacity(0.45))
        .shadow(soft_card_shadow(cx))
        .child(
            h_flex()
                .gap_1p5()
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(accent)
                        .child(hero_label),
                )
                .child(estimate_info),
        )
        .child(
            div()
                .text_size(px(32.))
                .line_height(px(36.))
                .font_weight(FontWeight::BOLD)
                .whitespace_nowrap()
                .text_color(colors.text)
                .child(hero_value),
        )
        .child(
            div()
                .text_size(px(12.5))
                .text_color(colors.text_muted)
                .child(hero_sub),
        );

    let secondary_tiles = [
        (
            second_selector,
            second_label,
            second_value,
            second_sub,
            colors.text,
        ),
        (
            "stats-sessions",
            "Sessions",
            sessions_text,
            "Active runs".to_string(),
            colors.text,
        ),
        (
            "stats-cache-hit",
            "Cache hit",
            hit_text,
            format!("{} cached", format::tokens(figures.tokens.cache_read)),
            status.success,
        ),
        (
            "stats-cache-savings",
            "Cache savings",
            savings_text,
            "vs uncached input".to_string(),
            status.success,
        ),
    ];

    h_flex()
        .debug_selector(|| "stats-tiles".into())
        .flex_wrap()
        .items_stretch()
        .gap_2p5()
        .child(hero)
        .children(
            secondary_tiles
                .into_iter()
                .map(|(selector, label, value, sub, value_color)| {
                    v_flex()
                        .debug_selector(move || selector.to_string())
                        .flex_1()
                        .min_w(TILE_MIN_WIDTH)
                        .px(px(14.))
                        .py(px(16.))
                        .gap_1()
                        .rounded(px(14.))
                        .bg(soft_card_bg(cx))
                        .border_1()
                        .border_color(colors.border)
                        .shadow(soft_card_shadow(cx))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors.text_placeholder)
                                .whitespace_nowrap()
                                .child(label),
                        )
                        .child(
                            div()
                                .text_size(px(21.))
                                .line_height(px(28.))
                                .font_weight(FontWeight::BOLD)
                                .whitespace_nowrap()
                                .text_color(value_color)
                                .child(value),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(colors.text_placeholder)
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(sub),
                        )
                }),
        )
        .into_any_element()
}

/// A figure: its label over its value (used by the Breakdown details dialog too).
pub(super) fn render_figure(label: &str, value: String, size: Pixels, cx: &App) -> AnyElement {
    v_flex()
        .gap_0p5()
        .child(
            div()
                .text_size(px(12.5))
                .text_color(cx.theme().colors().text_muted)
                .child(label.to_string()),
        )
        .child(
            div()
                .text_size(size)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().colors().text)
                .child(value),
        )
        .into_any_element()
}

/// A share bar's part: its name, value, formatted text, and distinct muted color.
pub(super) struct Segment {
    pub name: &'static str,
    pub value: f64,
    pub text: String,
    pub color: Hsla,
}

/// Distinct muted colors for token/cost types (`design/usage-stats-2` topic 7 A):
/// Soft Blue = Cache read, Teal = Input, Amber = Cache write, Purple = Output, Slate = Other.
pub(super) fn type_segments(metric: StatsMetric, figures: &Figures) -> Vec<Segment> {
    let segment = |name, value: f64, hex: &str| Segment {
        name,
        value,
        text: format::value_text(metric, value),
        color: parse_hex(hex),
    };
    match metric {
        StatsMetric::Cost => {
            let cost = &figures.cost_by_type;
            let other = figures.cost_usd - cost.total();
            vec![
                segment("Cache read", cost.cache_read, "#6eb4f7"),
                segment("Input", cost.input, "#5ec2cc"),
                segment("Cache write", cost.cache_write, "#e5bc69"),
                segment("Output", cost.output, "#b988e8"),
                // The part of a cost an agent reported only as a total.
                segment("Other", if other >= 0.005 { other } else { 0. }, "#94a3b8"),
            ]
        }
        StatsMetric::Tokens => {
            let tokens = &figures.tokens;
            vec![
                segment("Cache read", tokens.cache_read as f64, "#6eb4f7"),
                segment("Input", tokens.input as f64, "#5ec2cc"),
                segment("Cache write", tokens.cache_write as f64, "#e5bc69"),
                segment("Output", tokens.output as f64, "#b988e8"),
            ]
        }
    }
}

/// Elevated 4-color token/cost mix card (`design/usage-stats-2` topic 7 A): a 14 px rounded
/// segmented bar over 4 recessed stat blocks showing value and percentage share.
pub(super) fn render_share(label: &str, segments: Vec<Segment>, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let segments: Vec<Segment> = segments
        .into_iter()
        .filter(|segment| segment.value > 0.)
        .collect();
    let total: f64 = segments.iter().map(|segment| segment.value).sum();
    v_flex()
        .p(px(20.))
        .gap(px(14.))
        .rounded(px(14.))
        .bg(soft_card_bg(cx))
        .border_1()
        .border_color(colors.border)
        .shadow(soft_card_shadow(cx))
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::BOLD)
                .text_color(colors.text)
                .child(label.to_string()),
        )
        .child(
            h_flex()
                .h(px(14.))
                .w_full()
                .gap(px(3.))
                .rounded_full()
                .overflow_hidden()
                .bg(colors.text.opacity(0.08))
                .children(segments.iter().map(|segment| {
                    let fraction = if total > 0. {
                        (segment.value / total) as f32
                    } else {
                        0.
                    };
                    div()
                        .h_full()
                        .min_w(px(6.))
                        .w(relative(fraction))
                        .rounded(px(3.))
                        .bg(segment.color)
                })),
        )
        .child(
            h_flex()
                .gap_3()
                .flex_wrap()
                .children(segments.iter().map(|segment| {
                    let pct = if total > 0. {
                        segment.value / total * 100.
                    } else {
                        0.
                    };
                    let pct_text = if pct > 0. && pct < 1. {
                        format!("{pct:.1}% of total")
                    } else {
                        format!("{}% of total", pct.round() as u8)
                    };
                    v_flex()
                        .flex_1()
                        .min_w(px(160.))
                        .px(px(14.))
                        .py(px(12.))
                        .gap_1()
                        .rounded(px(11.))
                        .bg(colors.editor_background)
                        .border_1()
                        .border_color(colors.border)
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    div()
                                        .size(px(10.))
                                        .rounded(px(3.))
                                        .flex_none()
                                        .bg(segment.color),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(colors.text_muted)
                                        .child(segment.name),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(19.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(colors.text)
                                .child(segment.text.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(colors.text_placeholder)
                                .child(pct_text),
                        )
                })),
        )
        .into_any_element()
}
