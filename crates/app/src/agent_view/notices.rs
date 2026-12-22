//! The notices in the conversation's tail: archived, snoozed, offline, restoring, not sent,
//! logins and lost history, and the thread's errors.

use std::path::PathBuf;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::Request;
use agentz_protocol::thread::{
    ConnectionStatus, Entry, FailedMessage, LostHistory, SessionRestore,
};
use gpui::{
    AnyElement, App, ClickEvent, Context, DismissEvent, Focusable, Window, anchored, deferred,
};
use projects::ThreadId;
use ui::{Callout, CopyButton, Severity, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::agent_login::{LoginDialog, method_button_label, method_description};
use crate::controls::{ActionButton, ActionStyle};
use crate::mention_menu::Mention;
use crate::model_picker::{model_and_effort, session_start_options};
use crate::server_client::MachineStatus;
use crate::settings_page::account_entry;
use crate::snooze;

use super::composer::COMPOSER_RADIUS;
use super::{AgentView, AgentViewEvent, MAX_CONTENT_WIDTH};

mod error_text;

use error_text::{ERROR_LINES, can_expand, json_error_message};

impl AgentView {
    /// The conversation's column, which these notices share with the composer.
    fn notice_column(&self, child: AnyElement) -> AnyElement {
        h_flex()
            .w_full()
            .px(if self.in_mobile_shell {
                px(8.)
            } else {
                px(16.)
            })
            .pb_2()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .max_w(MAX_CONTENT_WIDTH)
                    .min_w_0()
                    .child(child),
            )
            .into_any_element()
    }

    /// Zed's notice for agents that continue a session without showing its earlier messages.
    /// Takes the composer's place while the thread is archived, like t3code's notice for a
    /// settled thread.
    pub(super) fn render_archived_notice(&self, cx: &mut Context<Self>) -> AnyElement {
        Callout::new()
            .border_position(ui::CalloutBorderPosition::Top)
            .severity(Severity::Info)
            .icon(IconName::Info)
            .title("This thread is archived")
            .description("Unarchive it to send new messages.")
            .actions_slot(
                Button::new("unarchive-thread", "Unarchive")
                    .style(ButtonStyle::Filled)
                    .label_size(LabelSize::Small)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(AgentViewEvent::Unarchive))),
            )
            .into_any_element()
    }

    /// While the thread is snoozed, an Info callout like the archived thread's says when it
    /// comes back, with Wake Now. The composer stays: a message wakes it.
    pub(super) fn render_snooze_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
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
        Some(
            div()
                .debug_selector(|| "snooze-notice".into())
                .px_2()
                .pb_2()
                .child(
                    Callout::new()
                        .severity(Severity::Info)
                        .icon(IconName::Info)
                        .title(format!("Snoozed until {}", snooze::wake_time(until, now)))
                        .description(
                            "It comes back to the list then. Sending a message wakes it now.",
                        )
                        .actions_slot(
                            div().debug_selector(|| "snooze-notice-wake".into()).child(
                                Button::new("snooze-notice-wake", "Wake Now")
                                    .style(ButtonStyle::Filled)
                                    .label_size(LabelSize::Small)
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.store.update(cx, |store, cx| {
                                            store.wake_thread(thread_id, cx)
                                        });
                                    })),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// While the thread's machine is unreachable, in place of the message editor. The draft
    /// stays in the editor for when it's back.
    pub(super) fn render_offline_notice(&self, cx: &mut Context<Self>) -> AnyElement {
        let client = self.client.read(cx);
        let (title, description) = offline_notice_text(client.label(), client.status());
        Callout::new()
            .border_position(ui::CalloutBorderPosition::Top)
            .severity(Severity::Warning)
            .icon(IconName::Disconnected)
            .title(title)
            .description(description)
            .into_any_element()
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
    /// Retry, which sends it once the agent is ready for it: after a login, when it asked for
    /// one (Zed's `retry_button`).
    pub(super) fn render_not_sent(&self, index: usize, cx: &Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        // Without the conversation, it goes only if the user wants it to.
        let retry_label = match thread.failed_message()? {
            FailedMessage::LostHistory => "Resend with Context",
            FailedMessage::NeedsLogin | FailedMessage::TurnFailed => "Retry",
        };
        let last_message = thread
            .entries()
            .iter()
            .rposition(|entry| matches!(entry, Entry::UserMessage(_)))?;
        if last_message != index {
            return None;
        }
        let can_retry = thread.status() == &ConnectionStatus::Ready && !thread.is_working();
        Some(
            h_flex()
                .debug_selector(|| "message-not-sent".into())
                .gap_1()
                .child(
                    Icon::new(IconName::Warning)
                        .size(IconSize::XSmall)
                        .color(Color::Error),
                )
                .child(
                    Label::new("Not sent")
                        .size(LabelSize::XSmall)
                        .color(Color::Error),
                )
                .child(Label::new("·").size(LabelSize::XSmall).color(Color::Muted))
                .child(
                    div().debug_selector(|| "retry-message".into()).child(
                        Button::new("retry-message", retry_label)
                            .style(ButtonStyle::Transparent)
                            .label_size(LabelSize::XSmall)
                            .color(Color::Accent)
                            .disabled(!can_retry)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.thread
                                    .update(cx, |thread, cx| thread.retry_message(cx));
                            })),
                    ),
                )
                .into_any_element(),
        )
    }

    /// After a message, the agent's login is a line over the composer offering each of its
    /// ways to log in, as Zed's "Authentication Required" callout does: the first one filled,
    /// at the end. Each opens the login dialog on its step.
    pub(super) fn render_login_notice(
        &self,
        has_rows: bool,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if !has_rows || !self.needs_login(cx) {
            return None;
        }
        let agent_name = self.agent_name(cx);
        let methods = self.thread.read(cx).auth_methods().to_vec();
        let buttons = methods
            .into_iter()
            .enumerate()
            .rev()
            .map(|(method_index, method)| {
                let id = method.id().0.to_string();
                let description = method_description(&method, &agent_name);
                let selector = format!("login-notice-method-{id}");
                div()
                    .id(SharedString::from(format!("login-notice-method-{id}")))
                    .debug_selector(move || selector)
                    .when_some(description, |this, description| {
                        this.tooltip(Tooltip::text(description))
                    })
                    .child(
                        ActionButton::new(
                            SharedString::from(format!("login-notice-button-{id}")),
                            method_button_label(&method),
                        )
                        .style(if method_index == 0 {
                            ActionStyle::Primary
                        } else {
                            ActionStyle::Outline
                        })
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.open_login_dialog(window, cx);
                                if let Some((dialog, _)) = &this.login_dialog {
                                    let method = method.clone();
                                    dialog
                                        .update(cx, |dialog, cx| dialog.choose(method, window, cx));
                                }
                            },
                        )),
                    )
            });
        Some(
            div()
                .debug_selector(|| "login-notice".into())
                .px_2()
                .pb_2()
                .child(
                    Callout::new()
                        .severity(Severity::Info)
                        .title(format!("{agent_name} needs a login to answer"))
                        .actions_slot(h_flex().gap_1().flex_wrap().children(buttons)),
                )
                .into_any_element(),
        )
    }

    /// The agent couldn't load the thread's conversation, so messages sent here wait ("Not sent
    /// · Resend with Context"): a line over the composer says why.
    pub(super) fn render_lost_history_notice(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if self.is_archived {
            return None;
        }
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
            self.notice_column(
                div()
                    .debug_selector(|| "lost-history-notice".into())
                    .child(
                        Callout::new()
                            .severity(Severity::Warning)
                            .title("Conversation not loaded")
                            .description(description),
                    )
                    .into_any_element(),
            ),
        )
    }

    /// Zed's session notices: each of the agent's notices as a callout, oldest first, until
    /// it's dismissed. Past 192px the list scrolls.
    pub(super) fn render_session_notices(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let notices = self.thread.read(cx).notices();
        if notices.is_empty() {
            return None;
        }
        let callouts: Vec<AnyElement> = notices
            .iter()
            .map(|notice| {
                let id = notice.id;
                let (severity, icon) = match notice.severity {
                    acp::NoticeSeverity::Info => (Severity::Info, Some(IconName::Info)),
                    acp::NoticeSeverity::Warning => (Severity::Warning, Some(IconName::Warning)),
                    acp::NoticeSeverity::Error => (Severity::Error, Some(IconName::XCircle)),
                    _ => (Severity::Info, None),
                };
                let callout = Callout::new()
                    .severity(severity)
                    .title(notice.title.clone())
                    .when_some(icon, Callout::icon)
                    .when_some(notice.description.clone(), Callout::description)
                    .scrollable_description(false)
                    .dismiss_action(
                        div()
                            .debug_selector(move || format!("dismiss-session-notice-{id}"))
                            .child(
                                IconButton::new(("dismiss-session-notice", id), IconName::Close)
                                    .icon_size(IconSize::Small)
                                    .icon_color(Color::Muted)
                                    .aria_label(format!("Dismiss notice: {}", notice.title))
                                    .tooltip(Tooltip::text("Dismiss Notice"))
                                    .on_click(cx.listener(
                                        move |this, event: &ClickEvent, window, cx| {
                                            this.thread.update(cx, |thread, cx| {
                                                thread.dismiss_notice(id, cx)
                                            });
                                            if event.is_keyboard() {
                                                window.focus(&this.composer.focus_handle(cx), cx);
                                            }
                                        },
                                    )),
                            ),
                    );
                div()
                    .id(("session-notice", id))
                    .w_full()
                    .flex_none()
                    .child(callout)
                    .into_any_element()
            })
            .collect();
        Some(
            self.notice_column(
                v_flex()
                    .id("session-notices")
                    .debug_selector(|| "session-notices".into())
                    .w_full()
                    .flex_shrink_0()
                    .max_h(rems_from_px(192_f32))
                    .overflow_y_scroll()
                    .children(callouts)
                    .into_any_element(),
            ),
        )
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
    pub(super) fn render_no_images_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self
            .mentions
            .values()
            .any(|mention| matches!(mention, Mention::Image(_)))
        {
            return None;
        }
        // The shown agent's options, with the account's start options while the session's
        // aren't in yet — the chip's fallback, so the notice appears as early as it does.
        let start_options;
        let options = match self.shown_agent(cx) {
            Some((agent_id, account)) if self.thread.read(cx).config_options().is_empty() => {
                start_options = session_start_options(
                    &self.client.read(cx).account_settings(&agent_id, account),
                );
                &start_options
            }
            _ => self.thread.read(cx).config_options(),
        };
        let (model, _) = model_and_effort(options);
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
        Some(
            div()
                .debug_selector(|| "no-images-notice".into())
                .child(
                    Callout::new()
                        .severity(Severity::Warning)
                        .icon(IconName::Warning)
                        .title("This model takes no images."),
                )
                .into_any_element(),
        )
    }

    pub(super) fn render_errors(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let line_height = window.line_height();
        // The limit notice says it instead, even once closed.
        let at_limit = self.limit_reached(crate::clock::now(), cx).is_some();
        let thread = self.thread.read(cx);
        let verification_url = thread.verification_url().cloned();
        let can_retry = thread.failed_message().is_some()
            && thread.status() == &ConnectionStatus::Ready
            && !thread.is_working();
        // A message that didn't get through has its Retry under it.
        let (title, description, verification_link, retries): (
            SharedString,
            Option<SharedString>,
            Option<SharedString>,
            bool,
        ) = if let ConnectionStatus::Failed(error) = thread.status() {
            (
                format!("{} couldn't start", self.agent_name(cx)).into(),
                Some(error.clone()),
                None,
                false,
            )
        } else if let Some(error) = thread.turn_error().filter(|_| !at_limit) {
            let title = if verification_url.is_some() {
                "Google account verification required".into()
            } else {
                "The agent stopped with an error".into()
            };
            (title, Some(error.clone()), verification_url, can_retry)
        } else if let Some(error) = &self.continue_error {
            (error.clone(), None, None, false)
        } else if let Some(error) = &self.replace_error {
            (
                "Couldn't start the thread that way".into(),
                Some(error.clone()),
                None,
                false,
            )
        } else if let Some(error) = &self.attachment_error {
            (error.clone(), None, None, false)
        } else {
            return None;
        };
        let error_text = description.clone().unwrap_or_else(|| title.clone());
        let key = description.as_ref().map_or_else(
            || title.clone(),
            |description| format!("{title}\n{description}").into(),
        );
        if self.dismissed_errors.contains(&key) {
            return None;
        }
        // On the title's line before copy and ×, as Zed's thread errors put Retry and
        // Authenticate: Filled, 22 px, with 12 px labels (`design/thread-callouts`, 2 A).
        let actions = h_flex()
            .gap_0p5()
            .when_some(verification_link, |actions, url| {
                actions.child(
                    div()
                        .debug_selector(|| "verify-google-account".into())
                        .child(
                            Button::new("verify-google-account", "Verify Google Account")
                                .style(ButtonStyle::Filled)
                                .label_size(LabelSize::Small)
                                .end_icon(Icon::new(IconName::ArrowUpRight).size(IconSize::XSmall))
                                .on_click(move |_, _, cx| cx.open_url(&url)),
                        ),
                )
            })
            .when(retries, |actions| {
                actions.child(
                    div().debug_selector(|| "retry-turn".into()).child(
                        Button::new("retry-turn", "Retry")
                            .style(ButtonStyle::Filled)
                            .label_size(LabelSize::Small)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.thread
                                    .update(cx, |thread, cx| thread.retry_message(cx));
                            })),
                    ),
                )
            })
            .child(
                div().debug_selector(|| "copy-error".into()).child(
                    CopyButton::new("copy-error", error_text)
                        .icon_size(IconSize::Small)
                        .tooltip_label("Copy Error Message"),
                ),
            )
            .child(
                div().debug_selector(|| "dismiss-error".into()).child(
                    IconButton::new("dismiss-error", IconName::Close)
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Muted)
                        .tooltip(Tooltip::text("Dismiss"))
                        .on_click({
                            let key = key.clone();
                            cx.listener(move |this, _, _, cx| {
                                this.dismissed_errors.insert(key.clone());
                                cx.notify();
                            })
                        }),
                ),
            );
        let description = description.map(|description| {
            let expanded = self.expanded_error.as_ref() == Some(&key);
            self.render_error_text(description, key, expanded, cx)
        });
        // The composer card's top section (`design/thread-callouts`, 1 C): Zed's error
        // callout drawn here rather than with `Callout`, whose square tint would stick out
        // of the card's rounded corners; × removes it and the composer is plain again.
        let colors = cx.theme().colors();
        Some(
            h_flex()
                .debug_selector(|| "composer-error".into())
                .w_full()
                .min_w_0()
                .p_2()
                .gap_2()
                .items_start()
                .rounded_t(COMPOSER_RADIUS - px(1.))
                .border_b_1()
                .border_color(colors.border)
                .bg(cx.theme().status().error.opacity(0.08))
                .child(
                    h_flex().h(line_height).child(
                        Icon::new(IconName::XCircle)
                            .size(IconSize::Small)
                            .color(Color::Error),
                    ),
                )
                .child(
                    v_flex()
                        .min_w_0()
                        .w_full()
                        .child(
                            h_flex()
                                .min_h(line_height)
                                .w_full()
                                .gap_1()
                                .justify_between()
                                .flex_wrap()
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .child(Label::new(title).size(LabelSize::Small)),
                                )
                                .child(actions),
                        )
                        .children(
                            description.map(|description| {
                                div().w_full().text_ui_sm(cx).child(description)
                            }),
                        ),
                )
                .into_any_element(),
        )
    }

    /// An error's text, as t3code's error banner shows it: a JSON error by its message
    /// ("Overloaded · 529"), and text with line breaks or longer than three lines cut at three,
    /// with "Show Full Error", which opens the rest ("Show Less" closes it). Opened, a long
    /// error scrolls in the callout's box, as it did whole.
    fn render_error_text(
        &self,
        text: SharedString,
        key: SharedString,
        expanded: bool,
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
                                    cx.notify();
                                },
                            )),
                        ),
                )
            })
            .into_any_element()
    }
}

/// What stands in the composer's place while the thread's machine isn't connected. A thread
/// kept in the machine's local copy shows while the app first connects, which reads as
/// connecting, not offline (`server_client/local_copy.rs`).
pub(super) fn offline_notice_text(label: &str, status: &MachineStatus) -> (String, String) {
    match status {
        MachineStatus::NeedsUpdate { server_version } => (
            format!("Update {label} to open"),
            format!(
                "Its server runs agentZ {server_version}, too old for this app. Update it in \
                 Settings › Machines."
            ),
        ),
        MachineStatus::Attention { error, .. } | MachineStatus::Reconnecting(error) => (
            format!("{label} is offline"),
            format!("{error}. New messages can be sent once it reconnects."),
        ),
        MachineStatus::Connecting => (
            format!("Connecting to {label}…"),
            "New messages can be sent once it's connected.".to_string(),
        ),
        MachineStatus::Online => (
            format!("{label} is offline"),
            "New messages can be sent once it reconnects.".to_string(),
        ),
    }
}
