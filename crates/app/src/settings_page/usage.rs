//! Settings › Usage: each agent's accounts in a table of their limit windows, and the timeline
//! of how they've been used.

use std::rc::Rc;
use std::time::SystemTime;

use agentz_protocol::accounts::LimitWindow;
use agentz_protocol::agents::{AgentId, AgentListing};
use gpui::{AnyElement, App, Context, Window};
use ui::prelude::*;
use util::ResultExt as _;

use super::account_entries::{
    AccountEntry, account_entries, account_selector, account_tag, render_entry_avatar,
};
use super::agents_list::counts_as_installed;
use super::{SettingsPage, USAGE_COLUMN_GAP, USAGE_COLUMN_WIDTH, cloud_providers};
use crate::agent_icons::agent_icon;
use crate::usage_limits::{is_resetting, render_limit_cell};
use crate::usage_timeline::{TimelineAgent, UsageTimeline};

impl SettingsPage {
    /// The Usage page's title, and the machine whose agents it shows, as on the Agents page.
    pub(super) fn render_usage_header(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .h(px(28.))
            .gap_4()
            .justify_between()
            .child(Headline::new("Usage").size(HeadlineSize::Small))
            .when(self.machines.read(cx).has_remotes(), |header| {
                header.child(self.render_agents_machine_picker(window, cx))
            })
            .into_any_element()
    }

    /// The Usage page: each agent whose accounts' limits are read, as a table of its accounts
    /// and their windows, then this Mac's cloud accounts.
    pub(super) fn render_usage(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let client = self.agents_client(cx);
        let mut agents: Vec<AgentListing> = self
            .registry(cx)
            .read(cx)
            .agents()
            .iter()
            .filter(|agent| {
                counts_as_installed(&agent.install_state)
                    && agent
                        .accounts
                        .as_ref()
                        .is_some_and(|support| support.reads_usage)
            })
            .cloned()
            .collect();
        agents.sort_by_key(|agent| agent.name().to_lowercase());
        let now = SystemTime::now();
        let mut timeline_agents = Vec::new();
        let mut sections: Vec<AnyElement> = agents
            .iter()
            .filter_map(|agent| {
                let table = UsageTable::new(account_entries(&client.read(cx).accounts(agent.id())));
                if table.rows.is_empty() {
                    return None;
                }
                let section = self.render_usage_agent(agent, &table, now, cx);
                timeline_agents.push(TimelineAgent {
                    id: agent.id().clone(),
                    name: agent.name().clone(),
                    icon: agent_icon(agent.id(), cx),
                    accounts: table.rows,
                });
                Some(section)
            })
            .collect();
        if sections.is_empty() {
            sections.push(
                Label::new("No agent on this machine reports its accounts' limits.")
                    .color(Color::Muted)
                    .into_any_element(),
            );
        } else {
            sections.push(self.render_usage_timeline(&timeline_agents, now, cx));
        }
        sections.extend(cloud_providers::render_cloud_usage(cx));
        sections
    }

    /// Every account's windows side by side, after the tables (subscription timeline round).
    fn render_usage_timeline(
        &self,
        agents: &[TimelineAgent],
        now: SystemTime,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = cx.entity().downgrade();
        let on_zoom = Rc::new(move |zoom, _: &mut Window, cx: &mut App| {
            page.update(cx, |page, cx| {
                page.usage_timeline_zoom = zoom;
                cx.notify();
            })
            .log_err();
        });
        let page = cx.entity().downgrade();
        let on_track_width = Rc::new(move |width, _: &mut Window, cx: &mut App| {
            page.update(cx, |page, cx| {
                page.usage_timeline_width = width;
                cx.notify();
            })
            .log_err();
        });
        let page = cx.entity().downgrade();
        let machine = self.agents_machine;
        let on_open = Rc::new(
            move |agent_id: &AgentId, window: &mut Window, cx: &mut App| {
                page.update(cx, |page, cx| {
                    page.show_agent_accounts(machine, agent_id, window, cx)
                })
                .log_err();
            },
        );
        UsageTimeline {
            agents,
            zoom: self.usage_timeline_zoom,
            track_width: self.usage_timeline_width,
            now,
            on_zoom,
            on_open,
            on_track_width,
        }
        .render(cx)
    }

