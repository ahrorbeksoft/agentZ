//! The panel's Usage section, at its foot over the machine's load (`design/usage-panel`,
//! topics 1 to 5 A): a heading naming the thread's account, with a chip naming its pool when
//! it has several, then a 28 px meter for each window that limits the composer's model, with a
//! tick where even spending would be and its reset on hover; a click on one opens the account's
//! windows. Under them, a line for the agent's other accounts, which opens the Usage sheet at
//! the agent, and when a window is used up, Use Reset and Switch Account. With no windows to
//! show, it says why.

use std::time::{Duration, SystemTime};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::Request;
use agentz_protocol::accounts::{AccountId, AgentAccounts, LimitWindow, used_up_window};
use agentz_protocol::agents::AgentId;
use gpui::{Anchor, AnyElement, App, Context, Pixels, Task, Window};
use ui::{ButtonLike, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::OpenUsageAt;
use crate::agent_icons::agent_logo_or;
use crate::model_picker::{current_choice_name, model_and_effort, session_start_options};
use crate::settings_page::{AccountEntry, account_entry, render_entry_avatar};
use crate::sidebar::format_relative_time;
use crate::thread_inspector::{
    METER_LABEL_WIDTH, METER_ROW_HEIGHT, METER_VALUE_WIDTH, foot_column_width, rows,
};
use crate::usage_limits::model_limits::{
    ModelLimits, ModelRef, UsageTone, model_limits, pool_index, pool_short_name, pools, tightest,
    usage_tone,
};
use crate::usage_limits::{
    UsagePopover, format_resets_in, is_resetting, pace, pace_note, pace_projection, reset_time,
};

use super::super::{AgentView, ToggleModelSelector};

/// A read older than this says how old it is in the heading.
const STALE_READ: Duration = Duration::from_secs(15 * 60);
/// How long a Refresh shows "Reading…" at most, for a read that never answers.
const READ_TIMEOUT: Duration = Duration::from_secs(60);

/// A read the panel's Refresh asked for, until the account's read changes.
pub(crate) struct UsageRefresh {
    account: Option<AccountId>,
    /// The account's read as Refresh asked for another.
    read_at: Option<SystemTime>,
    _timeout: Task<()>,
}

/// What the section shows.
enum UsageState {
    /// No windows, and why: "Not reported", "API key · no limits", "Logged out".
    Unknown(&'static str),
    /// The account's first read is on its way.
    Reading,
    Windows {
        limits: ModelLimits,
        /// A Refresh is on its way: the rows show dimmed.
        reading: bool,
    },
}

impl AgentView {
    /// The model the composer's chip shows: its session's, or the one its account would start
    /// on. Its value and name.
    pub(in crate::agent_view) fn panel_model(
        &self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        cx: &App,
    ) -> Option<(String, String)> {
        let start_options;
        let mut options = self.thread.read(cx).config_options();
        if model_and_effort(options).0.is_none() {
            start_options =
                session_start_options(&self.client.read(cx).account_settings(agent_id, account));
            options = &start_options;
        }
        let model = model_and_effort(options).0?;
        let acp::SessionConfigKind::Select(select) = &model.kind else {
            return None;
        };
        Some((
            select.current_value.0.to_string(),
            current_choice_name(model)?.to_string(),
        ))
    }

    /// Refresh, which reads the account's usage again; its rows say "Reading…" till it's in.
    fn refresh_panel_usage(
        &mut self,
        agent_id: AgentId,
        account: Option<AccountId>,
        cx: &mut Context<Self>,
    ) {
        let read_at = self
            .client
            .read(cx)
            .accounts(&agent_id)
            .status(account)
            .map(|read| read.read_at);
        self.client
            .read(cx)
            .send(Request::RefreshUsage { agent_id, account }, cx);
        let timeout = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(READ_TIMEOUT).await;
            this.update(cx, |this, cx| {
                this.usage_refresh = None;
                cx.notify();
            })
            .log_err();
        });
        self.usage_refresh = Some(UsageRefresh {
            account,
            read_at,
            _timeout: timeout,
        });
        cx.notify();
    }

    /// The thread's account's usage for the composer's model.
    pub(super) fn render_panel_usage(
        &self,
        rem_size: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let agent_id = self.agent_id.clone()?;
        // Every agent agentZ runs keeps accounts; one the registry doesn't describe yet is
        // taken to read its usage.
        let reads_usage = self
            .registry
            .read(cx)
            .agent(&agent_id)
            .and_then(|agent| agent.accounts.as_ref())
            .is_none_or(|support| support.reads_usage);
        let account = self.store.read(cx).thread(self.thread_id)?.account;
        let accounts = self.client.read(cx).accounts(&agent_id);
        let entry = account_entry(&accounts, account);
        let read = accounts.status(account).cloned();
        let now = SystemTime::now();
        let model = self.panel_model(&agent_id, account, cx);
        let model = model.as_ref().map(|(id, name)| ModelRef { id, name });
        let reading = self.usage_refresh.as_ref().is_some_and(|refresh| {
            refresh.account == account && refresh.read_at == read.as_ref().map(|read| read.read_at)
        });
        let read_error = account
            .and_then(|id| accounts.account(id))
            .and_then(|account| account.read_error.as_ref());
        let limits = read
            .as_ref()
            .map(|read| model_limits(&read.status, model))
            .filter(|limits| !limits.windows.is_empty());
        let state = if accounts.logged_in(account) == Some(false) {
            UsageState::Unknown("Logged out")
        } else if let Some(limits) = limits {
            UsageState::Windows { limits, reading }
        } else if accounts.logs_in_with_key(account) {
            UsageState::Unknown("API key · no limits")
        } else if reads_usage && (reading || (read.is_none() && read_error.is_none())) {
            UsageState::Reading
        } else {
            UsageState::Unknown("Not reported")
        };
        let multi_account = accounts.listed().len() > 1;
        let stale = read
            .as_ref()
            .map(|read| read.read_at)
            .filter(|read_at| {
                now.duration_since(*read_at)
                    .is_ok_and(|age| age > STALE_READ)
            })
            .map(|read_at| format!("read {} ago", format_relative_time(read_at, now)));
        let pool = match &state {
            UsageState::Windows { limits, .. } => limits.pool.as_ref().map(|pool| (pool, limits)),
            _ => None,
        }
        .map(|(pool, limits)| render_pool_chip(pool, &limits.other_pools, cx));
        let heading = render_heading(&agent_id, &entry, multi_account, stale, pool, cx);
        let mut section = v_flex()
            .debug_selector(|| "panel-usage".into())
            .child(heading);
        match state {
            UsageState::Unknown(reason) => {
                section = section.child(self.render_unknown_row(
                    reason,
                    agent_id.clone(),
                    account,
                    rem_size,
                    cx,
                ));
            }
            UsageState::Reading => {
                section = section.child(render_reading_row(rem_size, cx));
            }
            UsageState::Windows { limits, reading } => {
                let initial_pool = read
                    .as_ref()
                    .map(|read| pool_index(&pools(&read.status), model))
                    .unwrap_or(0);
                section = section.child(self.render_meters(
                    &limits.windows,
                    &agent_id,
                    account,
                    initial_pool,
                    reading,
                    now,
                    rem_size,
                    cx,
                ));
                if let Some(window) = used_up_window(&limits.windows, now) {
                    let has_reset = read
                        .as_ref()
                        .and_then(|read| read.status.limit_resets)
                        .is_some_and(|resets| resets.available > 0);
                    section = section.child(self.render_used_up(
                        window,
                        has_reset,
                        multi_account,
                        agent_id.clone(),
                        account,
                        now,
                        cx,
                    ));
                }
            }
        }
        if multi_account {
            section = section.child(render_other_accounts(
                &agent_id, &accounts, account, model, now, cx,
            ));
        }
        Some(section.into_any_element())
    }

    /// The windows as the machine's load draws its rows, so their bars line up: a column of
    /// labels, of bars and of values, under a row per window that shows its reset on hover and
    /// opens the account's windows.
    #[allow(clippy::too_many_arguments)]
    fn render_meters(
        &self,
        windows: &[LimitWindow],
        agent_id: &AgentId,
        account: Option<AccountId>,
        initial_pool: usize,
        reading: bool,
        now: SystemTime,
        rem_size: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let status = cx.theme().status();
        let cell = || h_flex().h(METER_ROW_HEIGHT).flex_none();
        let ids: Vec<String> = (0..windows.len())
            .map(|index| format!("panel-usage-{index}"))
            .collect();
        let labels = v_flex()
            .min_w(foot_column_width(METER_LABEL_WIDTH, rem_size))
            .flex_none()
            .children(windows.iter().zip(&ids).map(|(window, id)| {
                let selector = format!("{id}-label");
                cell().child(
                    div().debug_selector(move || selector).child(
                        Label::new(window.label.clone())
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .single_line(),
                    ),
                )
            }));
        let bars = v_flex()
            .flex_1()
            .min_w_0()
            .children(windows.iter().zip(&ids).map(|(window, id)| {
                let resetting = is_resetting(window, now);
                let left = if resetting { 0 } else { window.left_percent() };
                let fill = match usage_tone(window, now) {
                    UsageTone::Healthy => status.success,
                    UsageTone::Low => status.warning,
                    UsageTone::Critical => status.error,
                };
                let (track, fill_selector, tick_selector) = (
                    format!("{id}-track"),
                    format!("{id}-fill"),
                    format!("{id}-tick"),
                );
                let time_left = window.time_left(now).filter(|_| !resetting);
                cell().w_full().child(
                    div()
                        .debug_selector(move || track)
                        .relative()
                        .w_full()
                        .h(px(4.))
                        .rounded_full()
                        .bg(colors.element_background)
                        .when(left > 0, |track| {
                            track.child(
                                div()
                                    .debug_selector(move || fill_selector)
                                    .h_full()
                                    .min_w(px(4.))
                                    .rounded_full()
                                    .bg(fill)
                                    .w(gpui::relative(f32::from(left) / 100.)),
                            )
                        })
                        // Where even spending would be now (OpenUsage's pace).
                        .when_some(time_left, |track, share| {
                            track.child(
                                div()
                                    .debug_selector(move || tick_selector)
                                    .absolute()
                                    .top(px(-2.))
                                    .bottom(px(-2.))
                                    .left(gpui::relative(share as f32))
                                    .w(px(1.5))
                                    .bg(colors.text_muted.opacity(0.8)),
                            )
                        }),
                )
            }));
        let values = v_flex()
            .flex_none()
            .min_w(foot_column_width(METER_VALUE_WIDTH, rem_size))
            .items_end()
            .children(windows.iter().zip(&ids).map(|(window, id)| {
                let selector = format!("{id}-value");
                let used_up = window.left_percent() == 0 && !is_resetting(window, now);
                let (text, color): (SharedString, Color) = if reading {
                    ("Reading…".into(), Color::Muted)
                } else if used_up {
                    ("Used up".into(), Color::Error)
                } else {
                    (
                        format!("{}%", window.left_percent()).into(),
                        Color::Custom(rows::row_text(cx)),
                    )
                };
                cell().debug_selector(move || selector).child(
                    Label::new(text)
                        .size(LabelSize::Small)
                        .single_line()
                        .color(color),
                )
            }));
        // Under the columns, which take no mouse, so hovering anywhere in a row lights it,
        // shows its reset and opens the account's windows.
        let usage_page = self
            .registry
            .read(cx)
            .agent(agent_id)
            .and_then(|agent| agent.accounts.as_ref())
            .and_then(|support| support.usage_page.clone());
        let limit_reset = self.limit_reset_action(agent_id.clone(), account, cx);
        let client = self.client.clone();
        let hover_rows = v_flex()
            .absolute()
            .inset_0()
            .children(windows.iter().zip(&ids).map(|(window, id)| {
                let tooltip = window_tooltip(window, now);
                let (client, agent_id, usage_page, limit_reset) = (
                    client.clone(),
                    agent_id.clone(),
                    usage_page.clone(),
                    limit_reset.clone(),
                );
                let selector = id.clone();
                div().debug_selector(move || selector).child(
                    PopoverMenu::new(SharedString::from(format!("{id}-menu")))
                        .full_width(true)
                        .trigger_with_tooltip(
                            ButtonLike::new(SharedString::from(id.clone()))
                                .style(ButtonStyle::Subtle)
                                .height(METER_ROW_HEIGHT.into())
                                .full_width(),
                            move |window, cx| {
                                let lines = tooltip.clone();
                                Tooltip::element(move |_, _| {
                                    v_flex()
                                        .gap_0p5()
                                        .children(lines.iter().enumerate().map(|(index, line)| {
                                            Label::new(line.clone())
                                                .size(LabelSize::Small)
                                                .when(index > 0, |label| label.color(Color::Muted))
                                        }))
                                        .into_any_element()
                                })(window, cx)
                            },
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
                        .anchor(Anchor::BottomRight)
                        .offset(gpui::point(px(0.), px(-4.))),
                )
            }));
        div()
            .relative()
            .child(hover_rows)
            .child(
                h_flex()
                    // Inset as the row's button pads it, so the bars line up with the load's.
                    .px(DynamicSpacing::Base04.rems(cx))
                    .gap_3()
                    .when(reading, |columns| columns.opacity(0.5))
                    .child(labels)
                    .child(bars)
                    .child(values),
            )
            .into_any_element()
    }

    /// No windows to show, and why, with Refresh on hover.
    fn render_unknown_row(
        &self,
        reason: &'static str,
        agent_id: AgentId,
        account: Option<AccountId>,
        rem_size: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .id("panel-usage-unknown")
            .debug_selector(|| "panel-usage-unknown".into())
            .group("panel-usage-unknown")
            .h(METER_ROW_HEIGHT)
            .px(DynamicSpacing::Base04.rems(cx))
            .gap_3()
            .child(usage_label(rem_size))
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(reason)
                        .size(LabelSize::Small)
                        .color(Color::Placeholder)
                        .truncate(),
                ),
            )
            .child(
                div()
                    .debug_selector(|| "panel-usage-refresh".into())
                    .visible_on_hover("panel-usage-unknown")
                    .child(
                        IconButton::new("panel-usage-refresh", IconName::RotateCw)
                            .icon_size(IconSize::XSmall)
                            .icon_color(Color::Muted)
                            .tooltip(Tooltip::text("Refresh"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.refresh_panel_usage(agent_id.clone(), account, cx)
                            })),
                    ),
            )
            .into_any_element()
    }

    /// Under a used-up window: when it resets, and the limit notice's ways on, Use Reset when
    /// the account has one and Switch Account when the agent has others.
    #[allow(clippy::too_many_arguments)]
    fn render_used_up(
        &self,
        window: &LimitWindow,
        has_reset: bool,
        multi_account: bool,
        agent_id: AgentId,
        account: Option<AccountId>,
        now: SystemTime,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let resets = window.resets_at.map(|resets_at| {
            let mut text = format!("Resets {}", reset_time(resets_at, now));
            if let Some(resets_in) = format_resets_in(window, now) {
                text.push_str(&format!(" · {}", resets_in.replace("resets ", "")));
            }
            text
        });
        let using = self.using_limit_reset.is_some();
        let use_reset = has_reset.then(|| {
            div()
                .debug_selector(|| "panel-usage-use-reset".into())
                .child(
                    Button::new(
                        "panel-usage-use-reset",
                        if using { "Using Reset…" } else { "Use Reset" },
                    )
                    .style(ButtonStyle::Outlined)
                    .label_size(LabelSize::Small)
                    .start_icon(Icon::new(IconName::RotateCw).size(IconSize::XSmall))
                    .disabled(using)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.confirm_limit_reset(agent_id.clone(), account, cx)
                    })),
                )
        });
        let switch_account = multi_account.then(|| {
            div()
                .debug_selector(|| "panel-usage-switch-account".into())
                .child(
                    Button::new("panel-usage-switch-account", "Switch Account")
                        .style(ButtonStyle::Outlined)
                        .label_size(LabelSize::Small)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_model_selector(&ToggleModelSelector, window, cx)
                        })),
                )
        });
        v_flex()
            .debug_selector(|| "panel-usage-used-up".into())
            .px(rows::ROW_PADDING)
            .pb_1p5()
            .gap_1()
            .children(resets.map(|resets| {
                Label::new(resets)
                    .size(LabelSize::XSmall)
                    .color(Color::Placeholder)
            }))
            .when(use_reset.is_some() || switch_account.is_some(), |this| {
                this.child(
                    h_flex()
                        .gap_1()
                        .children(use_reset)
                        .children(switch_account),
                )
            })
            .into_any_element()
    }
}

