//! An agent's group in the Usage sheet and an account's card in it (topics 3 D and 5 A), as the
//! Account tab's card: the avatar, name, plan and machines, when it was read, a row per
//! window, then its limit resets with Use Reset and its usage credits with Manage ↗. A click
//! elsewhere on the card opens the account on its agent's page.

use std::time::SystemTime;

use chrono::{DateTime, Local};
use gpui::{AnyElement, Context};
use ui::{Tooltip, prelude::*};

use super::accounts::{UsageAccount, UsageAgent};
use super::{UsageView, UsageViewEvent};
use crate::agent_icons::agent_icon;
use crate::machines::Machines;
use crate::settings_page::{read_ago, render_entry_avatar};
use crate::usage_limits::{render_extra_usage, render_limit_resets, render_limit_windows};

/// Figures that may still change: a read under way, or one from a machine that can't be
/// reached (topic 17 A).
const DIMMED_OPACITY: f32 = 0.5;

impl UsageView {
    /// The agent's icon and name, then its cards two to a row.
    pub(super) fn render_agent(
        &self,
        agent: &UsageAgent,
        now: SystemTime,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let icon = match agent_icon(&agent.id, cx) {
            Some(markup) => Icon::from_svg_markup(markup),
            None => Icon::new(IconName::Sparkle),
        };
        let count = agent.accounts.len();
        let selector = format!("usage-{}", agent.id.0);
        v_flex()
            .debug_selector(move || selector)
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .child(icon.size(IconSize::Small).color(Color::Muted))
                    .child(Label::new(agent.name.clone()).weight(gpui::FontWeight::MEDIUM))
                    .when(count > 1, |title| {
                        title.child(
                            Label::new(format!("{count} accounts"))
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                        )
                    }),
            )
            .child(
                div().grid().grid_cols(2).gap_3().children(
                    agent
                        .accounts
                        .iter()
                        .map(|account| self.render_card(agent, account, now, cx)),
                ),
            )
            .into_any_element()
    }

    fn render_card(
        &self,
        agent: &UsageAgent,
        account: &UsageAccount,
        now: SystemTime,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let machines = Machines::global(cx);
        let key = format!("usage-{}", account.key);
        let entry = &account.entry;
        let newest = account.newest_copy();
        let status = &newest.read.status;
        let is_dimmed =
            self.is_reading_account(&agent.id, account) || self.is_unreachable_account(account, cx);

        let machine_tags: Vec<AnyElement> = account
            .machines()
            .map(|machine| {
                let machines = machines.read(cx);
                h_flex()
                    .gap_0p5()
                    .child(
                        Icon::new(machines.machine_icon(machine, cx))
                            .size(IconSize::XSmall)
                            .color(Color::Placeholder),
                    )
                    .child(
                        Label::new(machines.label(machine, cx))
                            .size(LabelSize::XSmall)
                            .color(Color::Placeholder),
                    )
                    .into_any_element()
            })
            .collect();
        let detail = entry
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
            .join(" · ");
        let read_by = machines.read(cx).label(newest.machine, cx);
        let read_tooltip: SharedString = read_tooltip(&read_by, newest.read.read_at).into();
        let read_selector = format!("{key}-read");

        let limit_resets = status.limit_resets.map(|resets| {
            let using =
                self.using_resets
                    .contains(&(newest.machine, agent.id.clone(), newest.account));
            let (agent_id, agent_name) = (agent.id.clone(), agent.name.clone());
            let (name, copy) = (entry.name.clone(), newest.clone());
            render_limit_resets(
                &key,
                IconName::Ticket,
                resets,
                using,
                now,
                cx.listener(move |this, _, _, cx| {
                    this.confirm_limit_reset(agent_id.clone(), &agent_name, &name, copy.clone(), cx)
                }),
            )
        });
        let extra_usage = status
            .extra_usage
            .as_ref()
            .map(|extra_usage| render_extra_usage(&key, extra_usage, agent.usage_page.clone()));

        let machine = account.first_copy().machine;
        let agent_id = agent.id.clone();
        let selector = key.clone();
        v_flex()
            .id(SharedString::from(key.clone()))
            .debug_selector(move || selector)
            .min_w_0()
            .px_3()
            .py_2p5()
            .gap_2()
            .rounded_lg()
            .border_1()
            .border_color(colors.border)
            .bg(colors.panel_background)
            .cursor_pointer()
            .hover(|card| card.bg(colors.element_hover))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(UsageViewEvent::OpenAccount {
                    machine,
                    agent_id: agent_id.clone(),
                })
            }))
            .child(
                h_flex()
                    .gap_2()
                    .child(render_entry_avatar(entry, px(22.), cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(Label::new(entry.name.clone()).truncate())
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
                                    .children(machine_tags),
                            ),
                    )
                    .child(
                        div()
                            .id(SharedString::from(read_selector.clone()))
                            .debug_selector(move || read_selector)
                            .flex_none()
                            .child(
                                Label::new(read_ago(newest.read.read_at, now))
                                    .size(LabelSize::XSmall)
                                    .color(Color::Placeholder),
                            )
                            .tooltip(Tooltip::text(read_tooltip)),
                    ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .when(is_dimmed, |figures| figures.opacity(DIMMED_OPACITY))
                    .child(render_limit_windows(&key, &entry.windows, now, cx))
                    .children(limit_resets)
                    .children(extra_usage),
            )
            .into_any_element()
    }
}

/// Which machine read the account and when (topic 4 A): "Read on devbox1 at 14:05", with the
/// day when it wasn't today.
pub(super) fn read_tooltip(machine: &str, read_at: SystemTime) -> String {
    let read_at = DateTime::<Local>::from(read_at);
    let format = if read_at.date_naive() == Local::now().date_naive() {
        "%H:%M"
    } else {
        "%b %-d, %H:%M"
    };
    format!("Read on {machine} at {}", read_at.format(format))
}
