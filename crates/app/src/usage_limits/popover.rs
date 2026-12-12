//! The usage popover (`design/model-picker-4`, topics 5 B & 6 A): separated account header with
//! avatar, email and plan pill; segmented pool tabs for multi-pool accounts (with a red dot on
//! any used-up pool); spacious 2-line window rows with full-width 6 px pace bars and a single
//! reset + pace meta line; limit resets and extra usage above a 38 px hairline footer with
//! Refresh.

use std::rc::Rc;
use std::time::{Duration, SystemTime};

use agentz_protocol::Request;
use agentz_protocol::accounts::{AccountId, LimitWindow, used_up_window};
use agentz_protocol::agents::AgentId;
use gpui::{
    AnyElement, App, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, Subscription, Task,
};
use ui::prelude::*;

use crate::server_client::ServerClient;
use crate::settings_page::{account_entry, render_entry_avatar};
use crate::sidebar::format_relative_time;

use super::model_limits::{Pool, pool_short_name, pools};
use super::{
    capitalize, format_resets_in, is_resetting, pace, render_bar, render_extra_usage,
    render_limit_resets, render_pace_note,
};

const POPOVER_WIDTH: Pixels = px(348.);
/// How often the popover redraws, so its countdowns and "Read 2m ago" move on.
const POPOVER_TICK: Duration = Duration::from_secs(5);

/// What the composer's usage gauge and the thread panel's usage rows open: the thread's account,
/// its plan, its pools of limit windows, optional usage page link, limit resets / extra usage,
/// and when it was read, with Refresh.
pub(crate) struct UsagePopover {
    client: Entity<ServerClient>,
    agent_id: AgentId,
    /// `None` being the External one.
    account: Option<AccountId>,
    usage_page: Option<String>,
    limit_reset: LimitResetAction,
    active_pool: usize,
    focus_handle: FocusHandle,
    _subscription: Subscription,
    _tick: Task<()>,
}

/// What the popover's Use Reset does: the thread asks first, so it closes the popover for the
/// thread's dialog.
#[derive(Clone)]
pub(crate) struct LimitResetAction {
    pub(crate) using: bool,
    pub(crate) ask: Rc<dyn Fn(&mut Window, &mut App)>,
}

impl EventEmitter<DismissEvent> for UsagePopover {}