/// The section's heading: the thread's account, by its avatar where the agent has several,
/// how old its read is once it's stale, and the pool's chip.
fn render_heading(
    agent_id: &AgentId,
    entry: &AccountEntry,
    multi_account: bool,
    stale: Option<String>,
    pool: Option<AnyElement>,
    cx: &App,
) -> AnyElement {
    let mark = if multi_account {
        render_entry_avatar(entry, px(14.), cx)
    } else {
        agent_logo_or(agent_id, IconName::Sparkle, Color::Muted, cx)
            .size(IconSize::XSmall)
            .into_any_element()
    };
    h_flex()
        .debug_selector(|| "panel-usage-heading".into())
        .h(METER_ROW_HEIGHT)
        .px(rows::ROW_PADDING)
        .gap_1p5()
        .child(div().flex_none().child(mark))
        .child(
            div().flex_1().min_w_0().child(
                Label::new(entry.name.clone())
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .truncate(),
            ),
        )
        .children(stale.map(|stale| {
            div().debug_selector(|| "panel-usage-stale".into()).child(
                Label::new(stale)
                    .size(LabelSize::XSmall)
                    .color(Color::Placeholder)
                    .single_line(),
            )
        }))
        .children(pool)
        .into_any_element()
}

/// The pool the model spends, in a chip whose tooltip has the account's other pools' numbers.
fn render_pool_chip(pool: &str, others: &[(String, Vec<LimitWindow>)], cx: &App) -> AnyElement {
    let tooltip: Vec<String> = others
        .iter()
        .map(|(label, windows)| {
            std::iter::once(label.clone())
                .chain(
                    windows
                        .iter()
                        .map(|window| format!("{} {}%", window.label, window.left_percent())),
                )
                .collect::<Vec<_>>()
                .join(" · ")
        })
        .collect();
    let tooltip = tooltip.join("\n");
    h_flex()
        .id("panel-usage-pool")
        .debug_selector(|| "panel-usage-pool".into())
        .flex_none()
        .h(px(20.))
        .px(px(7.))
        .rounded(px(5.))
        .border_1()
        .border_color(cx.theme().colors().border)
        .child(
            Label::new(pool_short_name(pool))
                .size(LabelSize::XSmall)
                .color(Color::Muted)
                .single_line(),
        )
        .when(!tooltip.is_empty(), |chip| {
            chip.tooltip(Tooltip::text(tooltip))
        })
        .into_any_element()
}

