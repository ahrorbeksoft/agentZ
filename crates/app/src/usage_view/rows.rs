//! The Usage sheet's unified elevated agent cards (`design/usage-stats-2` topics 1 B, 2 A, 3 A):
//! each agent is one elevated soft card with its logo, name, account count, pooled remaining
//! percentages and its ↻ in the header; underneath are account rows with a full meter a window
//! (`usage_limits/full_meter.rs`), beside the account or, in a narrow window, under it. Sized as Settings' rows (`design/usage-3` topic 2 B: 16 /
//! 12 in, a 24 px avatar, 6 px bars) with Settings' text (topic 1 A: a section's title, a
//! row's, its description), and figures a step under the headline scale's top.

use std::time::SystemTime;

use agentz_protocol::agents::AgentId;
use gpui::{AnyElement, App, Context};
use ui::{prelude::*, utils::has_touch_sizes};

use super::UsageView;
use super::accounts::{UsageAccount, UsageAgent};
use super::hover_card::AccountHoverCard;
use super::pool::{PooledWindow, pooled_windows};
use crate::agent_icons::agent_logo_or;
use crate::controls::render_figure_text;
use crate::machines::{MachineId, Machines};
use crate::quick_loading::ask_again_button;
use crate::settings_page::{
    SETTINGS_CORNER_RADIUS, read_ago, render_entry_avatar, render_row_description,
    render_row_title, render_section_title,
};
use crate::theme_colors::soft_card_shadow;
use crate::usage_limits::model_limits::tone_of;
use crate::usage_limits::{METER_GAP, render_full_meters, windows_with_pool_labels};

/// Figures that may still change: a read under way, or one from a machine that can't be
/// reached (topic 17 A of `design/usage-stats`).
const DIMMED_OPACITY: f32 = 0.5;
/// The avatar, name, plan and machines, before the windows.
const ACCOUNT_WIDTH: Pixels = px(220.);
const AVATAR_SIZE: Pixels = px(24.);
/// Where everything in a card starts, as Settings' rows (topic 4 A).
pub(super) const CARD_INSET: Pixels = px(16.);
/// The narrowest a window's meter is, before the next goes under it, and the meters under the
/// account.
pub(super) const LEAST_METER_WIDTH: Pixels = px(132.);
/// The same on a phone, in its text's size: its label and what's left fit side by side.
pub(super) const LEAST_METER_REMS: f32 = 7.75;

/// The agent's icon as the other sheets draw it.
pub(super) fn agent_logo(agent: &AgentId, cx: &App) -> Icon {
    agent_logo_or(agent, IconName::Sparkle, Color::Muted, cx)
}

