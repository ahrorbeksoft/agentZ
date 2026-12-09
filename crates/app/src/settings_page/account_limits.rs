//! An account card's limits: its windows (a tab per pool), its limit resets with Use Reset,
//! and what it says once the account is at its limit.

use std::collections::HashSet;
use std::time::SystemTime;

use agentz_protocol::Request;
use agentz_protocol::accounts::{AccountChange, AccountId, AccountStatus, AtLimit, LimitWindow};
use agentz_protocol::agents::AgentId;
use gpui::{AnyElement, Context, Window};
use ui::{
    ContextMenu, DropdownMenu, ToggleButtonGroup, ToggleButtonGroupStyle, ToggleButtonSimple,
    prelude::*,
};
use util::ResultExt as _;

use super::account_card::render_check_entry;
use super::account_entries::account_selector;
use super::agent_panel::AgentPanel;
use super::rows::on_page;
use super::{AVATAR_SIZE, SettingsPage, SettingsPageEvent};
use crate::confirm_dialog::ConfirmRequest;
use crate::settings_page::rows::SettingsSelect as _;
use crate::usage_limits::render_limit_windows;

impl SettingsPage {
    /// The account's windows. An account with pools of limits has a tab for each over them.
    pub(super) fn render_limits(
        &self,
        selector: &str,
        account: Option<AccountId>,
        status: &AccountStatus,
        tab: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let now = SystemTime::now();
        let Some(pool) = &status.pool else {
            return render_limit_windows(selector, &status.windows, now, cx);
        };
        let mut tabs: Vec<(SharedString, &[LimitWindow])> =
            vec![(pool.clone().into(), &status.windows)];
        tabs.extend(
            status
                .other_pools
                .iter()
                .map(|pool| (pool.label.clone().into(), &pool.windows[..])),
        );
        let tab = tab.min(tabs.len() - 1);
        let shown = if tab == 0 {
            render_limit_windows(selector, tabs[tab].1, now, cx)
        } else {
            render_limit_windows(&format!("{selector}-{tab}"), tabs[tab].1, now, cx)
        };
        let buttons: Vec<ToggleButtonSimple> = tabs
            .iter()
            .enumerate()
            .map(|(index, (label, _))| {
                ToggleButtonSimple::new(
                    label.clone(),
                    cx.listener(move |this, _, _, cx| {
                        if let Some(panel) = this.agent_panel_mut() {
                            panel.limit_tabs.insert(account, index);
                            cx.notify();
                        }
                    }),
                )
            })
            .collect();
        let id = format!("limit-tabs-{selector}");
        v_flex()
            .gap_3()
            .children(render_limit_tabs(id, buttons, tab))
            .child(shown)
            .into_any_element()
    }

    /// The card's Use Reset, which asks first: a reset can't be given back.
    pub(super) fn confirm_limit_reset(
        &mut self,
        account: Option<AccountId>,
        name: &str,
        agent_name: &str,
        status: &AccountStatus,
        cx: &mut Context<Self>,
    ) {
        let page = cx.weak_entity();
        let request = ConfirmRequest::use_limit_reset(name, agent_name, status, move |_, cx| {
            page.update(cx, |page, cx| page.use_limit_reset(account, cx))
                .log_err();
        });
        cx.emit(SettingsPageEvent::Confirm(request));
    }

    fn use_limit_reset(&mut self, account: Option<AccountId>, cx: &mut Context<Self>) {
        self.send_pending_account_request(
            account,
            |agent_id| Request::UseLimitReset { agent_id, account },
            |panel| &mut panel.using_limit_reset,
            "Couldn't use the limit reset",
            cx,
        );
    }

