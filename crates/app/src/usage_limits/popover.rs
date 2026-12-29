//! The usage popover, as OpenUsage's card (`design/usage-panel-2`, topic 6 C): the account's
//! header with its plan and the usage page; segmented pool tabs for an account with several
//! pools (`design/model-picker-4`, topic 5 B), a red dot on any used up; one 24 px row a window
//! (label, bar, value, and its reset lane, "↻ 3d 4h") drawn as the panel's rows are, the pace
//! note only under a row off pace, in its bar's tone; limit resets and extra usage; and a footer saying when it
//! was read, with Refresh.

use std::rc::Rc;
use std::time::{Duration, SystemTime};

use agentz_protocol::Request;
use agentz_protocol::accounts::{AccountId, LimitWindow, used_up_window};
use agentz_protocol::agents::AgentId;
use gpui::{
    AnyElement, App, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, Subscription, Task,
};
use ui::{Tooltip, prelude::*};

use crate::quick_loading::ask_again_icon;
use crate::server_client::ServerClient;
use crate::settings_page::{account_entry, render_entry_avatar};
use crate::times::format_ago;

use super::meter::{MeterState, meter_state, render_meter_bar};
use super::model_limits::{Pool, pool_short_name, pools, usage_tone};
use super::refresh::UsageRefresh;
use super::{format_short_resets_in, pace, pace_note, render_extra_usage, render_limit_resets};

/// OpenUsage's card, about half as tall as the two-line rows were.
const POPOVER_WIDTH: Pixels = px(320.);
/// Zed's popovers' corners.
const POPOVER_RADIUS: Pixels = px(10.);
/// OpenUsage's `DashboardMetricRow`.
const WINDOW_ROW_HEIGHT: Pixels = px(24.);
/// The pace note's line under a row off pace.
const NOTE_HEIGHT: Pixels = px(16.);
/// The value column fits "100%", the reset lane "↻ 23h 59m".
const VALUE_WIDTH: Pixels = px(34.);
const RESET_WIDTH: f32 = 58.;
const PADDING: Pixels = px(12.);
/// The reset lane's, the pace note's and the footer's 11 px.
const SMALL_TEXT: f32 = 11.;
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
    /// What Refresh does in place of asking the server itself: the thread panel's, which
    /// turns the section's spinner till the read is in.
    on_refresh: Option<Rc<dyn Fn(&mut App)>>,
    /// The read Refresh asked for, until it's in, while its ↻ turns.
    refresh: Option<UsageRefresh>,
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
            on_refresh: None,
            refresh: None,
            focus_handle,
            _subscription: subscription,
            _tick: tick,
        }
    }

    pub(crate) fn on_refresh(mut self, on_refresh: Rc<dyn Fn(&mut App)>) -> Self {
        self.on_refresh = Some(on_refresh);
        self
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

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.refresh = Some(UsageRefresh::new(
            &self.client,
            self.agent_id.clone(),
            self.account,
            |this, cx| {
                this.refresh = None;
                cx.notify();
            },
            cx,
        ));
        if let Some(on_refresh) = self.on_refresh.clone() {
            on_refresh(cx);
        } else {
            let request = Request::RefreshUsage {
                agent_id: self.agent_id.clone(),
                account: self.account,
            };
            self.client.read(cx).send(request, cx);
        }
        cx.notify();
    }

    /// OpenUsage's `PopoverFooter`: when the account was read, and Refresh.
    fn render_footer(
        &self,
        read_at: Option<SystemTime>,
        now: SystemTime,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_refreshing = self.refresh.is_some();
        let read = read_at.map(|read_at| format!("Updated {}", format_ago(read_at, now)));
        h_flex()
            .debug_selector(|| "usage-gauge-footer".into())
            .h(px(32.))
            .pl(PADDING)
            .pr(px(8.))
            .border_t_1()
            .border_color(cx.theme().colors().border)
            .gap_2()
            .children(read.map(|read| {
                Label::new(read)
                    .size(LabelSize::Custom(rems_from_px(SMALL_TEXT)))
                    .color(Color::Placeholder)
            }))
            .child(div().flex_1())
            .child(
                div()
                    .debug_selector(move || {
                        if is_refreshing {
                            "usage-gauge-refreshing".into()
                        } else {
                            "usage-gauge-refresh".into()
                        }
                    })
                    .child(
                        Button::new("usage-gauge-refresh", "Refresh")
                            .style(ButtonStyle::Subtle)
                            .label_size(LabelSize::Small)
                            .color(Color::Muted)
                            .start_icon(ask_again_icon(IconSize::XSmall, is_refreshing))
                            .disabled(is_refreshing)
                            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                    ),
            )
            .into_any_element()
    }
}

