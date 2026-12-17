//! An account row's hover card in the Usage sheet (`design/composer-subthreads` topic 13 A:
//! "Credits and resets go in the row's hover card"): the account, its machines and when it
//! was read, then its limit resets with Use Reset and its usage credits with Manage ↗. It's a
//! hoverable tooltip, so the mouse can move into it for its buttons, and it reads the account
//! anew each time the sheet changes, so Use Reset shows while it's on its way.

use std::time::SystemTime;

use agentz_protocol::agents::AgentId;
use chrono::{DateTime, Local};
use gpui::{Context, Subscription, WeakEntity, Window};
use ui::{prelude::*, tooltip_container};
use util::ResultExt as _;

use super::UsageView;
use super::rows::{account_detail, machine_tags};
use crate::machines::Machines;
use crate::settings_page::{read_ago, render_entry_avatar};
use crate::usage_limits::{render_extra_usage, render_limit_resets};

const CARD_WIDTH: Pixels = px(360.);

pub(super) struct AccountHoverCard {
    view: WeakEntity<UsageView>,
    agent: AgentId,
    /// [`super::accounts::UsageAccount::key`].
    account: String,
    _observe: Option<Subscription>,
}

impl AccountHoverCard {
    pub(super) fn new(
        view: WeakEntity<UsageView>,
        agent: AgentId,
        account: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let observe = view
            .upgrade()
            .map(|view| cx.observe(&view, |_, _, cx| cx.notify()));
        Self {
            view,
            agent,
            account,
            _observe: observe,
        }
    }
}

impl Render for AccountHoverCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(view) = self.view.upgrade() else {
            return div().into_any_element();
        };
        let agents = view.read(cx).usage_agents(cx);
        let Some((agent, account)) = agents
            .iter()
            .filter(|agent| agent.id == self.agent)
            .find_map(|agent| {
                let account = agent
                    .accounts
                    .iter()
                    .find(|account| account.key == self.account)?;
                Some((agent, account))
            })
        else {
            return div().into_any_element();
        };
        let now = crate::clock::now();
        let key = format!("usage-{}", account.key);
        let entry = &account.entry;
        let newest = account.newest_copy();
        let status = &newest.read.status;
        let read_by = Machines::global(cx).read(cx).label(newest.machine, cx);
        // "Read 2m ago on devbox1 at 14:05".
        let read = format!(
            "{} {}",
            read_ago(newest.read.read_at, now).replacen("read", "Read", 1),
            read_tooltip(&read_by, newest.read.read_at)
        );
        let detail = account_detail(account);

        let limit_resets = status.limit_resets.map(|resets| {
            let using = view.read(cx).using_resets.contains(&(
                newest.machine,
                agent.id.clone(),
                newest.account,
            ));
            let (agent_id, agent_name) = (agent.id.clone(), agent.name.clone());
            let (name, copy) = (entry.name.clone(), newest.clone());
            let view = self.view.clone();
            render_limit_resets(
                &key,
                IconName::Ticket,
                resets,
                using,
                now,
                move |_, _, cx| {
                    view.update(cx, |view, cx| {
                        view.confirm_limit_reset(
                            agent_id.clone(),
                            &agent_name,
                            &name,
                            copy.clone(),
                            cx,
                        )
                    })
                    .log_err();
                },
            )
        });
        let extra_usage = status
            .extra_usage
            .as_ref()
            .map(|extra_usage| render_extra_usage(&key, extra_usage, agent.usage_page.clone()));
        let read_selector = format!("{key}-read");
        let selector = format!("{key}-card");
        let has_more = limit_resets.is_some() || extra_usage.is_some();
        let border = cx.theme().colors().border;
        tooltip_container(cx, |container, cx| {
            container.child(
                v_flex()
                    .debug_selector(move || selector)
                    .w(CARD_WIDTH)
                    .py_1()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(render_entry_avatar(entry, px(22.), cx))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        Label::new(crate::privacy::mask_emails_in(&entry.name, cx))
                                            .truncate(),
                                    )
                                    .when(!detail.is_empty(), |name| {
                                        name.child(
                                            Label::new(crate::privacy::mask_emails_in(&detail, cx))
                                                .size(LabelSize::Small)
                                                .color(Color::Muted)
                                                .truncate(),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .children(machine_tags(account.machines(), cx)),
                    )
                    .child(
                        div()
                            .debug_selector(move || read_selector)
                            .child(Label::new(read).size(LabelSize::Small).color(Color::Muted)),
                    )
                    .when(has_more, |card| {
                        card.child(
                            v_flex()
                                .pt_2()
                                .gap_2()
                                .border_t_1()
                                .border_color(border)
                                .children(limit_resets)
                                .children(extra_usage),
                        )
                    }),
            )
        })
        .into_any_element()
    }
}

/// Which machine read the account and when (`design/usage-stats` topic 4 A): "on devbox1 at
/// 14:05", with the day when it wasn't today.
pub(super) fn read_tooltip(machine: &str, read_at: SystemTime) -> String {
    let read_at = DateTime::<Local>::from(read_at);
    let format = if read_at.date_naive() == Local::now().date_naive() {
        "%H:%M"
    } else {
        "%b %-d, %H:%M"
    };
    format!("on {machine} at {}", read_at.format(format))
}
