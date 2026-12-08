//! The thread's context and account usage: the context gauge, the account's usage gauge, and
//! the limit reset it offers.

use std::rc::Rc;
use std::time::SystemTime;

use agentz_protocol::accounts::{AccountId, LimitWindow};
use agentz_protocol::agents::AgentId;
use gpui::{Anchor, AnyElement, App, Context, Window};
use ui::{ButtonLike, ContextMenu, ContextMenuEntry, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::usage_limits::{LOW_PERCENT, LimitResetAction, UsagePopover, left_label, shown_window};

use super::AgentView;
use super::format::humanize_token_count;

impl AgentView {
    /// Zed's context ring: how full the agent's context window is, with details on hover.
    pub(super) fn render_context_usage(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let usage = thread.context_usage()?;
        let ratio = if usage.size > 0 {
            usage.used as f32 / usage.size as f32
        } else {
            0.
        };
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
        let progress_color = if ratio >= 0.85 {
            cx.theme().status().warning
        } else {
            cx.theme().colors().text_muted
        };
        let can_compact = thread
            .available_commands()
            .iter()
            .any(|command| command.name == "compact");
        let menu_header =
            SharedString::from(format!("Context {percentage} \u{2022} {used} / {size}"));
        let ring = ui::CircularProgress::new(usage.used as f32, usage.size as f32, px(16.), cx)
            .stroke_width(px(2.))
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
        let agent_id = self.agent_id.as_ref()?;
        let account = self.store.read(cx).thread(self.thread_id)?.account;
        let accounts = self.client.read(cx).accounts(agent_id);
        // Its last read is from before it logged out.
        if accounts.logged_in(account) == Some(false) {
            return None;
        }
        let which = crate::app_settings::AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .usage_window;
        shown_window(
            &accounts.status(account)?.status.windows,
            which,
            SystemTime::now(),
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

    /// Beside the agent, what's left of the window the usage setting picks, opening the thread's
    /// account's windows. Only in a workspace pane: elsewhere the thread's panel has it.
    pub(super) fn render_usage_gauge(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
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
                                        .child(
                                            Label::new(format!("{left}%"))
                                                .size(LabelSize::Small)
                                                .color(color),
                                        ),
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

/// What's left of an agent's account at the end of its row in the agent picker, in the account
/// picker's words: yellow once it's low, red once it's used up.
pub(super) fn usage_left_label(window: &LimitWindow, now: SystemTime) -> Label {
    let left = window.left_percent();
    let label = left_label(window, now).size(LabelSize::XSmall);
    if left > 0 && left <= LOW_PERCENT {
        label.color(Color::Warning)
    } else {
        label
    }
}
