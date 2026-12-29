//! What the notices over the composer say (archived, snoozed), and what stands in its place:
//! offline, logins, lost history, the agent's own notices and the thread's errors
//! (`composer_notices.rs` draws them); and those in the conversation: restoring, not sent.

use std::path::PathBuf;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::Request;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::{ConnectionStatus, Entry, LostHistory, SessionRestore};
use gpui::{
    AnyElement, App, ClickEvent, Context, DismissEvent, Focusable, Window, anchored, deferred,
};
use projects::ThreadId;
use ui::{Callout, CopyButton, Severity, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::agent_login::{LoginDialog, method_button_label, method_description};
use crate::app_settings::AppSettingsStore;
use crate::mention_menu::Mention;
use crate::model_picker::model_and_effort;
use crate::server_client::MachineStatus;
use crate::settings_page::account_entry;
use crate::status_marks::render_failed_icon;
use crate::times::format_moment;

use super::composer_notices::{ComposerNotice, composer_place_bar};
use super::failed_turns::retry_label;
use super::{AgentView, AgentViewEvent};

mod error_text;

use error_text::{ERROR_LINES, can_expand, json_error_message};

/// Where an error over the composer comes from, which its × clears.
enum ErrorSource {
    /// Why the agent couldn't start. It's the thread's status, so closed, it's only hidden.
    Start(SharedString),
    Continue,
    Replace,
    Attachment,
}

impl AgentView {
    /// Every notice over the composer, the top one first. `has_rows` is whether the thread has
    /// a conversation: without one the login is in its place.
    pub(super) fn render_notices(
        &self,
        has_rows: bool,
        cx: &mut Context<Self>,
    ) -> Vec<ComposerNotice> {
        self.render_limit_notice(cx)
            .into_iter()
            .chain(self.render_account_notice(cx))
            .chain(self.render_login_notice(has_rows, cx))
            .chain(self.render_lost_history_notice(cx))
            .chain(self.render_session_notices(cx))
            .chain(self.render_no_images_notice(cx))
            .chain(self.render_snooze_notice(cx))
            .chain(self.render_archived_notice(cx))
            .collect()
    }

    /// While the thread is archived, a notice says so, with Unarchive. The composer stays, as a
    /// snoozed thread's does: a message brings the thread back.
    fn render_archived_notice(&self, cx: &mut Context<Self>) -> Option<ComposerNotice> {
        if !self.is_archived || !self.takes_messages(cx) {
            return None;
        }
        Some(
            ComposerNotice::new("archived-notice", Severity::Info, "This thread is archived")
                .description("Sending a message brings it back.")
                .button(
                    "archived-notice-unarchive",
                    Button::new("unarchive-thread", "Unarchive")
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(AgentViewEvent::Unarchive))),
                ),
        )
    }

    /// While the thread is snoozed, a notice says when it comes back, with Wake Now. The
    /// composer stays: a message wakes it.
    fn render_snooze_notice(&self, cx: &mut Context<Self>) -> Option<ComposerNotice> {
        if self.is_archived {
            return None;
        }
        let now = crate::clock::now();
        let store = self.store.read(cx);
        if !store.is_thread_snoozed(self.thread_id, now) {
            return None;
        }
        let until = store.thread(self.thread_id)?.snoozed_until?;
        let thread_id = self.thread_id;
        let keeps_snoozed = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .keep_snoozed;
        let (title, returns) = if projects::is_indefinite(until) {
            ("Snoozed".to_string(), "It comes back when you wake it")
        } else {
            (
                format!("Snoozed until {}", format_moment(until, now)),
                "It comes back to the list then",
            )
        };
        let description = if keeps_snoozed {
            format!("{returns}, or once it needs you. Sending a message leaves it snoozed.")
        } else {
            format!("{returns}. Sending a message wakes it now.")
        };
        Some(
            ComposerNotice::new("snooze-notice", Severity::Info, title)
                .description(description)
                .button(
                    "snooze-notice-wake",
                    Button::new("snooze-notice-wake", "Wake Now").on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.store
                                .update(cx, |store, cx| store.wake_thread(thread_id, cx));
                        },
                    )),
                ),
        )
    }

    /// While the thread's machine is unreachable, in place of the message editor. The draft
    /// stays in the editor for when it's back.
    pub(super) fn render_offline_bar(&self, cx: &App) -> Div {
        let client = self.client.read(cx);
        composer_place_bar(
            "offline-bar",
            IconName::Disconnected,
            Color::Warning,
            offline_text(client.label(), client.status()),
        )
        // The words end the card, with nothing to click after them.
        .pr_3()
    }

    pub(super) fn render_restore_notice(&self, cx: &App) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        // The lost conversation's notice over the composer says it.
        if thread.lost_history().is_some() {
            return None;
        }
        let (title, description) = match thread.session_restore()? {
            SessionRestore::ResumedWithoutHistory => (
                "Resumed Session",
                "This agent does not support viewing previous messages. However, your session will still continue from where you last left off.",
            ),
            SessionRestore::Unavailable => (
                "New Session",
                "This agent couldn't restore the previous conversation, so this is a new session.",
            ),
            SessionRestore::New | SessionRestore::Loaded | SessionRestore::Forked => return None,
        };
        Some(
            Callout::new()
                .border_position(ui::CalloutBorderPosition::Bottom)
                .severity(Severity::Info)
                .icon(IconName::Info)
                .title(title)
                .description(description)
                .into_any_element(),
        )
    }

    /// Requests for input that belong to a request rather than the conversation, such as a
    /// login's, sit above the composer, as in Zed.
    pub(super) fn render_request_elicitations(&self, cx: &App) -> Vec<AnyElement> {
        self.elicitation_cards
            .iter()
            .filter(|card| card.read(cx).is_for_request())
            .map(|card| div().px_2().pb_2().child(card.clone()).into_any_element())
            .collect()
    }

    /// Messages' "Not Delivered" under the user's last message when it didn't get through, with
    /// Retry, which sends it once the agent is ready for it (Zed's `retry_button`), or Log In
    /// while it needs a login first. One that got some of its reply has its Retry in the box
    /// ending it (`failed_turns.rs`).
    pub(super) fn render_not_sent(&self, index: usize, cx: &Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let retry_label = retry_label(thread.failed_message()?);
        let last_message = thread
            .entries()
            .iter()
            .rposition(|entry| matches!(entry, Entry::UserMessage(_)))?;
        if last_message != index || self.failed_mid_reply(cx) {
            return None;
        }
        let link = |id: &'static str, label: &'static str| {
            Button::new(id, label)
                .style(ButtonStyle::Transparent)
                .label_size(LabelSize::XSmall)
                .color(Color::Accent)
        };
        // Nothing sends it before the login, after which it goes by itself.
        let action = if self.needs_login(cx) {
            div().debug_selector(|| "log-in-to-send".into()).child(
                link("log-in-to-send", "Log In").on_click(cx.listener(
                    |this, _: &ClickEvent, window, cx| this.open_login_dialog(window, cx),
                )),
            )
        } else {
            div().debug_selector(|| "retry-message".into()).child(
                link("retry-message", retry_label)
                    .disabled(!self.can_retry_message(cx))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.thread
                            .update(cx, |thread, cx| thread.retry_message(cx));
                    })),
            )
        };
        Some(
            h_flex()
                .debug_selector(|| "message-not-sent".into())
                .gap_1()
                .child(render_failed_icon().size(IconSize::XSmall))
                .child(
                    Label::new("Not sent")
                        .size(LabelSize::XSmall)
                        .color(Color::Error),
                )
                .child(Label::new("·").size(LabelSize::XSmall).color(Color::Muted))
                .child(action)
                .into_any_element(),
        )
    }

    /// The agent of a new thread that waits for the agent's first account: agentZ runs an agent
    /// only on accounts it keeps, and a just-installed one has none.
    pub(super) fn waits_for_account(&self, cx: &App) -> Option<AgentId> {
        let agent_id = self.agent_id.clone()?;
        let store = self.store.read(cx);
        let thread = store.thread(self.thread_id)?;
        let keeps_accounts = self
            .registry
            .read(cx)
            .agent(&agent_id)
            .is_some_and(|agent| agent.accounts.is_some());
        (thread.is_draft
            && thread.account.is_none()
            && keeps_accounts
            && self.client.read(cx).accounts(&agent_id).listed().is_empty())
        .then_some(agent_id)
    }

    pub(super) fn render_account_notice(&self, cx: &mut Context<Self>) -> Option<ComposerNotice> {
        let agent_id = self.waits_for_account(cx)?;
        let title = format!("{} needs an account", self.agent_name(cx));
        Some(
            ComposerNotice::new("account-notice", Severity::Info, title).button(
                "account-notice-add",
                Button::new("account-notice-add", "Add Account…").on_click(cx.listener(
                    move |_, _: &ClickEvent, _, cx| {
                        cx.emit(AgentViewEvent::AddAccount {
                            agent_id: agent_id.clone(),
                        })
                    },
                )),
            ),
        )
    }

    /// After a message, the agent's login is a notice over the composer offering each of its
    /// ways to log in, as Zed's "Authentication Required" callout does: the first one at the
    /// end. Each opens the login dialog on its step.
    fn render_login_notice(
        &self,
        has_rows: bool,
        cx: &mut Context<Self>,
    ) -> Option<ComposerNotice> {
        if !has_rows || !self.needs_login(cx) {
            return None;
        }
        let agent_name = self.agent_name(cx);
        let mut notice = ComposerNotice::new(
            "login-notice",
            Severity::Info,
            format!("{agent_name} needs a login to answer"),
        );
        let methods = self.thread.read(cx).auth_methods().to_vec();
        for method in methods.into_iter().rev() {
            let id = method.id().0.to_string();
            let description = method_description(&method, &agent_name);
            let button = Button::new(
                SharedString::from(format!("login-notice-button-{id}")),
                method_button_label(&method),
            )
            .when_some(description, |button, description| {
                button.tooltip(Tooltip::text(description))
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.open_login_dialog(window, cx);
                if let Some((dialog, _)) = &this.login_dialog {
                    let method = method.clone();
                    dialog.update(cx, |dialog, cx| dialog.choose(method, window, cx));
                }
            }));
            notice = notice.button(format!("login-notice-method-{id}"), button);
        }
        Some(notice)
    }

    /// The agent couldn't load the thread's conversation, so messages sent here wait ("Not sent
    /// · Resend with Context"): a notice over the composer says why.
    fn render_lost_history_notice(&self, cx: &Context<Self>) -> Option<ComposerNotice> {
        let lost = self.thread.read(cx).lost_history()?;
        let agent_name = self.agent_name(cx);
        let description = match lost {
            LostHistory::AccountChanged => format!(
                "{agent_name} is logged in to another account now and couldn't load this \
                 conversation there."
            ),
            LostHistory::Unexplained => format!("{agent_name} couldn't load this conversation."),
        };
        Some(
            ComposerNotice::new(
                "lost-history-notice",
                Severity::Warning,
                "Conversation not loaded",
            )
            .description(description),
        )
    }

    /// Zed's session notices: each of the agent's notices, oldest first, until it's dismissed.
    fn render_session_notices(&self, cx: &mut Context<Self>) -> Vec<ComposerNotice> {
        let notices = self.thread.read(cx).notices().to_vec();
        notices
            .into_iter()
            .map(|notice| {
                let id = notice.id;
                let severity = match notice.severity {
                    acp::NoticeSeverity::Warning => Severity::Warning,
                    acp::NoticeSeverity::Error => Severity::Error,
                    // One agentZ doesn't know, too.
                    _ => Severity::Info,
                };
                let dismiss = cx.listener(move |this, event: &ClickEvent, window, cx| {
                    this.thread
                        .update(cx, |thread, cx| thread.dismiss_notice(id, cx));
                    if event.is_keyboard() {
                        window.focus(&this.composer.focus_handle(cx), cx);
                    }
                });
                ComposerNotice::new(format!("session-notice-{id}"), severity, notice.title)
                    .when_some(notice.description, ComposerNotice::description)
                    .dismiss(
                        ("dismiss-session-notice", id),
                        format!("dismiss-session-notice-{id}"),
                        "Dismiss Notice",
                        dismiss,
                    )
            })
            .collect()
    }

    /// A skill the turn left in the account's own folder (design/skills-sharing topic 2 B):
    /// a card under the turn offering to adopt it into agentZ's skills, or to dismiss it.
    pub(super) fn render_made_skill(&self, mark: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(made) = self.thread.read(cx).state.made_skills.get(mark).cloned() else {
            return div().into_any_element();
        };
        let skill = made.skill;
        let agent_name = self.agent_name(cx);
        let account_name = self.agent_id.as_ref().map(|agent_id| {
            let accounts = self.client.read(cx).accounts(agent_id);
            account_entry(&accounts, skill.account).name
        });
        let only = match &account_name {
            Some(name) if skill.account.is_some() => {
                format!("Only {agent_name} on {name} loads it.")
            }
            _ => format!("Only {agent_name} loads it."),
        };
        let description = format!("{only} Add it to agentZ's skills for every agent and account.");
        let path = skill.path.clone();
        let is_adopting = self.adopting_skills.contains(&path);
        let thread_id = self.thread_id;
        let dismiss_path = skill.path.clone();
        let adopt_path = skill.path.clone();
        let colors = cx.theme().colors().clone();
        div()
            .debug_selector(move || format!("made-skill-{mark}"))
            .px_5()
            .py_1p5()
            .child(
                h_flex()
                    .px(px(12.))
                    .py(px(10.))
                    .gap_3()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.panel_background)
                    .child(
                        Icon::new(IconName::Book)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(Label::new(format!(
                                "{agent_name} made the skill {}",
                                skill.name
                            )))
                            .child(
                                Label::new(description)
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            ),
                    )
                    .child(
                        div().debug_selector(|| "made-skill-dismiss".into()).child(
                            Button::new(("made-skill-dismiss", mark), "Dismiss")
                                .style(ButtonStyle::Transparent)
                                .label_size(LabelSize::Small)
                                .color(Color::Muted)
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.dismiss_made_skill(thread_id, dismiss_path.clone(), cx)
                                })),
                        ),
                    )
                    .child(
                        div().debug_selector(|| "made-skill-add".into()).child(
                            Button::new(("made-skill-add", mark), "Add to agentZ")
                                .style(ButtonStyle::Outlined)
                                .label_size(LabelSize::Small)
                                .start_icon(Icon::new(IconName::Plus).size(IconSize::XSmall))
                                .disabled(is_adopting)
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.adopt_made_skill(adopt_path.clone(), cx)
                                })),
                        ),
                    ),
            )
            .into_any_element()
    }

    /// The notice's Dismiss: the server drops the notice for this thread only.
    fn dismiss_made_skill(&mut self, thread_id: ThreadId, path: PathBuf, cx: &mut Context<Self>) {
        let request = self
            .client
            .read(cx)
            .request(Request::DismissSkill { thread_id, path });
        cx.spawn(async move |_, _| {
            request.await.log_err();
        })
        .detach();
    }

    /// The notice's Add to agentZ: the skill becomes one of agentZ's, and the notice goes with
    /// its adoption. Why it failed shows in the errors' callout.
    fn adopt_made_skill(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.adopting_skills.insert(path.clone()) {
            return;
        }
        let request = self
            .client
            .read(cx)
            .request(Request::AdoptSkill { path: path.clone() });
        cx.spawn(async move |this, cx| {
            let adopted = request.await;
            this.update(cx, |this, cx| {
                this.adopting_skills.remove(&path);
                if let Err(error) = adopted {
                    this.continue_error =
                        Some(format!("Couldn't add the skill to agentZ: {error:#}").into());
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
        cx.notify();
    }

    /// The account the thread logs in, named in its login while the agent has more than one.
    pub(super) fn login_account(&self, cx: &App) -> Option<SharedString> {
        let agent_id = self.agent_id.as_ref()?;
        let accounts = self.client.read(cx).accounts(agent_id);
        if accounts.listed().len() < 2 {
            return None;
        }
        let account = self.store.read(cx).thread(self.thread_id)?.account;
        let entry = account_entry(&accounts, account);
        Some(
            match entry
                .email
                .filter(|email| email.as_str() != entry.name.as_ref())
            {
                Some(email) => format!("{} · {email}", entry.name).into(),
                None => entry.name,
            },
        )
    }

    fn open_login_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let line = self.login_account(cx).unwrap_or_else(|| {
            format!(
                "Every thread with {} shares the login.",
                self.agent_name(cx)
            )
            .into()
        });
        let thread = self.thread.clone();
        let agent_id = self.agent_id.clone();
        let dialog = cx.new(|cx| LoginDialog::new(thread, agent_id, line, cx));
        let subscription =
            cx.subscribe_in(&dialog, window, |this, _, _: &DismissEvent, window, cx| {
                this.login_dialog = None;
                window.focus(&this.focus_handle(cx), cx);
                cx.notify();
            });
        window.focus(&dialog.focus_handle(cx), cx);
        self.login_dialog = Some((dialog, subscription));
        cx.notify();
    }

    pub(super) fn render_login_dialog(&self) -> Option<AnyElement> {
        let (dialog, _) = self.login_dialog.as_ref()?;
        Some(
            deferred(
                anchored()
                    .position(gpui::point(px(0.), px(0.)))
                    .child(dialog.clone()),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }

    /// While the composer mentions an image and the shown model takes none (`_meta`'s
    /// `supportsImages` flag), a warning says so above the composer. The send isn't blocked:
    /// only some models read them.
    pub(super) fn render_no_images_notice(&self, cx: &mut Context<Self>) -> Option<ComposerNotice> {
        if !self
            .mentions
            .values()
            .any(|mention| matches!(mention, Mention::Image(_)))
        {
            return None;
        }
        // The chip's, so the notice appears as early as its model does.
        let options = self.shown_options(cx);
        let (model, _) = model_and_effort(&options);
        let acp::SessionConfigKind::Select(select) = &model?.kind else {
            return None;
        };
        let takes_images = crate::model_picker::raw_choices(&select.options)
            .into_iter()
            .find(|(_, value, _, _)| **value == select.current_value)
            .and_then(|(_, _, _, meta)| crate::model_picker::devin::takes_images(meta));
        if takes_images != Some(false) {
            return None;
        }
        Some(ComposerNotice::new(
            "no-images-notice",
            Severity::Warning,
            "This model takes no images.",
        ))
    }

    /// The thread's error, the notice next to the message (`design/thread-callouts`, 1 C).
    pub(super) fn render_errors(&self, cx: &mut Context<Self>) -> Option<ComposerNotice> {
        // A failed turn says so where its reply stopped (`failed_turns.rs`), one whose agent
        // stopped in the middle of it too.
        let start_error = match self.thread.read(cx).status() {
            ConnectionStatus::Failed(error)
                if !self.agent_stopped_mid_turn(cx)
                    && self.waits_for_account(cx).is_none()
                    && self.dismissed_start_error.as_ref() != Some(error) =>
            {
                Some(error.clone())
            }
            _ => None,
        };
        let (source, title, description): (ErrorSource, SharedString, Option<SharedString>) =
            if let Some(error) = start_error {
                (
                    ErrorSource::Start(error.clone()),
                    format!("{} couldn't start", self.agent_name(cx)).into(),
                    Some(error),
                )
            } else if let Some(error) = &self.continue_error {
                (ErrorSource::Continue, error.clone(), None)
            } else if let Some(error) = &self.replace_error {
                (
                    ErrorSource::Replace,
                    "Couldn't start the thread that way".into(),
                    Some(error.clone()),
                )
            } else if let Some(error) = &self.attachment_error {
                (ErrorSource::Attachment, error.clone(), None)
            } else {
                return None;
            };
        let error_text = description.clone().unwrap_or_else(|| title.clone());
        let key = description.as_ref().map_or_else(
            || title.clone(),
            |description| format!("{title}\n{description}").into(),
        );
        let expanded = self.expanded_error.as_ref() == Some(&key);
        let description = description
            .map(|description| self.render_error_text(description, key, expanded, None, cx));
        // × removes it, and what it stood before shows: another error, or the plain composer.
        let dismiss = cx.listener(move |this, _: &ClickEvent, _, cx| {
            match &source {
                ErrorSource::Start(error) => this.dismissed_start_error = Some(error.clone()),
                ErrorSource::Continue => this.continue_error = None,
                ErrorSource::Replace => this.replace_error = None,
                ErrorSource::Attachment => this.attachment_error = None,
            }
            cx.notify();
        });
        Some(
            ComposerNotice::new("composer-error", Severity::Error, title)
                .when_some(description, ComposerNotice::description)
                .icon_button(
                    "copy-error",
                    CopyButton::new("copy-error", error_text)
                        .icon_size(IconSize::Small)
                        .tooltip_label("Copy Error Message"),
                )
                .dismiss("dismiss-error", "dismiss-error", "Dismiss", dismiss),
        )
    }

    /// An error's text, as t3code's error banner shows it: a JSON error by its message
    /// ("Overloaded · 529"), and text longer than three lines cut at three, with "Show Full Error", which opens the rest ("Show Less" closes it). Opened, a long
    /// error scrolls in the callout's box, as it did whole. In a failed turn's box, that
    /// turn's record is `failed_turn`.
    pub(super) fn render_error_text(
        &self,
        text: SharedString,
        key: SharedString,
        expanded: bool,
        failed_turn: Option<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown: SharedString = json_error_message(&text).map_or(text.clone(), Into::into);
        let expandable = can_expand(&text, &shown);
        let text_color = cx.theme().colors().text_muted;
        let body = if expanded {
            div()
                .id("error-text")
                .max_h_32()
                .overflow_y_scroll()
                .child(text)
        } else {
            div()
                .id("error-text")
                .when(expandable, |this| {
                    this.line_clamp(ERROR_LINES).text_ellipsis()
                })
                .child(shown)
        };
        v_flex()
            .w_full()
            .min_w_0()
            .items_start()
            .child(
                body.debug_selector(|| "error-text".into())
                    .w_full()
                    .text_color(text_color),
            )
            .when(expandable, |this| {
                this.child(
                    div()
                        .mt_1()
                        // The button's own padding, so its words start where the error's do.
                        .ml_neg_1()
                        .debug_selector(|| "toggle-full-error".into())
                        .child(
                            Button::new(
                                "toggle-full-error",
                                if expanded {
                                    "Show Less"
                                } else {
                                    "Show Full Error"
                                },
                            )
                            .style(ButtonStyle::Transparent)
                            .label_size(LabelSize::Small)
                            .color(Color::Muted)
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, _, cx| {
                                    this.expanded_error = (this.expanded_error.as_ref()
                                        != Some(&key))
                                    .then(|| key.clone());
                                    if let Some(record) = failed_turn {
                                        this.hold_scroll_for_toggle();
                                        this.remeasure_failure(record);
                                    }
                                    cx.notify();
                                },
                            )),
                        ),
                )
            })
            .into_any_element()
    }
}

/// Whether an error's text takes lines of its own rather than standing beside a title: it's
/// shown shorter, cut until it's opened, or has line breaks.
pub(super) fn is_long_error(text: &str) -> bool {
    text.trim().contains('\n') || json_error_message(text).is_some() || can_expand(text, text)
}

fn without_full_stop(text: &str) -> &str {
    text.trim_end().trim_end_matches('.')
}

/// What stands in the composer's place while the thread's machine isn't connected. A thread
/// kept in the machine's local copy shows while the app first connects, which reads as
/// connecting, not offline (`server_client/local_copy.rs`).
pub(super) fn offline_text(label: &str, status: &MachineStatus) -> String {
    let text = unreachable_text(label, status);
    match status {
        MachineStatus::NeedsUpdate { .. } | MachineStatus::Attention { .. } => text,
        MachineStatus::Connecting => {
            format!("{text} New messages can be sent once it's connected.")
        }
        MachineStatus::Reconnecting(_) | MachineStatus::Online => {
            format!("{text} New messages can be sent once it reconnects.")
        }
    }
}

/// Why nothing of the machine's can be opened now.
pub(crate) fn unreachable_text(label: &str, status: &MachineStatus) -> String {
    match status {
        MachineStatus::NeedsUpdate { server_version } => format!(
            "Update {label} to open. Its server runs agentZ {server_version}, too old for this \
             app. Update it in Settings › Machines."
        ),
        MachineStatus::Reconnecting(error) => {
            format!("{label} is offline: {}.", without_full_stop(error))
        }
        // Retrying won't help until something is done, which the hint says.
        MachineStatus::Attention { error, hint } => {
            let offline = format!("{label} is offline: {}.", without_full_stop(error));
            match hint {
                Some(hint) => format!("{offline} {}.", without_full_stop(hint)),
                None => offline,
            }
        }
        MachineStatus::Connecting => format!("Connecting to {label}…"),
        MachineStatus::Online => format!("{label} is offline."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_offline_machine_says_why_in_one_sentence() {
        let refused = MachineStatus::Reconnecting("connecting to devbox1: refused".into());
        assert_eq!(
            offline_text("devbox1", &refused),
            "devbox1 is offline: connecting to devbox1: refused. New messages can be sent once it \
             reconnects."
        );
        let unpaired = MachineStatus::Attention {
            error: "This browser isn't paired with it.".into(),
            hint: Some("Add it again with a new code.".into()),
        };
        assert_eq!(
            offline_text("devbox1", &unpaired),
            "devbox1 is offline: This browser isn't paired with it. Add it again with a new code."
        );
    }
}