impl Focusable for UsagePopover {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl UsagePopover {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        client: Entity<ServerClient>,
        agent_id: AgentId,
        account: Option<AccountId>,
        usage_page: Option<String>,
        limit_reset: LimitResetAction,
        initial_pool: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        // A read that lands while it's open shows in it.
        let subscription = cx.observe(&client, |_, _, cx| cx.notify());
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POPOVER_TICK).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        Self {
            client,
            agent_id,
            account,
            usage_page,
            limit_reset,
            active_pool: initial_pool,
            focus_handle,
            _subscription: subscription,
            _tick: tick,
        }
    }

    /// Segmented pool tab switcher shown only when an account has multiple pools. A subtle red
    /// dot flags any pool that currently has a used-up window.
    fn render_pool_tabs(
        &self,
        account_pools: &[Pool<'_>],
        active_pool: usize,
        now: SystemTime,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let error_color = cx.theme().status().error;
        let track_bg = colors.surface_background;
        let active_bg = colors.elevated_surface_background;
        let active_border = colors.border;
        let hover_bg = colors.ghost_element_hover;

        h_flex()
            .debug_selector(|| "usage-gauge-pool-tabs".into())
            .gap(px(4.))
            .p(px(3.))
            .rounded(px(9.))
            .bg(track_bg)
            .children(account_pools.iter().enumerate().map(|(index, pool)| {
                let is_active = index == active_pool;
                let is_used_up = used_up_window(pool.windows, now).is_some();
                let label = pool_tab_label(pool.label);
                let tab_id = SharedString::from(format!("usage-gauge-pool-tab-{index}"));
                let tab_selector = format!("usage-gauge-pool-tab-{index}");
                h_flex()
                    .id(tab_id)
                    .debug_selector(move || tab_selector)
                    .flex_1()
                    .min_w_0()
                    .h(px(28.))
                    .px(px(8.))
                    .gap(px(6.))
                    .justify_center()
                    .rounded(px(7.))
                    .cursor_pointer()
                    .when(is_active, |tab| {
                        tab.bg(active_bg).border_1().border_color(active_border)
                    })
                    .when(!is_active, |tab| tab.hover(move |tab| tab.bg(hover_bg)))
                    .child(
                        Label::new(label)
                            .size(LabelSize::Small)
                            .weight(FontWeight::MEDIUM)
                            .color(if is_active {
                                Color::Default
                            } else {
                                Color::Muted
                            })
                            .truncate(),
                    )
                    .when(is_used_up, |tab| {
                        let dot_selector = format!("usage-gauge-pool-dot-{index}");
                        tab.child(
                            div()
                                .debug_selector(move || dot_selector)
                                .flex_none()
                                .size(px(6.))
                                .rounded_full()
                                .bg(error_color),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.active_pool != index {
                            this.active_pool = index;
                            cx.notify();
                        }
                    }))
            }))
            .into_any_element()
    }

    /// Dedicated 38 px hairline footer: when the account was last read on the left, and a soft
    /// pill Refresh button on the right.
    fn render_footer(
        &self,
        read_at: Option<SystemTime>,
        now: SystemTime,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let pill_bg = colors.text.opacity(0.05);
        let pill_hover = colors.ghost_element_hover;
        let read = read_at.map(
            |read_at| match format_relative_time(read_at, now).as_str() {
                "now" => "Read just now".to_string(),
                ago => format!("Read {ago} ago"),
            },
        );
        h_flex()
            .debug_selector(|| "usage-gauge-footer".into())
            .h(px(38.))
            .pl(px(16.))
            .pr(px(12.))
            .border_t_1()
            .border_color(colors.border)
            .gap_2()
            .children(read.map(|read| {
                Label::new(read)
                    .size(LabelSize::XSmall)
                    .color(Color::Placeholder)
            }))
            .child(div().flex_1())
            .child(
                h_flex()
                    .id("usage-gauge-refresh")
                    .debug_selector(|| "usage-gauge-refresh".into())
                    .h(px(26.))
                    .px(px(9.))
                    .gap(px(5.))
                    .rounded(px(7.))
                    .bg(pill_bg)
                    .hover(move |button| button.bg(pill_hover))
                    .cursor_pointer()
                    .child(
                        Icon::new(IconName::RotateCw)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .child(
                        Label::new("Refresh")
                            .size(LabelSize::XSmall)
                            .weight(FontWeight::MEDIUM)
                            .color(Color::Muted),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        let request = Request::RefreshUsage {
                            agent_id: this.agent_id.clone(),
                            account: this.account,
                        };
                        this.client.read(cx).send(request, cx);
                    })),
            )
            .into_any_element()
    }
}

impl Render for UsagePopover {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = SystemTime::now();
        let accounts = self.client.read(cx).accounts(&self.agent_id);
        let entry = account_entry(&accounts, self.account);
        let read = accounts.status(self.account);
        let account_pools = read.map(|read| pools(&read.status)).unwrap_or_default();
        let active_pool = self.active_pool.min(account_pools.len().saturating_sub(1));
        let active_windows = account_pools
            .get(active_pool)
            .map(|pool| pool.windows)
            .unwrap_or(&[]);
        let multi_pool = account_pools.len() > 1;
        let read_at = read.map(|read| read.read_at);
        let extra_usage = read.and_then(|read| read.status.extra_usage.as_ref());

