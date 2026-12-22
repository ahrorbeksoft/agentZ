//! The red box ending a reply its turn's failure cut short (`design/small-and-wide`, topic
//! 37 A): what went wrong, Retry and Copy. A message that got no reply says "Not sent" with
//! its Retry, and the box under it only why.

use std::time::{Duration, SystemTime};

use agentz_protocol::thread::{ConnectionStatus, Entry, FailedMessage, FailedTurn};
use gpui::{AnyElement, App, ClickEvent, Context, FontWeight, Task};
use projects::TurnFailure;
use ui::{CopyButton, prelude::*};
use util::ResultExt as _;

use crate::thread_entity::AgentThread;

use super::AgentView;
use super::notices::is_long_error;
use super::timeline::Row;

/// How long a failure at a usage limit waits for the read of the account that has the limit
/// notice say it instead: the box would show for a moment and go again.
const LIMIT_READ_WAIT: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct FailedTurns {
    /// Whether the rows were laid out with the last failure's box.
    laid_out: bool,
    /// Shows the last one once it waited for the account's read.
    waiting: Option<Task<()>>,
}

impl AgentView {
    /// The failed turns with a box: each one's record in `finished_turns` and the entries it
    /// ended at, in order.
    pub(super) fn shown_failures(&self, cx: &App) -> Vec<(usize, usize)> {
        let thread = self.thread.read(cx);
        let mut shown: Vec<(usize, usize)> = Vec::new();
        for (record, turn) in thread.state.finished_turns.iter().enumerate() {
            if turn.failure.is_none() {
                continue;
            }
            let end = turn.entries_end;
            let shows = if self.is_current_failure(record, cx) {
                self.current_failure_shows(cx)
            } else {
                got_reply(thread, end)
            };
            if !shows {
                continue;
            }
            // A Retry that failed again with nothing more said has the last word there.
            if shown.last().is_some_and(|(_, shown_end)| *shown_end >= end) {
                shown.pop();
            }
            shown.push((record, end));
        }
        shown
    }

    /// Whether the last turn failed, waits for the user and has a box: over the composer, the
    /// limit notice, the login or the agent that couldn't start may say it instead.
    fn current_failure_shows(&self, cx: &App) -> bool {
        let Some((failure, ended_at)) = self.current_failure(cx) else {
            return false;
        };
        let said_elsewhere = matches!(
            failure.kind,
            TurnFailure::LoginNeeded | TurnFailure::CouldNotStart
        ) && !self.failed_mid_reply(cx);
        !said_elsewhere
            && !self.shows_limit_notice(cx)
            && self.limit_read_due(failure, ended_at, cx).is_none()
    }

