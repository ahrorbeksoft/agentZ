//! The notice of an account's usage limit: what's used up and when it resets, using a
//! limit reset, going on with another account, snoozing or continuing at the reset.

use std::time::SystemTime;

use agentz_protocol::accounts::{
    AccountId, AccountStatus, AgentAccounts, LimitWindow, used_up_window,
};
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::{Entry, without_handoff};
use agentz_protocol::{PromptPart, Request};
use gpui::{AnyElement, App, ClickEvent, Context};
use ui::{Callout, Severity, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::confirm_dialog::ConfirmRequest;
use crate::settings_page::{AccountEntry, account_entry};
use crate::times::format_span;
use crate::usage_limits::reset_phrase;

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
        !self.limit_notice_dismissed && self.limit_reached(crate::clock::now(), cx).is_some()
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

    fn send_last_message_again(&mut self, cx: &mut Context<Self>) {
        let thread = self.thread.read(cx);
        let Some(text) = thread.entries().iter().rev().find_map(|entry| match entry {
            Entry::UserMessage(text) => Some(without_handoff(text).to_string()),
            _ => None,
        }) else {
            return;
        };
        let prompt = PromptPart::text(text);
        let waits = thread.is_working()
            || !thread.state.queued_messages.is_empty()
            || !thread.state.steering_messages.is_empty();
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

    /// t3code's banner for a thread stopped by a usage limit, as Zed's warning callout over the
    /// composer: whose limit ran out and when it resets, then the account's own ways on (Use
    /// Reset) and Continue at the reset (or its cancel, once agentZ waits for it). To go
    /// on with another account, the user picks it in the composer.
    pub(super) fn render_limit_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.limit_notice_dismissed {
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
        let limit_reset_button = reached.status.limit_resets.map(|_| {
            let agent_id = reached.agent_id.clone();
            let account = reached.account;
            let using = self.using_limit_reset.is_some();
            div().debug_selector(|| "limit-use-reset".into()).child(
                Button::new(
                    "limit-use-reset",
                    if using { "Using Reset…" } else { "Use Reset" },
                )
                .style(ButtonStyle::Outlined)
                .label_size(LabelSize::Small)
                .disabled(using)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.confirm_limit_reset(agent_id.clone(), account, cx)
                })),
            )
        });
        let usage_button = usage_page.map(|url| {
            Button::new("limit-usage-page", "Usage")
                .label_size(LabelSize::Small)
                .color(Color::Muted)
                .end_icon(
                    Icon::new(IconName::ArrowUpRight)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                )
                .on_click(move |_, _, cx| cx.open_url(&url))
        });
        // A subthread takes only its task.
        let reset_choice = match (reached.continues_at, reached.window.resets_at) {
            _ if self.is_subthread(cx) => None,
            (Some(_), _) => Some(("Don't Continue".to_string(), false)),
            (None, Some(resets_at)) => {
                Some((format!("Continue {}", reset_phrase(resets_at, now)), true))
            }
            (None, None) => None,
        };
        let reset_button = reset_choice.map(|(label, on)| {
            div()
                .debug_selector(|| "limit-continue-at-reset".into())
                .child(
                    Button::new("limit-continue-at-reset", label)
                        .style(ButtonStyle::Outlined)
                        .label_size(LabelSize::Small)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.continue_at_reset(on, cx)
                        })),
                )
        });
        // Hidden once the thread is snoozed, as t3code hides it.
        let snooze_button = reached
            .window
            .resets_at
            .filter(|resets_at| {
                *resets_at > now && self.store.read(cx).can_snooze_thread(self.thread_id)
            })
            .map(|resets_at| {
                div()
                    .debug_selector(|| "limit-snooze-until-reset".into())
                    .child(
                        Button::new("limit-snooze-until-reset", "Snooze Until Reset")
                            .style(ButtonStyle::Outlined)
                            .label_size(LabelSize::Small)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.snooze_until_reset(resets_at, cx)
                            })),
                    )
            });
        let has_buttons = limit_reset_button.is_some()
            || reset_button.is_some()
            || snooze_button.is_some()
            || usage_button.is_some();
        let error = reached.error;
        let callout = Callout::new()
            .severity(Severity::Warning)
            .icon(IconName::Warning)
            .title(title)
            .description_slot(
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .id("limit-notice-body")
                            .text_color(cx.theme().colors().text_muted)
                            .child(body)
                            // In the agent's own words.
                            .tooltip(Tooltip::text(error)),
                    )
                    .when(has_buttons, |this| {
                        this.child(
                            h_flex()
                                .flex_wrap()
                                .gap_1()
                                .children(limit_reset_button)
                                .children(reset_button)
                                .children(snooze_button)
                                .children(usage_button),
                        )
                    }),
            )
            .dismiss_action(
                div()
                    .debug_selector(|| "limit-notice-dismiss".into())
                    .child(
                        IconButton::new("limit-notice-dismiss", IconName::Close)
                            .icon_size(IconSize::Small)
                            .tooltip(Tooltip::text("Dismiss"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.limit_notice_dismissed = true;
                                cx.notify();
                            })),
                    ),
            );
        Some(
            div()
                .debug_selector(|| "limit-notice".into())
                .px_2()
                .pb_2()
                .child(callout)
                .into_any_element(),
        )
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
