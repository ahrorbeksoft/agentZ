//! The panel's Usage section, at its foot over the machine's load (`design/usage-panel`, and
//! `design/usage-panel-2` for how it looks): a heading naming the thread's account, as the
//! rows' title, with how old an old read is, the pool the model spends when the account has
//! several, and a spinner while a Refresh reads it again; then a row for each window that
//! limits the composer's model (`meters`). With no windows to show, it says why (`states`).

mod meters;
mod states;

use std::time::{Duration, SystemTime};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::Request;
use agentz_protocol::accounts::{AccountId, AgentAccounts, LimitWindow};
use agentz_protocol::agents::AgentId;
use gpui::{AnyElement, App, Context, FontWeight, Pixels, Subscription, Task};
use ui::{CommonAnimationExt as _, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::agent_icons::agent_logo_or;
use crate::model_picker::{current_choice_name, model_and_effort, session_start_options};
use crate::settings_page::{AccountEntry, account_entry, render_entry_avatar};
use crate::sidebar::format_relative_time;
use crate::thread_inspector::{METER_ROW_HEIGHT, rows};
use crate::usage_limits::model_limits::{
    ModelLimits, ModelRef, model_limits, pool_index, pool_short_name, pools,
};

use super::super::AgentView;
use states::UsageNote;

/// A read older than this says how old it is in the heading.
const STALE_READ: Duration = Duration::from_secs(15 * 60);
/// How long a Refresh shows its spinner at most, for a read that never answers.
const READ_TIMEOUT: Duration = Duration::from_secs(60);
/// The heading's extras' 11 px.
const EXTRAS_TEXT: f32 = 11.;

/// The section's own state in the thread's view.
#[derive(Default)]
pub(crate) struct PanelUsage {
    refresh: Option<UsageRefresh>,
    /// The window row under the pointer, whose bar draws its projection.
    hovered: Option<usize>,
}

/// A read the panel's Refresh (or Retry) asked for, until it's in.
struct UsageRefresh {
    account: Option<AccountId>,
    _read: Subscription,
    _timeout: Task<()>,
}

/// What the section shows.
enum UsageState {
    /// No windows, and why.
    Note(UsageNote),
    /// The last read failed, and why.
    Failed(SharedString),
    /// The account's first read is on its way.
    FirstRead,
    Windows(ModelLimits),
}

/// The account's read and the error of its last, as a Refresh compares them.
fn read_marks(
    accounts: &AgentAccounts,
    account: Option<AccountId>,
) -> (Option<SystemTime>, Option<String>) {
    let read_at = accounts.status(account).map(|read| read.read_at);
    let error = account
        .and_then(|id| accounts.account(id))
        .and_then(|account| account.read_error.clone());
    (read_at, error)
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
        let shown = self.shown_options(cx);
        let start_options;
        let options = if model_and_effort(&shown).0.is_some() {
            shown.as_ref()
        } else {
            start_options =
                session_start_options(&self.client.read(cx).account_settings(agent_id, account));
            &start_options
        };
        let model = model_and_effort(options).0?;
        let acp::SessionConfigKind::Select(select) = &model.kind else {
            return None;
        };
        Some((
            select.current_value.0.to_string(),
            current_choice_name(model)?.to_string(),
        ))
    }

    /// Refresh or Retry, which reads the account's usage again; the heading's spinner turns
    /// till it's in: a new read, or a failure once the server has cleared the last one's
    /// error to read again.
    fn refresh_panel_usage(
        &mut self,
        agent_id: AgentId,
        account: Option<AccountId>,
        cx: &mut Context<Self>,
    ) {
        let client = self.client.clone();
        let (read_at, error) = read_marks(&client.read(cx).accounts(&agent_id), account);
        let mut cleared = error.is_none();
        client.read(cx).send(
            Request::RefreshUsage {
                agent_id: agent_id.clone(),
                account,
            },
            cx,
        );
        let read = cx.observe(&client, move |this, client, cx| {
            let (read_at_now, error_now) =
                read_marks(&client.read(cx).accounts(&agent_id), account);
            if read_at_now != read_at || (cleared && error_now.is_some()) {
                this.panel_usage.refresh = None;
                cx.notify();
            } else if error_now.is_none() {
                cleared = true;
            }
        });
        let timeout = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(READ_TIMEOUT).await;
            this.update(cx, |this, cx| {
                this.panel_usage.refresh = None;
                cx.notify();
            })
            .log_err();
        });
        self.panel_usage.refresh = Some(UsageRefresh {
            account,
            _read: read,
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
        // A paused account's usage isn't read, so the composer's gauge leaves it out.
        if accounts.is_paused(account) {
            return None;
        }
        let entry = account_entry(&accounts, account);
        let read = accounts.status(account).cloned();
        let now = crate::clock::now();
        let model = self.panel_model(&agent_id, account, cx);
        let model = model.as_ref().map(|(id, name)| ModelRef { id, name });
        let reading = self
            .panel_usage
            .refresh
            .as_ref()
            .is_some_and(|refresh| refresh.account == account);
        let (_, read_error) = read_marks(&accounts, account);
        let limits = read
            .as_ref()
            .map(|read| model_limits(&read.status, model))
            .filter(|limits| !limits.windows.is_empty());
        let state = if accounts.logged_in(account) == Some(false) {
            UsageState::Note(UsageNote::LoggedOut)
        } else if let Some(limits) = limits {
            UsageState::Windows(limits)
        } else if accounts.logs_in_with_key(account) {
            UsageState::Note(UsageNote::ApiKey)
        } else if !reads_usage {
            UsageState::Note(UsageNote::NotReported)
        } else if let Some(error) = read_error {
            UsageState::Failed(error.into())
        } else if read.is_none() {
            UsageState::FirstRead
        } else {
            UsageState::Note(UsageNote::NotReported)
        };
        let multi_account = accounts.listed().len() > 1;
        let stale = read
            .as_ref()
            .map(|read| read.read_at)
            .filter(|read_at| {
                now.duration_since(*read_at)
                    .is_ok_and(|age| age > STALE_READ)
            })
            .map(|read_at| format_relative_time(read_at, now));
        let pool = match &state {
            UsageState::Windows(limits) => limits
                .pool
                .as_ref()
                .map(|pool| render_pool(pool, &limits.other_pools, cx)),
            _ => None,
        };
        let heading = render_heading(&agent_id, &entry, multi_account, stale, pool, reading, cx);
        let body = match state {
            UsageState::Note(note) => states::render_note_row(note, rem_size, cx),
            UsageState::Failed(error) => {
                self.render_failed_row(error, agent_id.clone(), account, reading, rem_size, cx)
            }
            UsageState::FirstRead => states::render_placeholder_rows(rem_size, cx),
            UsageState::Windows(limits) => {
                let initial_pool = read
                    .as_ref()
                    .map(|read| pool_index(&pools(&read.status), model))
                    .unwrap_or(0);
                self.render_meters(
                    &limits.windows,
                    &agent_id,
                    account,
                    initial_pool,
                    now,
                    rem_size,
                    cx,
                )
            }
        };
        Some(
            v_flex()
                .debug_selector(|| "panel-usage".into())
                .child(heading)
                .child(body)
                .into_any_element(),
        )
    }
}