impl Render for UsagePopover {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = crate::clock::now();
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
            div()
                .flex_none()
                .debug_selector(|| "usage-gauge-page".into())
                .child(
                    IconButton::new("usage-gauge-page", IconName::ArrowUpRight)
                        .icon_size(IconSize::XSmall)
                        .tooltip(Tooltip::text("Usage"))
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
            .px(PADDING)
            .pt(px(10.))
            .pb(px(8.))
            .gap_2()
            .child(
                div()
                    .flex_none()
                    .child(render_entry_avatar(&entry, px(18.), cx)),
            )
            .child(
                div().min_w_0().child(crate::privacy::blur_if_email(
                    format!("usage-popover-{}-{:?}", self.agent_id.0, self.account),
                    &entry.name,
                    Label::new(entry.name.clone())
                        .size(LabelSize::Custom(rems_from_px(13_f32)))
                        .weight(FontWeight::SEMIBOLD)
                        .truncate(),
                    cx,
                )),
            )
            .children(entry.plan.clone().map(|plan| {
                div()
                    .debug_selector(|| "usage-gauge-plan".into())
                    .flex_none()
                    .px(px(6.))
                    .py(px(1.))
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
            .rounded(POPOVER_RADIUS)
            .border_color(border)
            .overflow_hidden()
            .w(POPOVER_WIDTH)
            .child(header)
            .children(pool_tabs.map(|tabs| div().px(PADDING).pb(px(6.)).child(tabs)))
            .child(div().px(PADDING).pb(px(6.)).child(render_popover_windows(
                active_windows,
                now,
                cx,
            )))
            .when(has_extras, |popover| {
                popover.child(
                    v_flex()
                        .px(PADDING)
                        .py(px(8.))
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

/// OpenUsage's `DashboardMetricRow`s, in columns so the bars start and end together: a row a
/// window (its label, the panel's bar, what's left, and its reset lane, whose ↻ says what the
/// time is, as in the list of accounts), with the pace note
/// on a line of its own under a row off pace, starting where the bars do. Past its reset a
/// row says so across its bar; a used-up one fades, its reset in red.
pub(super) fn render_popover_windows(
    windows: &[LimitWindow],
    now: SystemTime,
    cx: &App,
) -> AnyElement {
    let cell = || h_flex().h(WINDOW_ROW_HEIGHT).flex_none();
    let note_cell = || div().h(NOTE_HEIGHT).flex_none();
    let notes: Vec<Option<AnyElement>> = windows
        .iter()
        .enumerate()
        .map(|(index, window)| render_pace_note(index, window, now))
        .collect();
    let mut labels = v_flex().flex_none();
    let mut bars = v_flex().flex_1().min_w_0();
    let mut values = v_flex().flex_none().min_w(VALUE_WIDTH).items_end();
    let mut resets = v_flex()
        .flex_none()
        .min_w(rems_from_px(RESET_WIDTH))
        .items_end();
    for ((index, window), note) in windows.iter().enumerate().zip(notes) {
        let state = meter_state(window, now);
        let faded = state == MeterState::UsedUp;
        let selector = format!("limit-gauge-window-{index}");
        labels = labels.child(
            cell().debug_selector(move || selector).child(
                Label::new(window.label.clone())
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .single_line()
                    .when(faded, |label| label.alpha(0.5)),
            ),
        );
        let id = format!("limit-gauge-{index}");
        bars = bars.child(cell().w_full().map(|cell| {
            match state {
                MeterState::Resetting => cell.child(
                    Label::new("Resetting")
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .single_line(),
                ),
                _ => cell.child(
                    render_meter_bar(&id, window, now, false, cx)
                        .when(faded, |bar| bar.opacity(0.5)),
                ),
            }
        }));
        let value_selector = format!("limit-gauge-value-{index}");
        let value = match state {
            MeterState::Left(left) => {
                Some(Label::new(format!("{left}%")).color(usage_tone(window, now).text_color()))
            }
            MeterState::UsedUp => Some(Label::new("0%").color(Color::Muted).alpha(0.5)),
            MeterState::Resetting => None,
        };
        values = values.child(
            cell()
                .debug_selector(move || value_selector)
                .children(value.map(|value| value.size(LabelSize::Small).single_line())),
        );
        let reset_selector = format!("limit-gauge-reset-{index}");
        let lane = format_short_resets_in(window, now).map(|lane| {
            Label::new(lane)
                .size(LabelSize::Custom(rems_from_px(SMALL_TEXT)))
                .single_line()
                .color(if faded {
                    Color::Error
                } else {
                    Color::Placeholder
                })
        });
        resets = resets.child(cell().debug_selector(move || reset_selector).children(lane));
        if let Some(note) = note {
            labels = labels.child(note_cell());
            // Across the bar, value and reset columns, as OpenUsage's `col-span-3`.
            bars = bars.child(
                note_cell().relative().child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .whitespace_nowrap()
                        .child(note),
                ),
            );
            values = values.child(note_cell());
            resets = resets.child(note_cell());
        }
    }
    h_flex()
        .items_start()
        .gap_2()
        .child(labels)
        .child(bars)
        .child(values)
        .child(resets)
        .into_any_element()
}

/// `Runs out in 9h 12m` or `~4% spare` in the bar's tone, under a row off pace.
fn render_pace_note(index: usize, window: &LimitWindow, now: SystemTime) -> Option<AnyElement> {
    let note = pace_note(pace(window, now)?)?;
    let selector = format!("limit-gauge-pace-{index}");
    Some(
        div()
            .debug_selector(move || selector)
            .child(
                Label::new(note)
                    .size(LabelSize::Custom(rems_from_px(SMALL_TEXT)))
                    .color(usage_tone(window, now).text_color())
                    .single_line(),
            )
            .into_any_element(),
    )
}
