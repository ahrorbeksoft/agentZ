//! The notice of an account's usage limit: what's used up and when it resets, using a
//! limit reset, going on with another account, snoozing or continuing at the reset.

use std::time::SystemTime;

use agentz_protocol::Request;
use agentz_protocol::accounts::{
    AccountId, AccountStatus, AgentAccounts, LimitWindow, used_up_window,
};
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::Entry;
use gpui::{App, ClickEvent, Context};
use ui::{Severity, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::confirm_dialog::ConfirmRequest;
use crate::panel_layouts::PanelLayouts;
use crate::settings_page::{AccountEntry, account_entry};
use crate::times::format_span;
use crate::usage_limits::reset_phrase;

use super::composer_notices::ComposerNotice;
use super::message_edits::message_prompt;
use super::{AgentView, AgentViewEvent};

impl AgentView {
    /// The thread stopped with an error while its account's last read has a window used up:
    /// agentZ takes that as the limit, however the agent worded it.
    pub(super) fn limit_reached(&self, now: SystemTime, cx: &App) -> Option<LimitReached> {
        if self.is_archived {
            return None;
        }
        let agent_id = self.agent_id.clone()?;
        let thread = self.thread.read(cx);
        if thread.is_working() || thread.verification_url().is_some() {
            return None;
        }
        let error = thread.turn_error()?.clone();
        let record = self.store.read(cx).thread(self.thread_id)?;
        let (account, continues_at) = (record.account, record.continues_at);
        let accounts = self.client.read(cx).accounts(&agent_id);
        let status = accounts.status(account)?.status.clone();
        let window = used_up_window(&status.windows, now)?.clone();
        Some(LimitReached {
            agent_id,
            accounts,
            account,
            window,
            status,
            error,
            continues_at,
        })
    }

    /// Whether the limit notice stands over the composer: it says why the turn stopped then.
    pub(super) fn shows_limit_notice(&self, cx: &App) -> bool {
        self.limit_reached(crate::clock::now(), cx).is_some() && !self.is_limit_notice_closed(cx)
    }

    /// Whether the user closed the limit notice of the last turn, in this view or in one before
    /// it: this device remembers that for the turn, across a restart of the app too.
    fn is_limit_notice_closed(&self, cx: &App) -> bool {
        self.limit_notice_dismissed
            || self.last_turn_ended_at(cx).is_some_and(|ended_at| {
                PanelLayouts::closed_limit_notice(self.thread_key(cx), cx) == Some(ended_at)
            })
    }

    fn close_limit_notice(&mut self, cx: &mut Context<Self>) {
        self.limit_notice_dismissed = true;
        let ended_at = self.last_turn_ended_at(cx);
        PanelLayouts::set_closed_limit_notice(self.thread_key(cx), ended_at, cx);
        cx.notify();
    }

    /// Use Reset, which asks first: a reset can't be given back. At the limit, the thread's
    /// last message goes again once the limits are cleared.
    pub(super) fn confirm_limit_reset(
        &mut self,
        agent_id: AgentId,
        account: Option<AccountId>,
        cx: &mut Context<Self>,
    ) {
        let accounts = self.client.read(cx).accounts(&agent_id);
        let Some(status) = accounts.status(account).map(|read| read.status.clone()) else {
            return;
        };
        let entry = account_entry(&accounts, account);
        let sends_again = self.limit_reached(crate::clock::now(), cx).is_some();
        let view = cx.weak_entity();
        let request = ConfirmRequest::use_limit_reset(
            &entry.name,
            &self.agent_name(cx),
            &status,
            move |_, cx| {
                let agent_id = agent_id.clone();
                view.update(cx, |view, cx| {
                    view.use_limit_reset(agent_id, account, sends_again, cx)
                })
                .log_err();
            },
        );
        cx.emit(AgentViewEvent::Confirm(request));
    }

    fn use_limit_reset(
        &mut self,
        agent_id: AgentId,
        account: Option<AccountId>,
        sends_again: bool,
        cx: &mut Context<Self>,
    ) {
        if self.using_limit_reset.is_some() {
            return;
        }
        self.continue_error = None;
        let response = self
            .client
            .read(cx)
            .request(Request::UseLimitReset { agent_id, account });
        self.using_limit_reset = Some(cx.spawn(async move |this, cx| {
            let result = response.await;
            this.update(cx, |this, cx| {
                this.using_limit_reset = None;
                match result {
                    Ok(_) if sends_again => this.send_last_message_again(cx),
                    Ok(_) => {}
                    Err(error) => {
                        this.continue_error =
                            Some(format!("Couldn't use the limit reset: {error:#}").into());
                    }
                }
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    pub(super) fn send_last_message_again(&mut self, cx: &mut Context<Self>) {
        let thread = self.thread.read(cx);
        let waits = thread.is_working()
            || !thread.state.queued_messages.is_empty()
            || !thread.state.steering_messages.is_empty();
        // The server kept the message that failed whole, and Retry shows it once.
        if !waits && thread.failed_message().is_some() && self.can_retry_message(cx) {
            self.list_state.scroll_to_end();
            self.thread
                .update(cx, |thread, cx| thread.retry_message(cx));
            return;
        }
        let Some(prompt) = thread.entries().iter().rev().find_map(|entry| match entry {
            Entry::UserMessage(text) => Some(message_prompt(text)),
            _ => None,
        }) else {
            // A long turn's message isn't among the entries loaded here, and the reset is
            // spent: the user hears that nothing went.
            self.continue_error = Some("Used the reset. Send your message again.".into());
            return;
        };
        self.list_state.scroll_to_end();
        self.thread.update(cx, |thread, cx| {
            if waits {
                thread.queue_message(prompt, cx)
            } else {
                thread.send(prompt, cx)
            }
        });
    }

    /// The limit notice's Snooze Until Reset (t3code's): the thread leaves the list until the
    /// limit resets, whether or not it continues then.
    fn snooze_until_reset(&mut self, resets_at: SystemTime, cx: &mut Context<Self>) {
        self.continue_error = None;
        let thread_id = self.thread_id;
        if let Err(error) = self.store.update(cx, |store, cx| {
            store.snooze_thread(thread_id, resets_at, cx)
        }) {
            self.continue_error = Some(format!("Couldn't snooze it: {error:#}").into());
        }
        cx.notify();
    }

    /// The limit notice's Continue at <reset>, or its cancel.
    fn continue_at_reset(&mut self, on: bool, cx: &mut Context<Self>) {
        self.continue_error = None;
        let thread_id = self.thread_id;
        let task = self
            .store
            .update(cx, |store, cx| store.continue_at_reset(thread_id, on, cx));
        cx.spawn(async move |this, cx| {
            let Err(error) = task.await else {
                return;
            };
            this.update(cx, |this, cx| {
                this.continue_error = Some(
                    format!(
                        "Couldn't {} at the reset: {error:#}",
                        if on { "continue" } else { "cancel continuing" }
                    )
                    .into(),
                );
                cx.notify();
            })
            .log_err();
        })
        .detach();
    }

    /// t3code's banner for a thread stopped by a usage limit, as a warning over the composer:
    /// whose limit ran out and when it resets, with the account's own ways on (Use Reset) and
    /// Continue at the reset (or its cancel, once agentZ waits for it). To go on with another
    /// account, the user picks it in the composer.
    pub(super) fn render_limit_notice(&self, cx: &mut Context<Self>) -> Option<ComposerNotice> {
        if self.is_limit_notice_closed(cx) {
            return None;
        }
        let now = crate::clock::now();
        let reached = self.limit_reached(now, cx)?;
        let has_accounts = reached.accounts.listed().len() > 1;
        let own = account_entry(&reached.accounts, reached.account);
        let who = has_accounts.then(|| account_phrase(&own, true));
        let agent_name = self.agent_name(cx);
        let (title, body) = limit_notice_text(
            who.as_deref(),
            &agent_name,
            &reached.window,
            reached.status.pool.as_deref(),
            reached.continues_at,
            now,
        );
        let usage_page = self
            .registry
            .read(cx)
            .agent(&reached.agent_id)
            .and_then(|agent| agent.accounts.as_ref()?.usage_page.clone());
        let error = reached.error;
        let mut notice = ComposerNotice::new("limit-notice", Severity::Warning, title).description(
            div()
                .id("limit-notice-body")
                .child(body)
                // In the agent's own words.
                .tooltip(Tooltip::text(error)),
        );
        if reached.status.limit_resets.is_some() {
            let agent_id = reached.agent_id.clone();
            let account = reached.account;
            let using = self.using_limit_reset.is_some();
            notice = notice.button(
                "limit-use-reset",
                Button::new(
                    "limit-use-reset",
                    if using { "Using Reset…" } else { "Use Reset" },
                )
                .disabled(using)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.confirm_limit_reset(agent_id.clone(), account, cx)
                })),
            );
        }
        // A subthread takes only its task.
        let reset_choice = match (reached.continues_at, reached.window.resets_at) {
            _ if self.is_subthread(cx) => None,
            (Some(_), _) => Some(("Don't Continue".to_string(), false)),
            (None, Some(resets_at)) => {
                Some((format!("Continue {}", reset_phrase(resets_at, now)), true))
            }
            (None, None) => None,
        };
        if let Some((label, on)) = reset_choice {
            notice = notice.button(
                "limit-continue-at-reset",
                Button::new("limit-continue-at-reset", label).on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.continue_at_reset(on, cx)),
                ),
            );
        }
        // Hidden once the thread is snoozed, as t3code hides it.
        let snoozes_until = reached.window.resets_at.filter(|resets_at| {
            *resets_at > now && self.store.read(cx).can_snooze_thread(self.thread_id)
        });
        if let Some(resets_at) = snoozes_until {
            notice = notice.button(
                "limit-snooze-until-reset",
                Button::new("limit-snooze-until-reset", "Snooze Until Reset").on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.snooze_until_reset(resets_at, cx)
                    }),
                ),
            );
        }
        if let Some(url) = usage_page {
            notice = notice.button(
                "limit-usage-page",
                Button::new("limit-usage-page", "Usage")
                    .end_icon(
                        Icon::new(IconName::ArrowUpRight)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
        let dismiss = cx.listener(|this, _: &ClickEvent, _, cx| this.close_limit_notice(cx));
        Some(notice.dismiss(
            "limit-notice-dismiss",
            "limit-notice-dismiss",
            "Dismiss",
            dismiss,
        ))
    }
}

/// What the limit notice shows: the thread's account, the window it ran out of, and the
/// agent's error.
pub(super) struct LimitReached {
    agent_id: AgentId,
    accounts: AgentAccounts,
    /// `None` being the External one.
    account: Option<AccountId>,
    pub(super) window: LimitWindow,
    /// The read that found it.
    status: AccountStatus,
    error: SharedString,
    /// When agentZ sends "Continue.", if it does.
    pub(super) continues_at: Option<SystemTime>,
}

/// The limit notice's title and body. `who` names the account whose limit ran out, when the
/// agent has more than one to tell apart, `pool` the models the window is for, when the account
/// has pools of limits, and `continues_at` is when agentZ continues the thread, if it does.
pub(super) fn limit_notice_text(
    who: Option<&str>,
    agent_name: &str,
    window: &LimitWindow,
    pool: Option<&str>,
    continues_at: Option<SystemTime>,
    now: SystemTime,
) -> (String, String) {
    let mut title = format!(
        "{} reached its {} limit",
        who.unwrap_or("Your account"),
        label_in_sentence(&window.label)
    );
    if let Some(pool) = pool {
        title.push_str(&format!(" on {} models", pool.to_lowercase()));
    }
    let mut body = format!("{agent_name} stopped.");
    if let Some(resets_at) = continues_at.or(window.resets_at) {
        let remaining = resets_at.duration_since(now).unwrap_or_default();
        let when = format!(
            "{}, in {}",
            reset_phrase(resets_at, now),
            format_span(remaining)
        );
        if continues_at.is_some() {
            body.push_str(&format!(
                " agentZ sends “Continue.” when the limit resets {when}."
            ));
        } else {
            body.push_str(&format!(" The limit resets {when}."));
        }
    }
    (title, body)
}

/// A window's label inside a sentence: "Weekly" as "weekly", but "GPT-5" as it is.
fn label_in_sentence(label: &str) -> String {
    let first_word = label.split_whitespace().next().unwrap_or_default();
    let mut characters = first_word.chars();
    let is_capitalized = characters.next().is_some_and(char::is_uppercase)
        && characters.all(|character| !character.is_uppercase());
    if !is_capitalized {
        return label.to_string();
    }
    let mut characters = label.chars();
    characters
        .next()
        .map(|first| first.to_lowercase().chain(characters).collect())
        .unwrap_or_default()
}

/// How the limit notice names an account in a sentence.
fn account_phrase(entry: &AccountEntry, starts_sentence: bool) -> String {
    // Unnamed, the External account goes by "External", which isn't a name.
    if entry.account.is_none() && !entry.is_named {
        if starts_sentence {
            "The External account".to_string()
        } else {
            "the External account".to_string()
        }
    } else {
        entry.name.to_string()
    }
}
