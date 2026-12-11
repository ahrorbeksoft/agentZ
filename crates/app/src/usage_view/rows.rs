//! The Usage sheet's unified elevated agent cards (`design/usage-stats-2` topics 1 B, 2 A, 3 A):
//! each agent is one elevated soft card with its logo, name, account count, and pooled remaining
//! percentages right in the header; underneath are spacious account rows whose window meter cards
//! adapt to 1, 2, 3, or 4 windows with 12 px 3-tier pill bars (Blue OK · Amber fast pace · Red
//! critically low or Used up).

use std::time::SystemTime;

use agentz_protocol::accounts::LimitWindow;
use agentz_protocol::agents::AgentId;
use gpui::{AnyElement, App, Context, FontWeight, relative};
use ui::prelude::*;

use super::accounts::{UsageAccount, UsageAgent};
use super::hover_card::AccountHoverCard;
use super::pool::{PooledWindow, pooled_windows};
use super::{UsageView, UsageViewEvent};
use crate::agent_icons::agent_logo_or;
use crate::machines::{MachineId, Machines};
use crate::settings_page::render_entry_avatar;
use crate::theme_colors::{soft_card_bg, soft_card_shadow};
use crate::usage_limits::{
    CRITICAL_PERCENT, Pace, fill_color, format_countdown, format_resets_in, is_resetting, pace,
    windows_with_pool_labels,
};

/// Figures that may still change: a read under way, or one from a machine that can't be
/// reached (topic 17 A of `design/usage-stats`).
const DIMMED_OPACITY: f32 = 0.5;
/// The avatar, name, plan and machines, before the windows.
const ACCOUNT_WIDTH: Pixels = px(242.);
const METER_GAP: Pixels = px(12.);
const METER_HEIGHT: Pixels = px(12.);

/// The agent's icon as the other sheets draw it.
pub(super) fn agent_logo(agent: &AgentId, cx: &App) -> Icon {
    agent_logo_or(agent, IconName::Sparkle, Color::Muted, cx)
}

/// Each of the account's machines, its icon and name.
pub(super) fn machine_tags(machines: impl Iterator<Item = MachineId>, cx: &App) -> Vec<AnyElement> {
    let all = Machines::global(cx).read(cx);
    machines
        .map(|machine| {
            h_flex()
                .flex_none()
                .gap_1()
                .child(
                    Icon::new(all.machine_icon(machine, cx))
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(cx.theme().colors().text_placeholder)
                        .child(all.label(machine, cx)),
                )
                .into_any_element()
        })
        .collect()
}

/// "Pro · dana@example.com", the email only when the account is called otherwise.
pub(super) fn account_detail(account: &UsageAccount) -> String {
    let entry = &account.entry;
    entry
        .plan
        .iter()
        .cloned()
        .chain(
            entry
                .email
                .clone()
                .filter(|email| entry.name.as_ref() != email),
        )
        .collect::<Vec<_>>()
        .join(" · ")
}