    /// An account's request that its card shows on its way (in `pending`), once at a time.
    fn send_pending_account_request(
        &mut self,
        account: Option<AccountId>,
        request: impl FnOnce(AgentId) -> Request,
        pending: fn(&mut AgentPanel) -> &mut HashSet<Option<AccountId>>,
        failure: &'static str,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.agent_panel_mut() else {
            return;
        };
        if !pending(panel).insert(account) {
            return;
        }
        panel.account_error = None;
        let agent_id = panel.agent_id.clone();
        let response = panel.client(cx).read(cx).request(request(agent_id.clone()));
        cx.spawn(async move |this, cx| {
            let result = response.await;
            this.update(cx, |this, cx| {
                let Some(panel) = this
                    .agent_panel_mut()
                    .filter(|panel| panel.agent_id == agent_id)
                else {
                    return;
                };
                pending(panel).remove(&account);
                if let Err(error) = result {
                    panel.account_error = Some(format!("{failure}: {error:#}").into());
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
        cx.notify();
    }

    /// "When a limit is reached": what every thread on the account does, Stop or Continue at
    /// reset, with what each means in the menu.
    pub(super) fn render_at_limit(
        &self,
        account: Option<AccountId>,
        current: AtLimit,
        title: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        const CHOICES: [(AtLimit, &str, &str); 2] = [
            (AtLimit::Stop, "Stop", "The thread waits for you."),
            (
                AtLimit::ContinueAtReset,
                "Continue at reset",
                "agentZ sends “Continue.” when the limit resets.",
            ),
        ];
        let label = CHOICES
            .iter()
            .find(|(choice, ..)| *choice == current)
            .map_or("Stop", |(_, name, _)| *name);
        let selector = account_selector(account);
        let page = cx.weak_entity();
        let menu = ContextMenu::build(window, cx, {
            let selector = selector.clone();
            move |mut menu, _, _| {
                for (choice, name, description) in CHOICES {
                    let selector = format!("at-limit-{selector}-{choice:?}");
                    menu = menu.custom_entry(
                        move |_, _| {
                            let selector = selector.clone();
                            v_flex()
                                .w(px(260.))
                                .debug_selector(move || selector)
                                .child(render_check_entry(name, choice == current))
                                .child(
                                    Label::new(description)
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                )
                                .into_any_element()
                        },
                        on_page(&page, move |page, _, cx| {
                            page.update_account(account, AccountChange::SetAtLimit(choice), cx)
                        }),
                    );
                }
                menu
            }
        });
        let id = format!("at-limit-{selector}");
        render_card_setting(
            title,
            div()
                .debug_selector({
                    let id = id.clone();
                    move || id
                })
                .child(DropdownMenu::new(SharedString::from(id), label, menu).settings_select())
                .into_any_element(),
        )
    }
}

/// A card's tabs over its limits: two or three, as `ToggleButtonGroup` takes a fixed number.
fn render_limit_tabs(
    id: String,
    buttons: Vec<ToggleButtonSimple>,
    selected: usize,
) -> Option<AnyElement> {
    fn group<const COUNT: usize>(
        id: String,
        buttons: [ToggleButtonSimple; COUNT],
        selected: usize,
    ) -> AnyElement {
        let selector = id.clone();
        // As wide as its tabs, rather than the card.
        h_flex()
            .child(
                div().debug_selector(move || selector).child(
                    ToggleButtonGroup::single_row(id, buttons)
                        .style(ToggleButtonGroupStyle::Outlined)
                        .label_size(LabelSize::Small)
                        .auto_width()
                        .selected_index(selected),
                ),
            )
            .into_any_element()
    }
    match buttons.len() {
        2 => Some(group::<2>(id, buttons.try_into().ok()?, selected)),
        3 => Some(group::<3>(id, buttons.try_into().ok()?, selected)),
        4 => Some(group::<4>(id, buttons.try_into().ok()?, selected)),
        _ => None,
    }
}

/// A setting under an account card's hairline, in the body's size so it doesn't read as a
/// heading: its name, and its menu at the right. It lines up with the limits, past the avatar.
fn render_card_setting(title: impl Into<SharedString>, control: AnyElement) -> AnyElement {
    h_flex()
        .pl(px(16.) + AVATAR_SIZE + px(12.))
        .pr_4()
        .py(px(4.))
        .gap_6()
        .justify_between()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Label::new(title.into()).size(LabelSize::Small)),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}
