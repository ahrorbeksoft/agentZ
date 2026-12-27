//! The Usage section with no windows to show (`design/usage-panel-2`, topic 4 B): each state
//! says what it is. Logged out, an API key's login and an agent that doesn't report usage are
//! quiet text; a read that failed says so in amber with Retry, its error in the tooltip. The
//! first read draws grey rows where the windows will be, as OpenUsage's skeleton without its
//! shimmer.

use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use gpui::{AnyElement, App, Context, Pixels};
use ui::{Tooltip, prelude::*};

use crate::quick_loading::ask_again_icon;
use crate::thread_inspector::{
    METER_LABEL_WIDTH, METER_ROW_HEIGHT, USAGE_VALUE_WIDTH, foot_column_width, rows,
};

use super::super::super::AgentView;

/// Why there are no windows, where nothing in the panel would change it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum UsageNote {
    LoggedOut,
    ApiKey,
    NotReported,
}

impl UsageNote {
    fn text(self) -> &'static str {
        match self {
            UsageNote::LoggedOut => "Logged out",
            UsageNote::ApiKey => "API key · no limits",
            UsageNote::NotReported => "Not reported",
        }
    }

    /// Logged out is the account's state, said as plainly as the rows; the others are quiet.
    fn color(self) -> Color {
        match self {
            UsageNote::LoggedOut => Color::Muted,
            UsageNote::ApiKey | UsageNote::NotReported => Color::Placeholder,
        }
    }
}

/// How many grey rows the first read draws: OpenUsage's skeleton guesses, and most accounts
/// have two windows.
const PLACEHOLDER_ROWS: usize = 2;
const PLACEHOLDER_LABEL_WIDTH: Pixels = px(44.);
const PLACEHOLDER_VALUE_WIDTH: Pixels = px(26.);
const PLACEHOLDER_TEXT_HEIGHT: Pixels = px(8.);

/// "Usage" in the label column, then `content` across the bar and value columns.
fn note_row(selector: &'static str, content: impl IntoElement, rem_size: Pixels, cx: &App) -> Div {
    h_flex()
        .debug_selector(move || selector.into())
        .h(METER_ROW_HEIGHT)
        .px(DynamicSpacing::Base04.rems(cx))
        .gap_3()
        .child(
            div()
                .min_w(foot_column_width(METER_LABEL_WIDTH, rem_size))
                .flex_none()
                .child(
                    Label::new("Usage")
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                ),
        )
        .child(div().flex_1().min_w_0().child(content))
}

pub(super) fn render_note_row(note: UsageNote, rem_size: Pixels, cx: &App) -> AnyElement {
    note_row(
        "panel-usage-unknown",
        Label::new(note.text())
            .size(LabelSize::Small)
            .color(note.color())
            .truncate(),
        rem_size,
        cx,
    )
    .into_any_element()
}

/// The first read on its way: grey rows where the windows will be, with no values.
pub(super) fn render_placeholder_rows(rem_size: Pixels, cx: &App) -> AnyElement {
    let grey = rows::bar_track(cx);
    let block = |width: Pixels| {
        div()
            .w(width)
            .h(PLACEHOLDER_TEXT_HEIGHT)
            .rounded_full()
            .bg(grey)
    };
    v_flex()
        .debug_selector(|| "panel-usage-reading".into())
        .px(DynamicSpacing::Base04.rems(cx))
        .children((0..PLACEHOLDER_ROWS).map(|_| {
            h_flex()
                .h(METER_ROW_HEIGHT)
                .gap_3()
                .child(
                    div()
                        .min_w(foot_column_width(METER_LABEL_WIDTH, rem_size))
                        .flex_none()
                        .child(block(PLACEHOLDER_LABEL_WIDTH)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(rows::BAR_HEIGHT)
                        .rounded_full()
                        .bg(grey),
                )
                .child(
                    h_flex()
                        .min_w(foot_column_width(USAGE_VALUE_WIDTH, rem_size))
                        .flex_none()
                        .justify_end()
                        .child(block(PLACEHOLDER_VALUE_WIDTH)),
                )
        }))
        .into_any_element()
}

impl AgentView {
    /// A read that failed: "Couldn't read usage" in amber, the error in its tooltip, and
    /// Retry, always shown, which reads it again.
    pub(super) fn render_failed_row(
        &self,
        error: SharedString,
        agent_id: AgentId,
        account: Option<AccountId>,
        reading: bool,
        rem_size: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let content = h_flex()
            .gap_1()
            .child(
                div()
                    .id("panel-usage-failed")
                    .debug_selector(|| "panel-usage-failed".into())
                    .flex_1()
                    .min_w_0()
                    .child(
                        Label::new("Couldn't read usage")
                            .size(LabelSize::Small)
                            .color(Color::Warning)
                            .truncate(),
                    )
                    .tooltip(Tooltip::text(error)),
            )
            .child(
                div().debug_selector(|| "panel-usage-retry".into()).child(
                    Button::new("panel-usage-retry", "Retry")
                        .style(ButtonStyle::Subtle)
                        .label_size(LabelSize::Small)
                        .start_icon(ask_again_icon(IconSize::XSmall, reading))
                        .disabled(reading)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.refresh_panel_usage(agent_id.clone(), account, cx)
                        })),
                ),
            );
        note_row("panel-usage-unknown", content, rem_size, cx).into_any_element()
    }
}