    /// An agent's card: a column per window, an "All N accounts" row with what's left across
    /// them (t3code's pooled number) when there's more than one, then a row per account.
    fn render_usage_agent(
        &self,
        agent: &AgentListing,
        table: &UsageTable,
        now: SystemTime,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let icon = match agent_icon(agent.id(), cx) {
            Some(markup) => Icon::from_svg_markup(markup),
            None => Icon::new(IconName::Sparkle),
        };
        let count = table.rows.len();
        let agent_key = agent.id().0.to_string();
        let column = |child: Option<AnyElement>| {
            div()
                .w(USAGE_COLUMN_WIDTH)
                .flex_none()
                .min_w_0()
                .children(child)
        };
        let head = h_flex()
            .px_4()
            .py_2()
            .gap(USAGE_COLUMN_GAP)
            .child(
                div().flex_1().min_w_0().child(
                    Label::new("Account")
                        .size(LabelSize::XSmall)
                        .color(Color::Muted),
                ),
            )
            .children(table.columns.iter().map(|label| {
                column(Some(
                    Label::new(label.clone())
                        .size(LabelSize::XSmall)
                        .color(Color::Muted)
                        .truncate()
                        .into_any_element(),
                ))
            }))
            .child(div().w(px(16.)).flex_none());
        let all = (count > 1).then(|| {
            let selector = format!("usage-{agent_key}-all");
            h_flex()
                .debug_selector(move || selector)
                .px_4()
                .py(px(9.))
                .gap(USAGE_COLUMN_GAP)
                .bg(colors.text.opacity(0.02))
                .child(
                    div().flex_1().min_w_0().child(
                        Label::new(format!("All {count} accounts"))
                            .size(LabelSize::Small)
                            .weight(gpui::FontWeight::MEDIUM),
                    ),
                )
                .children((0..table.columns.len()).map(|index| {
                    column(table.pooled(index, now).map(|window| {
                        render_limit_cell(
                            &format!("usage-{agent_key}-all"),
                            index,
                            &window,
                            now,
                            cx,
                        )
                    }))
                }))
                .child(div().w(px(16.)).flex_none())
        });
        let rows: Vec<AnyElement> = table
            .rows
            .iter()
            .map(|entry| self.render_usage_row(agent.id(), table, entry, now, cx))
            .collect();
        let card_selector = format!("usage-{agent_key}");
        v_flex()
            .gap_2p5()
            .child(
                h_flex()
                    .gap_2()
                    .child(icon.size(IconSize::Small).color(Color::Muted))
                    .child(Label::new(agent.name().clone()).weight(gpui::FontWeight::MEDIUM))
                    .when(count > 1, |title| {
                        title.child(
                            Label::new(format!("{count} accounts"))
                                .size(LabelSize::Small)
                                .color(Color::Placeholder),
                        )
                    }),
            )
            .child(
                v_flex()
                    .debug_selector(move || card_selector)
                    .rounded_lg()
                    .border_1()
                    .border_color(colors.border)
                    .overflow_hidden()
                    .child(head)
                    .children(
                        all.into_iter()
                            .map(IntoElement::into_any_element)
                            .chain(rows)
                            .map(|row| div().border_t_1().border_color(colors.border).child(row)),
                    ),
            )
            .into_any_element()
    }

    /// An account's row: its avatar, name and plan, then a cell per window. Clicking it opens
    /// the account on its agent's page.
    fn render_usage_row(
        &self,
        agent_id: &AgentId,
        table: &UsageTable,
        entry: &AccountEntry,
        now: SystemTime,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let key = format!("usage-{}-{}", agent_id.0, account_selector(entry.account));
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
        let machine = self.agents_machine;
        let agent_id = agent_id.clone();
        let selector = key.clone();
        h_flex()
            .id(SharedString::from(key.clone()))
            .debug_selector(move || selector)
            .px_4()
            .py_2()
            .gap(USAGE_COLUMN_GAP)
            .cursor_pointer()
            .hover(|row| row.bg(colors.element_hover))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(render_entry_avatar(entry, px(22.), cx))
                    .child(
                        v_flex()
                            .min_w_0()
                            .gap_px()
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .gap_2()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .child(Label::new(entry.name.clone()).truncate()),
                                    )
                                    .when(entry.account.is_none(), |name| {
                                        name.child(account_tag("External", Color::Muted, cx))
                                    }),
                            )
                            .when(!detail.is_empty(), |column| {
                                column.child(
                                    Label::new(detail)
                                        .size(LabelSize::XSmall)
                                        .color(Color::Muted)
                                        .truncate(),
                                )
                            }),
                    ),
            )
            .children(table.columns.iter().enumerate().map(|(index, label)| {
                div().w(USAGE_COLUMN_WIDTH).flex_none().min_w_0().children(
                    entry
                        .windows
                        .iter()
                        .find(|window| window.label == *label)
                        .map(|window| render_limit_cell(&key, index, window, now, cx)),
                )
            }))
            .child(
                div().w(px(16.)).flex_none().child(
                    Icon::new(IconName::ChevronRight)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                ),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.show_agent_accounts(machine, &agent_id, window, cx)
            }))
            .into_any_element()
    }
}

/// An agent's accounts on the Usage page: a column per window, in the order they first
/// appear, and a row per account with a read, the External one first. Accounts found logged out
/// are left out, their last reads being out of date.
pub(super) struct UsageTable {
    pub(super) columns: Vec<String>,
    pub(super) rows: Vec<AccountEntry>,
}

impl UsageTable {
    pub(super) fn new(entries: Vec<AccountEntry>) -> Self {
        let rows: Vec<AccountEntry> = entries
            .into_iter()
            .filter(|entry| !entry.is_logged_out && !entry.windows.is_empty())
            .collect();
        let mut columns: Vec<String> = Vec::new();
        for window in rows.iter().flat_map(|entry| &entry.windows) {
            if !columns.contains(&window.label) {
                columns.push(window.label.clone());
            }
        }
        Self { columns, rows }
    }

    /// What's left of the column's window across the accounts that have it, each counting the
    /// same whatever its plan, as in t3code. It has no reset or pace of its own. A window past
    /// its reset is left out until it's read again, its percentage being out of date.
    pub(super) fn pooled(&self, column: usize, now: SystemTime) -> Option<LimitWindow> {
        let label = self.columns.get(column)?;
        let used: Vec<f64> = self
            .rows
            .iter()
            .filter_map(|entry| entry.windows.iter().find(|window| window.label == *label))
            .filter(|window| !is_resetting(window, now))
            .map(|window| window.used_percent.clamp(0., 100.))
            .collect();
        (!used.is_empty()).then(|| LimitWindow {
            label: label.clone(),
            used_percent: used.iter().sum::<f64>() / used.len() as f64,
            resets_at: None,
            length: None,
        })
    }
}
