//! The thread's context and account usage: the context gauge, the account's usage gauge, and
//! the limit reset it offers.

use std::rc::Rc;

use agentz_protocol::accounts::{AccountId, LimitWindow};
use agentz_protocol::agents::AgentId;
use gpui::{Anchor, AnyElement, App, Context, Window};
use ui::{ButtonLike, ContextMenu, ContextMenuEntry, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::usage_limits::model_limits::{ModelRef, pool_index, pools};
use crate::usage_limits::{LOW_PERCENT, LimitResetAction, UsagePopover, shown_window};

use super::AgentView;
use super::composer::control_label;
use super::format::humanize_token_count;

/// How full the context is before its ring shows: under half full the arc is short and reads
/// as a loading spinner beside Send.
const CONTEXT_RING_FROM: f32 = 0.5;

impl AgentView {
    /// Zed's context ring: how full the agent's context window is, with details on hover.
    pub(super) fn render_context_usage(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let usage = thread.context_usage()?;
        let ratio = crate::thread_inspector::context_ratio(usage.used, usage.size);
        if ratio < CONTEXT_RING_FROM {
            return None;
        }
        let percentage = SharedString::from(format!("{}%", (ratio * 100.).round() as u32));
        let used = SharedString::from(humanize_token_count(usage.used));
        let size = SharedString::from(humanize_token_count(usage.size));
        let cost_label: Option<SharedString> = thread.cost().map(|cost| {
            let precision = if cost.amount > 0. && cost.amount < 0.01 {
                4
            } else {
                2
            };
            format!("{:.precision$} {}", cost.amount, cost.currency).into()
        });
        let progress_color = crate::thread_inspector::context_color(ratio, cx);
        let can_compact = thread
            .available_commands()
            .iter()
            .any(|command| command.name == "compact");
        let menu_header =
            SharedString::from(format!("Context {percentage} \u{2022} {used} / {size}"));
        let ring = ui::CircularProgress::new(usage.used as f32, usage.size as f32, px(16.), cx)
            .stroke_width(px(2.))
            .bg_color(cx.theme().colors().border)
            .progress_color(progress_color);
        let tooltip = move |window: &mut Window, cx: &mut App| {
            let percentage = percentage.clone();
            let used = used.clone();
            let size = size.clone();
            let cost_label = cost_label.clone();
            Tooltip::element(move |_, cx| {
                let separator = Color::Custom(cx.theme().colors().text_disabled.opacity(0.6));
                v_flex()
                    .min_w_40()
                    .child(
                        Label::new("Context")
                            .color(Color::Muted)
                            .size(LabelSize::Small),
                    )
                    .child(
                        h_flex()
                            .gap_0p5()
                            .child(Label::new(percentage.clone()))
                            .child(Label::new("\u{2022}").color(separator).mx_1())
                            .child(Label::new(used.clone()))
                            .child(Label::new("/").color(separator))
                            .child(Label::new(size.clone()).color(Color::Muted)),
                    )
                    .when_some(cost_label.clone(), |this, cost_label| {
                        this.child(
                            v_flex()
                                .mt_1p5()
                                .pt_1p5()
                                .gap_0p5()
                                .border_t_1()
                                .border_color(cx.theme().colors().border)
                                .child(
                                    Label::new("Cost")
                                        .color(Color::Muted)
                                        .size(LabelSize::Small),
                                )
                                .child(Label::new(cost_label)),
                        )
                    })
                    .into_any_element()
            })(window, cx)
        };
        if !can_compact {
            return Some(
                h_flex()
                    .id("context-usage")
                    .debug_selector(|| "context-usage".into())
                    .mt_px()
                    .mr_1()
                    .child(ring)
                    .tooltip(tooltip)
                    .into_any_element(),
            );
        }
        // With the agent's own compact command, the ring opens a menu that sends it.
        let view = cx.weak_entity();
        Some(
            div()
                .debug_selector(|| "context-usage".into())
                .mr_1()
                .child(
                    PopoverMenu::new("context-usage-menu")
                        .trigger_with_tooltip(
                            ButtonLike::new("context-usage")
                                .style(ButtonStyle::Subtle)
                                .size(ButtonSize::Compact)
                                .child(ring),
                            tooltip,
                        )
                        .menu(move |window, cx| {
                            let view = view.clone();
                            let menu_header = menu_header.clone();
                            Some(ContextMenu::build(window, cx, move |menu, _, _| {
                                menu.header(menu_header).item(
                                    ContextMenuEntry::new("Compact Context")
                                        .icon(IconName::Compact)
                                        .icon_color(Color::Muted)
                                        .handler(move |_, cx| {
                                            view.update(cx, |view, cx| view.compact_context(cx))
                                                .log_err();
                                        }),
                                )
                            }))
                        })
                        .anchor(Anchor::BottomRight)
                        .offset(gpui::point(px(0.), px(-4.))),
                )
                .into_any_element(),
        )
    }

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