        let pool_tabs =
            multi_pool.then(|| self.render_pool_tabs(&account_pools, active_pool, now, cx));
        let footer = self.render_footer(read_at, now, cx);
        let usage_button = self.usage_page.clone().map(|url| {
            div().flex_none().child(
                Button::new("usage-gauge-page", "Usage")
                    .label_size(LabelSize::Small)
                    .color(Color::Muted)
                    .end_icon(
                        Icon::new(IconName::ArrowUpRight)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            )
        });
        let limit_resets = entry.limit_resets.map(|resets| {
            let ask = self.limit_reset.ask.clone();
            render_limit_resets(
                "gauge",
                IconName::RotateCcw,
                resets,
                self.limit_reset.using,
                now,
                cx.listener(move |_, _, window, cx| {
                    cx.emit(DismissEvent);
                    ask(window, cx);
                }),
            )
        });
        let extra_usage_row =
            extra_usage.map(|extra| render_extra_usage("gauge", extra, self.usage_page.clone()));
        let has_extras = limit_resets.is_some() || extra_usage_row.is_some();

        let colors = cx.theme().colors();
        let border = colors.border;
        let plan_pill_bg = colors.text.opacity(0.06);

        let header = h_flex()
            .debug_selector(|| "usage-gauge-header".into())
            .px(px(16.))
            .pt(px(13.))
            .pb(px(11.))
            .gap(px(9.))
            .border_b_1()
            .border_color(border)
            .child(
                div()
                    .flex_none()
                    .child(render_entry_avatar(&entry, px(20.), cx)),
            )
            .child(
                div().min_w_0().child(
                    Label::new(entry.name.clone())
                        .weight(FontWeight::SEMIBOLD)
                        .truncate(),
                ),
            )
            .children(entry.plan.clone().map(|plan| {
                div()
                    .debug_selector(|| "usage-gauge-plan".into())
                    .flex_none()
                    .px(px(7.))
                    .py(px(1.5))
                    .rounded_full()
                    .bg(plan_pill_bg)
                    .child(
                        Label::new(plan)
                            .size(LabelSize::XSmall)
                            .weight(FontWeight::MEDIUM)
                            .color(Color::Placeholder)
                            .single_line(),
                    )
            }))
            .child(div().flex_1())
            .children(usage_button);

        let body = v_flex()
            .px(px(16.))
            .pt(px(12.))
            .pb(px(14.))
            .gap(px(12.))
            .children(pool_tabs)
            .children(
                active_windows
                    .iter()
                    .enumerate()
                    .map(|(index, window)| render_popover_window(index, window, now, cx)),
            );

        v_flex()
            .debug_selector(|| "usage-gauge-popover".into())
            .track_focus(&self.focus_handle)
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            // The composer binds Escape to Cancel, which would stop the turn.
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(DismissEvent)
                }
            }))
            .elevation_3(cx)
            .rounded(px(14.))
            .border_color(border)
            .overflow_hidden()
            .w(POPOVER_WIDTH)
            .child(header)
            .child(body)
            .when(has_extras, |popover| {
                popover.child(
                    v_flex()
                        .px(px(16.))
                        .py(px(10.))
                        .gap_2()
                        .border_t_1()
                        .border_color(border)
                        .children(limit_resets)
                        .children(extra_usage_row),
                )
            })
            .child(footer)
    }
}

/// Clean short label for a pool tab: keeps compact names like "Gemini Models" and shortens
/// multi-word labels like "Claude and GPT models" into "Claude & GPT".
pub(super) fn pool_tab_label(label: Option<&str>) -> String {
    match label {
        Some(label) if !label.is_empty() => {
            if label.split_whitespace().count() <= 2 {
                label.to_string()
            } else {
                pool_short_name(label)
            }
        }
        _ => "Default".to_string(),
    }
}

/// A spacious 2-line window block inside `UsagePopover`:
/// - Line 1: window label on the left, bold `100% left` / red `Used up` / `Resetting` on the right.
/// - Full-width 6 px rounded progress bar with vertical pace tick and hover tooltip.
/// - Line 2: quiet `Resets in …` / `Resetting` on the left, pace note right-aligned on the same row.
fn render_popover_window(
    index: usize,
    window: &LimitWindow,
    now: SystemTime,
    cx: &App,
) -> AnyElement {
    let left = window.left_percent();
    let resetting = is_resetting(window, now);
    let value = if resetting {
        Label::new("Resetting")
            .size(LabelSize::Small)
            .weight(FontWeight::SEMIBOLD)
            .color(Color::Muted)
    } else if left == 0 {
        Label::new("Used up")
            .size(LabelSize::Small)
            .weight(FontWeight::SEMIBOLD)
            .color(Color::Error)
    } else {
        Label::new(format!("{left}% left"))
            .size(LabelSize::Small)
            .weight(FontWeight::SEMIBOLD)
    };
    let resets = format_resets_in(window, now).map(|text| capitalize(&text));
    let note = pace(window, now).and_then(|pace| render_pace_note("gauge", index, pace));
    let has_meta = resets.is_some() || note.is_some();
    let selector = format!("limit-gauge-window-{index}");
    let reset_selector = format!("limit-gauge-reset-{index}");

    v_flex()
        .debug_selector(move || selector)
        .gap(px(4.))
        .child(
            h_flex()
                .w_full()
                .gap_2()
                .items_baseline()
                .child(
                    div().flex_1().min_w_0().child(
                        Label::new(window.label.clone())
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
                )
                .child(div().flex_none().child(value)),
        )
        // Wrap `render_bar` in `h_flex().w_full()` so its internal `.flex_1()` expands horizontally.
        .child(
            h_flex()
                .w_full()
                .child(render_bar("gauge", index, window, now, px(6.), cx)),
        )
        .when(has_meta, |block| {
            block.child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .children(resets.map(|text| {
                        div().debug_selector(move || reset_selector).child(
                            Label::new(text)
                                .size(LabelSize::XSmall)
                                .color(Color::Placeholder),
                        )
                    }))
                    .child(div().flex_1())
                    .children(note),
            )
        })
        .into_any_element()
}