/// The section's heading, the rows' title, starting where their labels do: the thread's
/// account, by its avatar where the agent has several, in the rows' text; then, quiet, how
/// old its read is once it's stale, the pool, and a spinner while a Refresh reads.
fn render_heading(
    agent_id: &AgentId,
    entry: &AccountEntry,
    multi_account: bool,
    stale: Option<String>,
    pool: Option<AnyElement>,
    reading: bool,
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
        // Inset as the rows are, so the mark starts where their labels do.
        .px(DynamicSpacing::Base04.rems(cx))
        .gap_1p5()
        .child(
            div()
                .debug_selector(|| "panel-usage-mark".into())
                .flex_none()
                .child(mark),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(crate::privacy::blur_if_email(
                    format!("panel-usage-{}", entry.name),
                    &entry.name,
                    Label::new(entry.name.clone())
                        .size(LabelSize::Small)
                        .weight(FontWeight::MEDIUM)
                        .color(Color::Custom(rows::row_text(cx)))
                        .truncate(),
                    cx,
                )),
        )
        .children(stale.map(|age| {
            let tooltip = format!("Read {age} ago");
            h_flex()
                .id("panel-usage-stale")
                .debug_selector(|| "panel-usage-stale".into())
                .flex_none()
                .gap(px(3.))
                .child(
                    Icon::new(IconName::Clock)
                        .size(IconSize::XSmall)
                        .color(Color::Placeholder),
                )
                .child(
                    Label::new(age)
                        .size(LabelSize::Custom(rems_from_px(EXTRAS_TEXT)))
                        .color(Color::Placeholder)
                        .single_line(),
                )
                .tooltip(Tooltip::text(tooltip))
        }))
        .children(pool)
        .when(reading, |heading| {
            heading.child(
                div()
                    .debug_selector(|| "panel-usage-spinner".into())
                    .flex_none()
                    .child(
                        Icon::new(IconName::LoadCircle)
                            .size(IconSize::XSmall)
                            .color(Color::Muted)
                            .with_rotate_animation(2),
                    ),
            )
        })
        .into_any_element()
}

/// The pool the model spends, as plain text underlined with dashes (nothing to click), whose
/// tooltip has the account's other pools' numbers.
fn render_pool(pool: &str, others: &[(String, Vec<LimitWindow>)], cx: &App) -> AnyElement {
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
    div()
        .id("panel-usage-pool")
        .debug_selector(|| "panel-usage-pool".into())
        .flex_none()
        .border_b_1()
        .border_dashed()
        .border_color(cx.theme().colors().text_placeholder.opacity(0.6))
        .child(
            Label::new(pool_short_name(pool))
                .size(LabelSize::Custom(rems_from_px(EXTRAS_TEXT)))
                .color(Color::Placeholder)
                .single_line(),
        )
        .when(!tooltip.is_empty(), |pool| {
            pool.tooltip(Tooltip::text(tooltip))
        })
        .into_any_element()
}