/// One quiet line for the agent's other accounts, naming the one with the most room for the
/// same model: "2 other accounts · ci-bot 61%". It opens the Usage sheet at the agent.
fn render_other_accounts(
    agent_id: &AgentId,
    accounts: &AgentAccounts,
    account: Option<AccountId>,
    model: Option<ModelRef>,
    now: SystemTime,
    cx: &App,
) -> AnyElement {
    let others: Vec<Option<AccountId>> = accounts
        .listed()
        .into_iter()
        .filter(|other| *other != account)
        .collect();
    let best = others
        .iter()
        .filter(|other| accounts.logged_in(**other) != Some(false))
        .filter_map(|other| {
            let status = &accounts.status(*other)?.status;
            let limits = model_limits(status, model);
            let left = tightest(&limits.windows, now)?.left_percent();
            Some((*other, left))
        })
        .max_by_key(|(_, left)| *left);
    let count = others.len();
    let label = if count == 1 {
        "1 other account".to_string()
    } else {
        format!("{count} other accounts")
    };
    let hover = rows::row_hover(cx);
    let agent_id = agent_id.clone();
    h_flex()
        .id("panel-usage-others")
        .debug_selector(|| "panel-usage-others".into())
        .h(px(24.))
        .mx(DynamicSpacing::Base04.rems(cx))
        .px(rows::ROW_PADDING - DynamicSpacing::Base04.px(cx))
        .gap_1p5()
        .rounded_lg()
        .cursor_pointer()
        .hover(move |row| row.bg(hover))
        .child(
            div().flex_1().min_w_0().child(
                Label::new(label)
                    .size(LabelSize::XSmall)
                    .color(Color::Placeholder)
                    .truncate(),
            ),
        )
        .children(best.map(|(other, left)| {
            let entry = account_entry(accounts, other);
            h_flex()
                .flex_none()
                .gap_1()
                .child(render_entry_avatar(&entry, px(12.), cx))
                .child(
                    Label::new(format!("{} {left}%", entry.name))
                        .size(LabelSize::XSmall)
                        .color(Color::Placeholder)
                        .single_line(),
                )
        }))
        .child(
            Icon::new(IconName::ChevronRight)
                .size(IconSize::XSmall)
                .color(Color::Placeholder),
        )
        .tooltip(Tooltip::text("Open Usage"))
        .on_click(move |_, window: &mut Window, cx| {
            window.dispatch_action(
                Box::new(OpenUsageAt {
                    agent_id: agent_id.clone(),
                }),
                cx,
            )
        })
        .into_any_element()
}

