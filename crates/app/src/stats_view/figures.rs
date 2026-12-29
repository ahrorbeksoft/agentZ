//! The figures at the top of the Stats sheet (`design/usage-stats-2` topics 5 A, 7 A): an
//! accented Hero primary card for the active metric (`Cost` or `Tokens`) beside four elevated
//! stat cards, and the 4-color `Tokens by type` / `Cost by type` breakdown card with a 6 px
//! segmented bar and 4 stat blocks with percentages. Sized and set as the Limits tab's
//! (`design/usage-3` topics 1 A, 2 B): the tiles' figures as its pooled ones (16 semibold),
//! the hero's a step over them, the blocks as its window cards (12 medium names, 14 semibold
//! figures), labels as Settings'; the types take the theme's named hues.

use gpui::{AnyElement, App, FontWeight, Hsla, relative};
use ui::{Tooltip, prelude::*};

use super::filters::StatsMetric;
use super::format;
use crate::controls::render_figure_text;
use crate::settings_page::{SETTINGS_CORNER_RADIUS, render_row_description, render_section_title};
use crate::theme_colors::soft_card_shadow;
use crate::usage_stats::Figures;

/// Secondary tile's narrowest, before the row wraps.
const TILE_MIN_WIDTH: Pixels = px(140.);
const HERO_MIN_WIDTH: Pixels = px(200.);

/// Accented Hero primary card + 4 elevated stat cards (`design/usage-stats-2` topic 5 A).
pub(super) fn render_tiles(figures: &Figures, metric: StatsMetric, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let accent = colors.border_focused;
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
    let (hit_color, savings_color) = cache_colors(figures);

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
        .px(px(16.))
        .py_3()
        .gap_1()
        .rounded(SETTINGS_CORNER_RADIUS)
        // As Settings' groups of rows.
        .bg(colors.panel_background)
        .border_1()
        .border_color(accent.opacity(0.45))
        .shadow(soft_card_shadow(cx))
        .child(
            h_flex()
                .gap_1p5()
                .child(
                    Label::new(hero_label)
                        .weight(FontWeight::SEMIBOLD)
                        .color(Color::Accent),
                )
                .child(estimate_info),
        )
        .child(render_figure_text(
            hero_value,
            HeadlineSize::Medium,
            Color::Default,
            cx,
        ))
        .child(render_row_description(hero_sub));

    let secondary_tiles = [
        (
            second_selector,
            second_label,
            second_value,
            second_sub,
            Color::Default,
        ),
        (
            "stats-sessions",
            "Sessions",
            sessions_text,
            "Active runs".to_string(),
            Color::Default,
        ),
        (
            "stats-cache-hit",
            "Cache hit",
            hit_text,
            format!("{} cached", format::tokens(figures.tokens.cache_read)),
            hit_color,
        ),
        (
            "stats-cache-savings",
            "Cache savings",
            savings_text,
            "vs uncached input".to_string(),
            savings_color,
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
                        .px(px(16.))
                        .py_3()
                        .gap_1()
                        .rounded(SETTINGS_CORNER_RADIUS)
                        .bg(colors.panel_background)
                        .border_1()
                        .border_color(colors.border)
                        .shadow(soft_card_shadow(cx))
                        .child(
                            Label::new(label)
                                .size(LabelSize::Small)
                                .weight(FontWeight::MEDIUM)
                                .color(Color::Muted)
                                .single_line(),
                        )
                        .child(render_figure_text(
                            value,
                            HeadlineSize::Small,
                            value_color,
                            cx,
                        ))
                        .child(render_row_description(sub).truncate())
                }),
        )
        .into_any_element()
}

/// Cache hit's and Cache savings' colors: green for what the cache saved, muted while it saved
/// nothing.
pub(super) fn cache_colors(figures: &Figures) -> (Color, Color) {
    let color = |saves: bool| if saves { Color::Success } else { Color::Muted };
    (
        color(figures.tokens.cache_read > 0),
        // As it's written: less than half a cent is "$0.00".
        color(format::money(figures.cache_savings_usd) != format::money(0.)),
    )
}