impl UsageView {
    /// Unified elevated agent card: pooled remaining % in header, spacious account rows below.
    pub(super) fn render_agent(
        &self,
        agent: &UsageAgent,
        now: SystemTime,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let count = agent.accounts.len();
        let pools = pooled_windows(agent, now);
        let selector = format!("usage-{}", agent.id.0);
        let header = h_flex()
            .px(px(20.))
            .py(px(16.))
            .gap_3()
            .bg(colors.text.opacity(0.018))
            .child(
                div()
                    .size(px(28.))
                    .rounded(px(8.))
                    .bg(colors.surface_background)
                    .border_1()
                    .border_color(colors.border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_none()
                    .child(agent_logo(&agent.id, cx).size(IconSize::Small)),
            )
            .child(
                v_flex()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(colors.text)
                            .child(agent.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(colors.text_placeholder)
                            .child(if count == 1 {
                                "1 account".to_string()
                            } else {
                                format!("{count} accounts")
                            }),
                    ),
            )
            .child(div().flex_1())
            .child(
                h_flex().gap(px(22.)).flex_wrap().justify_end().children(
                    pools
                        .iter()
                        .enumerate()
                        .map(|(index, pool)| render_pooled_badge(&agent.id.0, index, pool, cx)),
                ),
            );
        v_flex()
            .debug_selector(move || selector)
            .rounded(px(14.))
            .bg(soft_card_bg(cx))
            .border_1()
            .border_color(colors.border)
            .shadow(soft_card_shadow(cx))
            .overflow_hidden()
            .child(header)
            .children(
                agent
                    .accounts
                    .iter()
                    .map(|account| self.render_row(agent, account, now, cx)),
            )
            .into_any_element()
    }

    fn render_row(
        &self,
        agent: &UsageAgent,
        account: &UsageAccount,
        now: SystemTime,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let key = format!("usage-{}", account.key);
        let entry = &account.entry;
        let detail = account_detail(account);
        let is_dimmed =
            self.is_reading_account(&agent.id, account) || self.is_unreachable_account(account, cx);
        let machine = account.first_copy().machine;
        let status_windows = windows_with_pool_labels(&account.newest_copy().read.status);
        let windows = if status_windows.is_empty() {
            account.entry.windows.clone()
        } else {
            status_windows
        };
        let columns: f32 = match windows.len() {
            0 | 1 => 1.,
            2 | 4 => 2.,
            _ => 3.,
        };
        let agent_id = agent.id.clone();
        let view = cx.weak_entity();
        let card = (agent.id.clone(), account.key.clone());
        let selector = key.clone();
        h_flex()
            .id(SharedString::from(key.clone()))
            .debug_selector(move || selector)
            .px(px(20.))
            .py(px(16.))
            .gap(px(18.))
            .items_center()
            .border_t_1()
            .border_color(colors.border)
            .cursor_pointer()
            .hover(|row| row.bg(colors.ghost_element_hover))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(UsageViewEvent::OpenAccount {
                    machine,
                    agent_id: agent_id.clone(),
                })
            }))
            .hoverable_tooltip(move |_, cx| {
                let (agent, account) = card.clone();
                cx.new(|cx| AccountHoverCard::new(view.clone(), agent, account, cx))
                    .into()
            })
            .child(
                h_flex()
                    .w(ACCOUNT_WIDTH)
                    .flex_none()
                    .gap(px(11.))
                    .child(render_entry_avatar(entry, px(32.), cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_size(px(14.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colors.text)
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(entry.name.clone()),
                            )
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .gap_2()
                                    .when(!detail.is_empty(), |row| {
                                        row.child(
                                            div()
                                                .min_w_0()
                                                .text_size(px(12.5))
                                                .text_color(colors.text_placeholder)
                                                .overflow_hidden()
                                                .text_ellipsis()
                                                .whitespace_nowrap()
                                                .child(detail),
                                        )
                                    })
                                    .children(machine_tags(account.machines(), cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .debug_selector({
                        let key = key.clone();
                        move || format!("{key}-windows")
                    })
                    .flex_1()
                    .min_w_0()
                    .mr(-METER_GAP)
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_y(METER_GAP)
                    .when(is_dimmed, |windows| windows.opacity(DIMMED_OPACITY))
                    .children(windows.iter().enumerate().map(|(index, window)| {
                        div()
                            .w(relative(1. / columns))
                            .pr(METER_GAP)
                            .child(render_window_card(&key, index, window, now, cx))
                    })),
            )
            .into_any_element()
    }
}

/// Pooled percentage in the unified agent card's header (`design/usage-stats-2` topic 2 A).
fn render_pooled_badge(agent: &str, index: usize, pool: &PooledWindow, cx: &App) -> AnyElement {
    let status = cx.theme().status();
    let colors = cx.theme().colors();
    let color = if pool.left_percent <= CRITICAL_PERCENT {
        status.error
    } else if pool.fast_pace {
        status.warning
    } else {
        colors.text
    };
    let selector = format!("usage-tile-{agent}-{index}");
    v_flex()
        .debug_selector(move || selector)
        .items_end()
        .child(
            div()
                .text_size(px(26.))
                .line_height(px(28.))
                .font_weight(FontWeight::BOLD)
                .text_color(color)
                .child(format!("{}%", pool.left_percent)),
        )
        .child(
            div()
                .text_size(px(12.5))
                .text_color(colors.text_placeholder)
                .child(pool.label.clone()),
        )
        .into_any_element()
}

/// Recessed meter card with 12 px 3-tier pill bar, bold %, clear pace status and reset countdown
/// (`design/usage-stats-2` topic 3 A).
fn render_window_card(
    key: &str,
    index: usize,
    window: &LimitWindow,
    now: SystemTime,
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let status = cx.theme().status();
    let resetting = is_resetting(window, now);
    let left = if resetting { 0 } else { window.left_percent() };
    let bar_fill = fill_color(window, now, cx);
    let current_pace = pace(window, now);
    let runs_out = match current_pace {
        Some(Pace::RunsOut { runs_out_in, .. }) if !resetting && left > 0 => {
            Some(match runs_out_in {
                Some(runs_out_in) => format!("Runs out in {}", format_countdown(runs_out_in)),
                None => "Runs out at reset".to_string(),
            })
        }
        Some(Pace::Close { spare, .. }) if !resetting && left > 0 => {
            Some(format!("~{spare}% spare"))
        }
        _ => None,
    };
    let has_runs_out = runs_out.is_some();
    let is_critical = !resetting && left <= CRITICAL_PERCENT;
    let is_fast = !is_critical && has_runs_out;
    let value_color = if is_critical {
        status.error
    } else if is_fast {
        status.warning
    } else {
        colors.text
    };
    let pace_text_color = if is_critical && has_runs_out {
        status.error
    } else if is_fast {
        status.warning
    } else {
        colors.text_placeholder
    };
    let left_status = if resetting {
        div()
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.text_muted)
            .child("Resetting")
            .into_any_element()
    } else if left == 0 {
        div()
            .px(px(9.))
            .py(px(2.))
            .rounded_full()
            .bg(status.error.opacity(0.16))
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(status.error)
            .child("Used up")
            .into_any_element()
    } else {
        div()
            .text_size(px(15.5))
            .font_weight(FontWeight::BOLD)
            .text_color(value_color)
            .child(format!("{left}% left"))
            .into_any_element()
    };
    let pace_summary = if resetting {
        "Waiting for next read".to_string()
    } else if left == 0 {
        "Empty until reset".to_string()
    } else if let Some(note) = runs_out {
        note
    } else {
        "On pace".to_string()
    };
    let reset_label = format_resets_in(window, now).unwrap_or_default();
    let selector = format!("{key}-window-{index}");
    let label_selector = format!("{key}-window-{index}-label");
    let left_selector = format!("{key}-window-{index}-left");
    let note_selector = format!("{key}-window-{index}-note");
    let bar_selector = format!("limit-{key}-bar-{index}");
    let pace_selector = format!("limit-{key}-pace-{index}");

    v_flex()
        .debug_selector(move || selector)
        .w_full()
        .px(px(14.))
        .py(px(12.))
        .gap(px(9.))
        .rounded(px(11.))
        .bg(colors.editor_background)
        .border_1()
        .border_color(colors.border)
        .child(
            h_flex()
                .gap_2()
                .justify_between()
                .child(
                    div()
                        .debug_selector(move || label_selector)
                        .flex_1()
                        .min_w_0()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.text_muted)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(window.label.clone()),
                )
                .child(
                    div()
                        .debug_selector(move || left_selector)
                        .flex_none()
                        .child(left_status),
                ),
        )
        .child(
            div()
                .debug_selector(move || bar_selector)
                .relative()
                .w_full()
                .h(METER_HEIGHT)
                .rounded_full()
                .bg(colors.text.opacity(0.09))
                .overflow_hidden()
                .when(left > 0, |track| {
                    track.child(
                        div()
                            .h_full()
                            .w(relative(f32::from(left) / 100.))
                            .rounded_full()
                            .bg(bar_fill),
                    )
                }),
        )
        .child(
            h_flex()
                .gap_2()
                .justify_between()
                .child(
                    div()
                        .debug_selector(move || {
                            if has_runs_out {
                                pace_selector
                            } else {
                                format!("{key}-status-{index}")
                            }
                        })
                        .min_w_0()
                        .text_size(px(12.5))
                        .font_weight(if is_fast || (is_critical && has_runs_out) {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(pace_text_color)
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(pace_summary),
                )
                .when(!reset_label.is_empty(), |row| {
                    row.child(
                        div()
                            .debug_selector(move || note_selector)
                            .flex_none()
                            .text_size(px(12.5))
                            .text_color(colors.text_placeholder)
                            .child(reset_label),
                    )
                }),
        )
        .into_any_element()
}