    fn current_failure<'a>(&self, cx: &'a App) -> Option<(&'a FailedTurn, Option<SystemTime>)> {
        let turns = &self.thread.read(cx).state.finished_turns;
        let turn = turns.last()?;
        let failure = turn.failure.as_ref()?;
        self.is_current_failure(turns.len() - 1, cx)
            .then_some((failure, turn.ended_at))
    }

    /// Whether the turn is the thread's last and its failure still waits for the user.
    fn is_current_failure(&self, record: usize, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        let turns = &thread.state.finished_turns;
        record + 1 == turns.len()
            && !thread.is_working()
            && turns[record].failure.is_some()
            && !thread
                .entries()
                .get(turns[record].entries_end..)
                .unwrap_or_default()
                .iter()
                .any(|entry| matches!(entry, Entry::UserMessage(_)))
    }

    /// How long the box still waits for the read of the account a turn's limit asks for.
    fn limit_read_due(
        &self,
        failure: &FailedTurn,
        ended_at: Option<SystemTime>,
        cx: &App,
    ) -> Option<Duration> {
        if failure.kind != TurnFailure::LimitReached || self.is_archived {
            return None;
        }
        let ended_at = ended_at?;
        let since = crate::clock::now().duration_since(ended_at).ok()?;
        let left = LIMIT_READ_WAIT.checked_sub(since)?;
        let account = self.store.read(cx).thread(self.thread_id)?.account?;
        let accounts = self.client.read(cx).accounts(self.agent_id.as_ref()?);
        let account = accounts.account(account)?;
        let read = account.status.as_ref()?;
        (account.read_error.is_none() && read.read_at < ended_at).then_some(left)
    }

    /// Whether the user's last message got any of its reply before its turn failed: the box
    /// has its Retry then, and nothing shows under it.
    pub(super) fn failed_mid_reply(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        got_reply(thread, thread.entries().len())
    }

    /// Whether the agent takes the failed message again: it's ready, or a Retry starts it, as
    /// it stopped in the middle of the turn.
    pub(super) fn can_retry_message(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        !thread.is_working()
            && match thread.status() {
                ConnectionStatus::Ready => true,
                ConnectionStatus::Failed(_) => self.agent_stopped_mid_turn(cx),
                _ => false,
            }
    }

    /// Whether the agent isn't running because it stopped in the middle of the last turn,
    /// which that turn's box says.
    pub(super) fn agent_stopped_mid_turn(&self, cx: &App) -> bool {
        self.current_failure(cx)
            .is_some_and(|(failure, _)| failure.kind == TurnFailure::AgentStopped)
    }

    /// Keeps whether the rows are laid out with the last failure's box.
    pub(super) fn note_shown_failure(&mut self, cx: &App) {
        self.failed_turns.laid_out = self.current_failure_shows(cx);
    }

    /// Whether the last failure's box comes or goes since the rows were laid out: with the
    /// limit notice or a read of the account, which the thread doesn't hear of. Waits for that
    /// read when one is due.
    pub(super) fn failure_changed(&mut self, cx: &mut Context<Self>) -> bool {
        let due = self
            .current_failure(cx)
            .and_then(|(failure, ended_at)| self.limit_read_due(failure, ended_at, cx));
        match due {
            None => self.failed_turns.waiting = None,
            Some(due) if self.failed_turns.waiting.is_none() => {
                self.failed_turns.waiting = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(due).await;
                    this.update(cx, |this, cx| {
                        this.failed_turns.waiting = None;
                        cx.notify();
                    })
                    .log_err();
                }));
            }
            Some(_) => {}
        }
        self.current_failure_shows(cx) != self.failed_turns.laid_out
    }

    /// Has the list measure the box of the turn in `record` again, as its error opens.
    pub(super) fn remeasure_failure(&self, record: usize) {
        if let Some(row) = self
            .rows
            .iter()
            .position(|row| row == &Row::TurnEnd(record))
        {
            self.list_state.remeasure_items(row..row + 1);
        }
    }

    pub(super) fn render_failed_turn(
        &self,
        record: usize,
        failure: &FailedTurn,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let thread = self.thread.read(cx);
        let is_current = self.is_current_failure(record, cx);
        let retry = thread
            .failed_message()
            .filter(|_| is_current && self.failed_mid_reply(cx))
            .map(retry_label);
        let can_retry = self.can_retry_message(cx);
        let message = SharedString::from(failure.message.trim().to_string());
        let is_long = is_long_error(&message);
        let title = Label::new(failure.kind.words()).weight(FontWeight::MEDIUM);
        let words = if is_long {
            let key = SharedString::from(format!("failed-turn-{record}\n{message}"));
            let expanded = self.expanded_error.as_ref() == Some(&key);
            v_flex().child(title).child(self.render_error_text(
                message.clone(),
                key,
                expanded,
                Some(record),
                cx,
            ))
        } else {
            // Beside the title, or under it where it doesn't fit.
            h_flex()
                .flex_wrap()
                .gap_x_2()
                .child(title)
                .when(!message.is_empty(), |words| {
                    words.child(
                        div()
                            .debug_selector(move || format!("failed-turn-error-{record}"))
                            .max_w_full()
                            .text_ui_sm(cx)
                            .text_color(cx.theme().colors().text_muted)
                            .child(message.clone()),
                    )
                })
        };
        let error = cx.theme().status().error;
        // What stands beside the words is on their first line's middle, however many follow.
        let first_line = px(38.);
        div()
            .w_full()
            .px_5()
            .pt_1p5()
            .pb_3()
            .child(
                h_flex()
                    .items_start()
                    .id(("failed-turn", record))
                    .debug_selector(move || format!("failed-turn-{record}"))
                    .w_full()
                    .pl_3()
                    .pr_2()
                    .gap_2()
                    .rounded_lg()
                    .border_1()
                    .border_color(error.opacity(0.4))
                    .bg(error.opacity(0.08))
                    .child(
                        h_flex().h(first_line).flex_none().child(
                            Icon::new(IconName::XCircle)
                                .size(IconSize::Small)
                                .color(Color::Error),
                        ),
                    )
                    .child(
                        words
                            .flex_1()
                            .min_w_0()
                            .min_h(first_line)
                            .py(px(7.))
                            .text_ui_sm(cx),
                    )
                    .child(
                        h_flex()
                            .h(first_line)
                            .flex_none()
                            .gap_1()
                            .children(failure.verification_url.clone().filter(|_| is_current).map(
                                |url| {
                                    div()
                                        .debug_selector(|| "verify-google-account".into())
                                        .child(
                                            Button::new(
                                                "verify-google-account",
                                                "Verify Google Account",
                                            )
                                            .style(ButtonStyle::Outlined)
                                            .label_size(LabelSize::Small)
                                            .end_icon(
                                                Icon::new(IconName::ArrowUpRight)
                                                    .size(IconSize::XSmall),
                                            )
                                            .on_click(move |_, _, cx| cx.open_url(&url)),
                                        )
                                },
                            ))
                            .children(retry.map(|label| {
                                div().debug_selector(|| "retry-turn".into()).child(
                                    Button::new("retry-turn", label)
                                        .style(ButtonStyle::Outlined)
                                        .label_size(LabelSize::Small)
                                        .start_icon(
                                            Icon::new(IconName::RotateCw).size(IconSize::XSmall),
                                        )
                                        .disabled(!can_retry)
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            this.thread
                                                .update(cx, |thread, cx| thread.retry_message(cx));
                                        })),
                                )
                            }))
                            .child(
                                div()
                                    .debug_selector(move || format!("copy-failure-{record}"))
                                    .child(
                                        CopyButton::new(
                                            ("copy-failure", record),
                                            if message.is_empty() {
                                                SharedString::from(failure.kind.words())
                                            } else {
                                                message
                                            },
                                        )
                                        .icon_size(IconSize::Small)
                                        .tooltip_label("Copy Error Message"),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }
}

/// What a failed message's button says: without the conversation, it goes only if the user
/// wants it to.
pub(super) fn retry_label(failed: FailedMessage) -> &'static str {
    match failed {
        FailedMessage::LostHistory => "Resend with Context",
        FailedMessage::NeedsLogin | FailedMessage::TurnFailed => "Retry",
    }
}

/// Whether the agent answered the message that started the turn ending at `end` with
/// anything. Messages sent into the turn aren't its start.
fn got_reply(thread: &AgentThread, end: usize) -> bool {
    let entries = thread.entries();
    entries[..end.min(entries.len())]
        .iter()
        .enumerate()
        .rev()
        .take_while(|(index, entry)| {
            !matches!(entry, Entry::UserMessage(_)) || thread.is_steered_message(*index)
        })
        .any(|(_, entry)| !matches!(entry, Entry::UserMessage(_)))
}