/// Each of the account's machines, its icon and name, which is cut short where they don't fit.
pub(super) fn machine_tags(machines: impl Iterator<Item = MachineId>, cx: &App) -> Vec<AnyElement> {
    let all = Machines::global(cx).read(cx);
    machines
        .map(|machine| {
            h_flex()
                .min_w_0()
                .gap_1()
                .child(
                    Icon::new(all.machine_icon(machine, cx))
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                )
                .child(
                    div().min_w_0().child(
                        Label::new(all.label(machine, cx))
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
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
        // When its accounts were read, the least recent of them.
        let read_at = agent
            .accounts
            .iter()
            .map(|account| account.newest_copy().read.read_at)
            .min();
        let refresh_tooltip = match read_at {
            Some(read_at) => format!(
                "Refresh {}'s usage · {}",
                agent.name,
                read_ago(read_at, now)
            ),
            None => format!("Refresh {}'s usage", agent.name),
        };
        // Beside the name there's no room for them on a phone.
        let pools_are_below = has_touch_sizes(cx);
        let pools = h_flex()
            .gap(px(16.))
            .flex_wrap()
            .when(!pools_are_below, |pools| pools.justify_end())
            .children(
                pools
                    .iter()
                    .enumerate()
                    .map(|(index, pool)| render_pooled_badge(&agent.id.0, index, pool, cx)),
            );
        let (pools_beside, pools_below) = if pools_are_below {
            (None, Some(pools.pt_2()))
        } else {
            (Some(pools), None)
        };
        let header = h_flex()
            .gap_2p5()
            .child(
                div()
                    .size(px(22.))
                    .rounded(px(6.))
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
                    .child(render_section_title(agent.name.clone()))
                    .child(render_row_description(if count == 1 {
                        "1 account".to_string()
                    } else {
                        format!("{count} accounts")
                    })),
            )
            .child(div().flex_1())
            .children(pools_beside)
            .child(ask_again_button(
                format!("usage-refresh-{}", agent.id.0),
                refresh_tooltip,
                self.is_refreshing(&agent.id),
                cx.listener({
                    let agent_id = agent.id.clone();
                    move |this, _, _, cx| this.refresh(&agent_id, cx)
                }),
            ));
        let header = v_flex()
            .px(CARD_INSET)
            .py(px(10.))
            .bg(colors.text.opacity(0.018))
            .child(header)
            .children(pools_below);
        v_flex()
            .debug_selector(move || selector)
            .rounded(SETTINGS_CORNER_RADIUS)
            // As Settings' groups of rows.
            .bg(colors.panel_background)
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
        // A plan alone is a word, and says more than the end of a machine's name.
        let is_plan_alone = entry.plan.as_ref() == Some(&detail);
        let is_dimmed =
            self.is_reading_account(&agent.id, account) || self.is_unreachable_account(account, cx);
        let status_windows = windows_with_pool_labels(&account.newest_copy().read.status);
        let windows = if status_windows.is_empty() {
            account.entry.windows.clone()
        } else {
            status_windows
        };
        let view = cx.weak_entity();
        let card = (agent.id.clone(), account.key.clone());
        let selector = key.clone();
        h_flex()
            .id(SharedString::from(key.clone()))
            .debug_selector(move || selector)
            .flex_wrap()
            .px(CARD_INSET)
            .py_3()
            .gap_4()
            // The windows go under the name where not even one fits beside it.
            .flex_wrap()
            .items_center()
            .border_t_1()
            .border_color(colors.border)
            // Not a link: a stray click took the user to Settings, with no way back here.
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
                    .child(
                        div()
                            .debug_selector({
                                let key = key.clone();
                                move || format!("{key}-avatar")
                            })
                            .flex_none()
                            .child(render_entry_avatar(entry, AVATAR_SIZE, cx)),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(crate::privacy::blur_if_email(
                                format!("usage-name-{key}"),
                                &entry.name,
                                render_row_title(entry.name.clone()).truncate(),
                                cx,
                            ))
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .gap_2()
                                    .when(!detail.is_empty(), |row| {
                                        let detail_selector = format!("{key}-detail");
                                        row.child(
                                            div()
                                                .debug_selector(move || detail_selector)
                                                .map(|detail| {
                                                    if is_plan_alone {
                                                        detail.flex_none()
                                                    } else {
                                                        detail.min_w_0()
                                                    }
                                                })
                                                .child(crate::privacy::blur_emails_in_text(
                                                    &format!("usage-detail-{key}"),
                                                    detail,
                                                    |part| render_row_description(part).truncate(),
                                                    cx,
                                                )),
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
                    // Under the account once only one would fit beside it.
                    .flex_basis(if windows.len() > 1 {
                        self.least_meter_width * 2. + METER_GAP
                    } else {
                        self.least_meter_width
                    })
                    .min_w(self.least_meter_width)
                    .when(is_dimmed, |windows| windows.opacity(DIMMED_OPACITY))
                    .child(render_full_meters(
                        &key,
                        &key,
                        &windows,
                        self.least_meter_width,
                        true,
                        now,
                        cx,
                    )),
            )
            .into_any_element()
    }
}

/// Pooled percentage in the unified agent card's header (`design/usage-stats-2` topic 2 A).
fn render_pooled_badge(agent: &str, index: usize, pool: &PooledWindow, cx: &App) -> AnyElement {
    let color = tone_of(pool.left_percent, pool.fast_pace).text_color();
    let selector = format!("usage-tile-{agent}-{index}");
    v_flex()
        .debug_selector(move || selector)
        .when(!has_touch_sizes(cx), |badge| badge.items_end())
        .child(render_figure_text(
            format!("{}%", pool.left_percent),
            HeadlineSize::Small,
            color,
            cx,
        ))
        .child(render_row_description(pool.label.clone()))
        .into_any_element()
}