/// The first read on its way: "Usage  Reading…", dimmed.
fn render_reading_row(rem_size: Pixels, cx: &App) -> AnyElement {
    h_flex()
        .debug_selector(|| "panel-usage-reading".into())
        .h(METER_ROW_HEIGHT)
        .px(DynamicSpacing::Base04.rems(cx))
        .gap_3()
        .opacity(0.5)
        .child(usage_label(rem_size))
        .child(
            Label::new("Reading…")
                .size(LabelSize::Small)
                .color(Color::Muted),
        )
        .into_any_element()
}

fn usage_label(rem_size: Pixels) -> impl IntoElement {
    div()
        .min_w(foot_column_width(METER_LABEL_WIDTH, rem_size))
        .flex_none()
        .child(
            Label::new("Usage")
                .size(LabelSize::Small)
                .color(Color::Muted),
        )
}

/// A row's tooltip: what's left, its pace when it's off course, and when it resets.
fn window_tooltip(window: &LimitWindow, now: SystemTime) -> Vec<SharedString> {
    let resetting = is_resetting(window, now);
    let mut lines: Vec<SharedString> = vec![if resetting {
        format!("{}: resetting", window.label).into()
    } else {
        format!("{}: {}% left", window.label, window.left_percent()).into()
    }];
    if let Some(pace) = pace(window, now) {
        lines.push(
            match pace_note(pace) {
                Some(note) => format!("{note} · {}", pace_projection(pace)),
                None => pace_projection(pace),
            }
            .into(),
        );
    }
    if let Some(resets_at) = window.resets_at {
        let mut text = format!("Resets {}", reset_time(resets_at, now));
        if let Some(resets_in) = format_resets_in(window, now).filter(|_| !resetting) {
            text.push_str(&format!(" · {}", resets_in.replace("resets ", "")));
        }
        lines.push(text.into());
    }
    lines
}
