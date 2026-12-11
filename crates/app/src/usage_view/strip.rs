//! The strip atop the Usage sheet (`design/composer-subthreads` topic 13 C): a tile per
//! agent saying who has room. Its big figures are what the agent has left across all its
//! accounts, a window each (the user's "big cards are total percentage"), and the line under
//! them names the account with most left and when its tightest window resets.

use std::time::SystemTime;

use gpui::{AnyElement, App, FontWeight};
use ui::prelude::*;

use super::accounts::UsageAgent;
use super::pool::{MostLeft, PooledWindow, left_now, most_left, pooled_windows};
use super::rows::agent_logo;
use crate::usage_limits::{LOW_PERCENT, format_resets_in};

/// A tile's narrowest, before the strip wraps.
const TILE_MIN_WIDTH: Pixels = px(220.);

pub(super) fn render_strip(agents: &[UsageAgent], now: SystemTime, cx: &App) -> AnyElement {
    h_flex()
        .debug_selector(|| "usage-strip".into())
        .flex_wrap()
        // A row's tiles share its height, their lines naming who has most left at their foot,
        // as a dashboard's cards are: one agent's extra figures made its tile alone taller.
        .items_stretch()
        .gap_3()
        .children(agents.iter().map(|agent| render_tile(agent, now, cx)))
        .into_any_element()
}

fn render_tile(agent: &UsageAgent, now: SystemTime, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let selector = format!("usage-tile-{}", agent.id.0);
    let pools = pooled_windows(agent, now);
    let several = agent.accounts.len() > 1;
    let most = most_left(agent, now).map(|most| most_left_line(agent, &most, several, now));
    v_flex()
        .debug_selector(move || selector)
        .flex_1()
        .min_w(TILE_MIN_WIDTH)
        .px_3()
        .py_2p5()
        .gap_1()
        .rounded_lg()
        .border_1()
        .border_color(colors.border)
        .child(
            h_flex()
                .gap_2()
                .child(agent_logo(&agent.id, cx).size(IconSize::Small))
                .child(
                    Label::new(agent.name.clone())
                        .size(LabelSize::Small)
                        .truncate(),
                )
                .when(several, |title| {
                    title.child(
                        Label::new(format!("All {} accounts", agent.accounts.len()))
                            .size(LabelSize::XSmall)
                            .color(Color::Placeholder),
                    )
                }),
        )
        .child(
            h_flex()
                .flex_1()
                .items_start()
                .content_start()
                .gap_5()
                .flex_wrap()
                .children(
                    pools
                        .iter()
                        .enumerate()
                        .map(|(index, pool)| render_pooled_figure(&agent.id.0, index, pool, cx)),
                ),
        )
        .children(most.map(|line| {
            let selector = format!("usage-tile-{}-most", agent.id.0);
            div().debug_selector(move || selector).child(
                Label::new(line)
                    .size(LabelSize::XSmall)
                    .color(Color::Placeholder)
                    .truncate(),
            )
        }))
        .into_any_element()
}

/// "70%" big, its window's name under it.
fn render_pooled_figure(agent: &str, index: usize, pool: &PooledWindow, cx: &App) -> AnyElement {
    let status = cx.theme().status();
    let color = if pool.left_percent == 0 {
        status.error
    } else if pool.left_percent <= LOW_PERCENT {
        status.warning
    } else {
        cx.theme().colors().text
    };
    let selector = format!("usage-tile-{agent}-{index}");
    v_flex()
        .debug_selector(move || selector)
        .child(
            div()
                .text_size(px(22.))
                .line_height(px(28.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color)
                .child(format!("{}%", pool.left_percent)),
        )
        .child(
            Label::new(format!("{} left", pool.label))
                .size(LabelSize::XSmall)
                .color(Color::Muted),
        )
        .into_any_element()
}

/// "Most left: Work · 59% Weekly · resets in 2d 3h", without "Most left" for an agent with
/// one account.
fn most_left_line(agent: &UsageAgent, most: &MostLeft, several: bool, now: SystemTime) -> String {
    let account = &agent.accounts[most.account];
    let mut parts = vec![
        account.entry.name.to_string(),
        format!("{}% {}", left_now(most.window, now), most.window.label),
    ];
    parts.extend(format_resets_in(most.window, now));
    let line = parts.join(" · ");
    if several {
        format!("Most left: {line}")
    } else {
        line
    }
}