/// A figure: its label over its value (used by the Breakdown details dialog too).
pub(super) fn render_figure(
    label: &str,
    value: String,
    size: HeadlineSize,
    cx: &App,
) -> AnyElement {
    v_flex()
        .gap_0p5()
        .child(render_row_description(label.to_string()))
        .child(render_figure_text(value, size, Color::Default, cx))
        .into_any_element()
}

/// A share bar's part: its name, value, formatted text, and distinct muted color.
pub(super) struct Segment {
    pub name: &'static str,
    pub value: f64,
    pub text: String,
    pub color: Hsla,
}

/// Distinct colors for token/cost types (`design/usage-stats-2` topic 7 A), the first four of the
/// theme's chart colors: blue = Cache read, teal = Input, amber = Cache write, purple = Output;
/// the muted text = Other.
pub(super) fn type_segments(metric: StatsMetric, figures: &Figures, cx: &App) -> Vec<Segment> {
    let colors = cx.theme().colors();
    let [cache_read, input, cache_write, output] =
        [0, 1, 2, 3].map(|index| cx.theme().accents().color_for_index(index));
    let segment = |name, value: f64, color: Hsla| Segment {
        name,
        value,
        text: format::value_text(metric, value),
        color,
    };
    match metric {
        StatsMetric::Cost => {
            let cost = &figures.cost_by_type;
            let other = figures.cost_usd - cost.total();
            vec![
                segment("Cache read", cost.cache_read, cache_read),
                segment("Input", cost.input, input),
                segment("Cache write", cost.cache_write, cache_write),
                segment("Output", cost.output, output),
                // The part of a cost an agent reported only as a total.
                segment(
                    "Other",
                    if other >= 0.005 { other } else { 0. },
                    colors.text_muted,
                ),
            ]
        }
        StatsMetric::Tokens => {
            let tokens = &figures.tokens;
            vec![
                segment("Cache read", tokens.cache_read as f64, cache_read),
                segment("Input", tokens.input as f64, input),
                segment("Cache write", tokens.cache_write as f64, cache_write),
                segment("Output", tokens.output as f64, output),
            ]
        }
    }
}

/// Elevated 4-color token/cost mix card (`design/usage-stats-2` topic 7 A): a 6 px rounded
/// segmented bar over 4 recessed stat blocks showing value and percentage share.
pub(super) fn render_share(label: &str, segments: Vec<Segment>, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let segments: Vec<Segment> = segments
        .into_iter()
        .filter(|segment| segment.value > 0.)
        .collect();
    let total: f64 = segments.iter().map(|segment| segment.value).sum();
    v_flex()
        .p(px(16.))
        .gap(px(14.))
        .rounded(SETTINGS_CORNER_RADIUS)
        .bg(colors.panel_background)
        .border_1()
        .border_color(colors.border)
        .shadow(soft_card_shadow(cx))
        .child(render_section_title(label.to_string()))
        .child(
            h_flex()
                .h(px(6.))
                .w_full()
                .gap(px(3.))
                .rounded_full()
                .overflow_hidden()
                // The meters' track, as the thread panel's.
                .bg(colors.element_background)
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
                .gap_2()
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
                        .px(px(10.))
                        .py(px(8.))
                        .gap(px(6.))
                        .rounded(px(8.))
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
                                    Label::new(segment.name)
                                        .size(LabelSize::Small)
                                        .weight(FontWeight::MEDIUM)
                                        .color(Color::Muted),
                                ),
                        )
                        .child(render_figure_text(
                            segment.text.clone(),
                            HeadlineSize::XSmall,
                            Color::Default,
                            cx,
                        ))
                        .child(render_row_description(pct_text))
                })),
        )
        .into_any_element()
}
