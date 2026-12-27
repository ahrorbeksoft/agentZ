//! The thread's account usage: the account's usage gauge, and the limit reset it offers.

use std::rc::Rc;

use agentz_protocol::accounts::{AccountId, LimitWindow};
use agentz_protocol::agents::AgentId;
use gpui::{Anchor, AnyElement, App, Context};
use ui::{ButtonLike, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::usage_limits::model_limits::{ModelRef, pool_index, pools};
use crate::usage_limits::{LOW_PERCENT, LimitResetAction, UsagePopover, shown_window};

use super::AgentView;
use super::composer::control_label;

impl AgentView {
    /// The thread's account's window the composer's gauge shows, as the usage setting says.
    pub(super) fn gauged_window(&self, cx: &App) -> Option<LimitWindow> {
        let agent_id = self.agent_id.clone()?;
        let account = self.store.read(cx).thread(self.thread_id)?.account;
        self.account_window(&agent_id, account, cx)
    }

    /// An account's window the usage setting picks, for the composer's gauge and the phone
    /// sheet's "{left}% left" rows.
    pub(super) fn account_window(
        &self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        cx: &App,
    ) -> Option<LimitWindow> {
        let accounts = self.client.read(cx).accounts(agent_id);
        // Its last read is from before it logged out, or it's paused and isn't read.
        if accounts.logged_in(account) == Some(false) || accounts.is_paused(account) {
            return None;
        }
        let which = crate::app_settings::AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .usage_window;
        shown_window(
            &accounts.status(account)?.status.windows,
            which,
            crate::clock::now(),
        )
        .cloned()
    }

    /// The usage windows' Use Reset, which asks before using one of the account's limit
    /// resets for this thread.
    pub(super) fn limit_reset_action(
        &self,
        agent_id: AgentId,
        account: Option<AccountId>,
        cx: &Context<Self>,
    ) -> LimitResetAction {
        LimitResetAction {
            using: self.using_limit_reset.is_some(),
            ask: Rc::new({
                let view = cx.weak_entity();
                move |_, cx| {
                    let agent_id = agent_id.clone();
                    view.update(cx, |view, cx| {
                        view.confirm_limit_reset(agent_id, account, cx)
                    })
                    .log_err();
                }
            }),
        }
    }

    /// What's left of the window the usage setting picks, opening the thread's account's
    /// windows: in Workspace mode's status line, and on a phone under the composer. Elsewhere
    /// the thread's panel has it.
    pub(super) fn render_usage_gauge(
        &self,
        is_in_words: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let window = self.gauged_window(cx)?;
        let agent_id = self.agent_id.clone()?;
        let account = self.store.read(cx).thread(self.thread_id)?.account;
        let left = window.left_percent();
        let color = if left == 0 {
            Color::Error
        } else if left <= LOW_PERCENT {
            Color::Warning
        } else {
            Color::Muted
        };
        let tooltip = format!("{}: {left}% left", window.label);
        let usage_page = self
            .registry
            .read(cx)
            .agent(&agent_id)
            .and_then(|agent| agent.accounts.as_ref())
            .and_then(|support| support.usage_page.clone());
        let client = self.client.clone();
        let limit_reset = self.limit_reset_action(agent_id.clone(), account, cx);
        let model = self.panel_model(&agent_id, account, cx);
        let initial_pool = self
            .client
            .read(cx)
            .accounts(&agent_id)
            .status(account)
            .map(|read| {
                let model = model.as_ref().map(|(id, name)| ModelRef { id, name });
                pool_index(&pools(&read.status), model)
            })
            .unwrap_or(0);
        Some(
            div()
                .debug_selector(|| "usage-gauge".into())
                .child(
                    PopoverMenu::new("usage-gauge-menu")
                        .trigger_with_tooltip(
                            ButtonLike::new("usage-gauge")
                                .style(ButtonStyle::Subtle)
                                .size(ButtonSize::Compact)
                                .child(
                                    h_flex()
                                        .gap_0p5()
                                        .child(
                                            Icon::new(IconName::Gauge)
                                                .size(IconSize::XSmall)
                                                .color(color),
                                        )
                                        // The color is on the icon; the label is
                                        // neutral, as the composer's other controls'.
                                        .child(control_label(
                                            if is_in_words {
                                                format!("{left}% left")
                                            } else {
                                                format!("{left}%")
                                            },
                                            true,
                                            cx,
                                        )),
                                ),
                            Tooltip::text(tooltip),
                        )
                        .menu(move |window, cx| {
                            Some(cx.new(|cx| {
                                UsagePopover::new(
                                    client.clone(),
                                    agent_id.clone(),
                                    account,
                                    usage_page.clone(),
                                    limit_reset.clone(),
                                    initial_pool,
                                    window,
                                    cx,
                                )
                            }))
                        })
                        .anchor(Anchor::BottomLeft)
                        .offset(gpui::point(px(0.), px(-4.))),
                )
                .into_any_element(),
        )
    }
}
