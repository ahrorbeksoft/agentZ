//! The Usage sheet's groups under the strip (`design/composer-subthreads` topic 13, option
//! A's layout): each agent one bordered group, its logo, name and how many accounts, and each
//! account one row: the avatar, name, plan and machines, then each limit window side by side
//! (its name, what's left, a bar with the even-pace tick, and when it resets or, in red, when
//! it runs out). The row's hover card (`hover_card.rs`) has when it was read, its limit
//! resets and its usage credits; a click on the row opens the account on its agent's page.

use std::time::SystemTime;

use agentz_protocol::accounts::LimitWindow;
use agentz_protocol::agents::AgentId;
use gpui::{AnyElement, App, Context, FontWeight};
use ui::prelude::*;

use super::accounts::{UsageAccount, UsageAgent};
use super::hover_card::AccountHoverCard;
use super::{UsageView, UsageViewEvent};
use crate::agent_icons::agent_icon;
use crate::machines::{MachineId, Machines};
use crate::settings_page::render_entry_avatar;
use crate::usage_limits::{
    Pace, format_countdown, format_resets_in, is_resetting, pace, render_bar,
};

/// Figures that may still change: a read under way, or one from a machine that can't be
/// reached (topic 17 A of `design/usage-stats`).
const DIMMED_OPACITY: f32 = 0.5;
/// The avatar, name, plan and machines, before the windows.
const ACCOUNT_WIDTH: Pixels = px(240.);
/// A window's widest, so one window doesn't stretch across the row.
const WINDOW_MAX_WIDTH: Pixels = px(300.);

/// The agent's icon as the other sheets draw it.
pub(super) fn agent_logo(agent: &AgentId, cx: &App) -> Icon {
    match agent_icon(agent, cx) {
        Some(markup) => Icon::from_svg_markup(markup),
        None => Icon::new(IconName::Sparkle),
    }
    .color(Color::Muted)
}

/// Each of the account's machines, its icon and name.
pub(super) fn machine_tags(machines: impl Iterator<Item = MachineId>, cx: &App) -> Vec<AnyElement> {
    let all = Machines::global(cx).read(cx);
    machines
        .map(|machine| {
            h_flex()
                .flex_none()
                .gap_0p5()
                .child(
                    Icon::new(all.machine_icon(machine, cx))
                        .size(IconSize::XSmall)
                        .color(Color::Placeholder),
                )
                .child(
                    Label::new(all.label(machine, cx))
                        .size(LabelSize::XSmall)
                        .color(Color::Placeholder),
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
    /// The agent's group: its title, then a row per account.
    pub(super) fn render_agent(
        &self,
        agent: &UsageAgent,
        now: SystemTime,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let count = agent.accounts.len();
        let selector = format!("usage-{}", agent.id.0);
        v_flex()
            .debug_selector(move || selector)
            .rounded_lg()
            .border_1()
            .border_color(colors.border)
            .overflow_hidden()
            .child(
                h_flex()
                    .h(px(34.))
                    .px(px(14.))
                    .gap_2()
                    .child(agent_logo(&agent.id, cx).size(IconSize::Small))
                    .child(Label::new(agent.name.clone()).weight(FontWeight::MEDIUM))
                    .child(
                        Label::new(if count == 1 {
                            "1 account".to_string()
                        } else {
                            format!("{count} accounts")
                        })
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                    ),
            )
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
        let agent_id = agent.id.clone();
        let view = cx.weak_entity();
        let card = (agent.id.clone(), account.key.clone());
        let selector = key.clone();
        h_flex()
            .id(SharedString::from(key.clone()))
            .debug_selector(move || selector)
            .min_h(px(52.))
            .px(px(14.))
            .py_2()
            .gap_3()
            .border_t_1()
            .border_color(colors.border)
            .cursor_pointer()
            .hover(|row| row.bg(colors.element_hover))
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
                    .gap_2()
                    .child(render_entry_avatar(entry, px(22.), cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                Label::new(entry.name.clone())
                                    .size(LabelSize::Small)
                                    .truncate(),
                            )
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .gap_2()
                                    .when(!detail.is_empty(), |row| {
                                        row.child(
                                            div().min_w_0().child(
                                                Label::new(detail)
                                                    .size(LabelSize::XSmall)
                                                    .color(Color::Placeholder)
                                                    .truncate(),
                                            ),
                                        )
                                    })
                                    .children(machine_tags(account.machines(), cx)),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_5()
                    .when(is_dimmed, |windows| windows.opacity(DIMMED_OPACITY))
                    .children(
                        entry
                            .windows
                            .iter()
                            .enumerate()
                            .map(|(index, window)| render_window(&key, index, window, now, cx)),
                    ),
            )
            .into_any_element()
    }
}

/// A window beside the others: its name and what's left, then when it resets, or in red when
/// it runs out first, over its bar.
fn render_window(
    key: &str,
    index: usize,
    window: &LimitWindow,
    now: SystemTime,
    cx: &App,
) -> AnyElement {
    let left = window.left_percent();
    let pace = pace(window, now);
    let runs_out = match pace {
        Some(Pace::RunsOut { runs_out_in, .. }) => Some(match runs_out_in {
            Some(runs_out_in) => format!("runs out in {}", format_countdown(runs_out_in)),
            None => "runs out at the reset".to_string(),
        }),
        _ => None,
    };
    // Past the reset, the last read's percentage is out of date until the next read.
    let left_label = if is_resetting(window, now) {
        None
    } else if left == 0 {
        Some(Label::new("Used up").color(Color::Error))
    } else if runs_out.is_some() {
        Some(Label::new(format!("{left}% left")).color(Color::Error))
    } else {
        Some(Label::new(format!("{left}% left")))
    };
    let note = match runs_out {
        Some(runs_out) => {
            let selector = format!("limit-{key}-pace-{index}");
            h_flex()
                .debug_selector(move || selector)
                .gap_0p5()
                .child(
                    Icon::new(IconName::Flame)
                        .size(IconSize::XSmall)
                        .color(Color::Error),
                )
                .child(
                    Label::new(runs_out)
                        .size(LabelSize::XSmall)
                        .color(Color::Error),
                )
                .into_any_element()
        }
        None => Label::new(format_resets_in(window, now).unwrap_or_default())
            .size(LabelSize::XSmall)
            .color(Color::Placeholder)
            .into_any_element(),
    };
    let selector = format!("{key}-window-{index}");
    v_flex()
        .debug_selector(move || selector)
        .flex_1()
        .min_w_0()
        .max_w(WINDOW_MAX_WIDTH)
        .child(
            h_flex()
                .gap_1p5()
                .child(
                    div().min_w_0().child(
                        Label::new(window.label.clone())
                            .size(LabelSize::XSmall)
                            .color(Color::Muted)
                            .truncate(),
                    ),
                )
                .children(left_label.map(|label| {
                    div()
                        .flex_none()
                        .child(label.size(LabelSize::XSmall).weight(FontWeight::MEDIUM))
                }))
                .child(div().flex_1())
                .child(div().flex_none().child(note)),
        )
        .child(render_bar(key, index, window, now, px(5.), cx))
        .into_any_element()
}
