//! agentZ's own dialog for confirming what can't simply be done again, such as logging out of an
//! agent: an icon in the accent's tint, or a warning's in amber, beside the question, what will
//! happen, an optional box, and Cancel beside the main button. The icon and the button are red
//! where it deletes something. It sits in the shell's modal layer, centered, as t3code's dialogs
//! do.

use std::cell::Cell;
use std::rc::Rc;

use agentz_protocol::accounts::AccountStatus;
use gpui::{
    AnyElement, App, Context, DismissEvent, EventEmitter, FocusHandle, Focusable, KeyBinding,
    SharedString, Window,
};
use ui::{Checkbox, ToggleState, prelude::*};

use crate::dialog_layout::{
    DialogFrame, FooterRole, dialog_body, dialog_footer, dialog_surface, footer_button,
    question_heading, question_line,
};
use crate::form_fields::focus_next_answer;

const KEY_CONTEXT: &str = "ConfirmDialog";
/// Also the width of the prompts `ui_prompt` draws, which confirm things too.
pub(crate) const CONFIRM_WIDTH: Pixels = px(380.);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
    bind_answer_keys(KEY_CONTEXT, cx);
}

/// The arrows between a question's answers, which sit side by side with the main one at the
/// right end (`form_fields::focus_next_answer`).
pub(crate) fn bind_answer_keys(context: &'static str, cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("left", menu::SelectPrevious, Some(context)),
        KeyBinding::new("up", menu::SelectPrevious, Some(context)),
        KeyBinding::new("right", menu::SelectNext, Some(context)),
        KeyBinding::new("down", menu::SelectNext, Some(context)),
    ]);
}

/// What to ask, and what to do when the user agrees.
#[derive(Clone)]
pub struct ConfirmRequest {
    pub icon: IconName,
    pub title: SharedString,
    pub message: SharedString,
    /// Under the message, smaller: what went wrong, when that's why it asks.
    pub detail: Option<SharedString>,
    pub confirm_label: SharedString,
    pub cancel_label: SharedString,
    pub on_confirm: Rc<dyn Fn(&mut Window, &mut App)>,
    /// Whether it deletes something for good, which its icon and its main button say in red.
    /// Logging out, stopping and restarting can be undone, and have the accent, as any dialog's
    /// main button.
    pub is_destructive: bool,
    /// A box under the message, which `on_confirm` reads.
    pub check: Option<ConfirmCheck>,
    /// Whether it shows without the user having just asked for it. An Enter meant for what they
    /// were typing in as it came up doesn't answer it then: only its button does.
    pub opens_by_itself: bool,
}

/// A box in the dialog: its label, muted words after it, and whether it's ticked, which the
/// dialog changes and the request's `on_confirm` reads.
#[derive(Clone)]
pub struct ConfirmCheck {
    pub label: SharedString,
    pub detail: Option<SharedString>,
    pub ticked: Rc<Cell<bool>>,
}

impl ConfirmRequest {
    /// Logging out of an agent, from its page or a thread. It affects every thread with it.
    pub fn logout(agent_name: &str, on_confirm: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self {
            icon: IconName::Exit,
            title: format!("Log out of {agent_name}?").into(),
            message: "Running threads that share this login stop. Thread history is kept. You \
                      can log in again any time."
                .into(),
            confirm_label: "Log Out".into(),
            detail: None,
            cancel_label: "Cancel".into(),
            is_destructive: false,
            on_confirm: Rc::new(on_confirm),
            check: None,
            opens_by_itself: false,
        }
    }

    /// Logging out of one of an agent's accounts. The External account is the agent's own
    /// login, which its CLI shares.
    pub fn account_logout(
        account_name: &str,
        agent_name: &str,
        is_external: bool,
        on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        let message = if is_external {
            format!(
                "This is {agent_name}'s own login, so its CLI is logged out too. Running threads \
                 on it stop. Thread history is kept."
            )
        } else {
            "Running threads on it stop, and ask to log in again. Thread history is kept. The \
             account stays, to log in again any time."
                .to_string()
        };
        Self {
            icon: IconName::Exit,
            title: format!("Log out of {account_name}?").into(),
            message: message.into(),
            confirm_label: "Log Out".into(),
            detail: None,
            cancel_label: "Cancel".into(),
            is_destructive: false,
            on_confirm: Rc::new(on_confirm),
            check: None,
            opens_by_itself: false,
        }
    }

    /// Using one of an account's limit resets, which can't be given back (decisions.md §9).
    /// `status` is the account's last read, with its windows and resets.
    pub fn use_limit_reset(
        account_name: &str,
        agent_name: &str,
        status: &AccountStatus,
        on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        let mut names: Vec<String> = status
            .windows
            .iter()
            .map(|window| {
                let mut chars = window.label.chars();
                chars
                    .next()
                    .map(|first| first.to_lowercase().chain(chars).collect())
                    .unwrap_or_default()
            })
            .collect();
        let limits = match names.pop() {
            None => "limits".to_string(),
            Some(last) if names.is_empty() => format!("{last} limit"),
            Some(last) => format!("{} and {last} limits", names.join(", ")),
        };
        // Which login it is, when its name doesn't say.
        let mut about: Vec<&str> = status
            .email
            .as_deref()
            .filter(|email| *email != account_name)
            .into_iter()
            .collect();
        about.push(agent_name);
        let spends = match status.limit_resets.map_or(1, |resets| resets.available) {
            1 => "your only reset".to_string(),
            available => format!("one of your {available} resets"),
        };
        Self {
            icon: IconName::RotateCcw,
            title: "Use a limit reset?".into(),
            message: format!(
                "This clears {account_name}'s {limits} now ({}). It uses {spends} and can't be \
                 undone.",
                about.join(", ")
            )
            .into(),
            confirm_label: "Use Reset".into(),
            detail: None,
            cancel_label: "Cancel".into(),
            is_destructive: false,
            on_confirm: Rc::new(on_confirm),
            check: None,
            opens_by_itself: false,
        }
    }

    /// Stop on a thread with `running` subthreads (`design/planned-ui`, topic 6 A): its turn
    /// stops, and with the box, ticked to start with, its subthreads too. `on_confirm` is told
    /// whether the box was ticked.
    pub fn stop_thread(
        title: &str,
        running: usize,
        on_confirm: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        let label = match running {
            1 => "Also stop its subthread".to_string(),
            count => format!("Also stop its {count} subthreads"),
        };
        let ticked = Rc::new(Cell::new(true));
        Self {
            icon: IconName::Stop,
            title: format!("Stop “{title}”?").into(),
            message: "Its turn stops now.".into(),
            confirm_label: "Stop".into(),
            on_confirm: Rc::new({
                let ticked = ticked.clone();
                move |window, cx| on_confirm(ticked.get(), window, cx)
            }),
            detail: None,
            cancel_label: "Cancel".into(),
            is_destructive: false,
            check: Some(ConfirmCheck {
                label: label.into(),
                detail: None,
                ticked,
            }),
            opens_by_itself: false,
        }
    }

    /// Signing out of the agentZ account on the web, with Delete local data ticked to start
    /// with (the user's decision of December 16, 2026: a browser may be a public computer's).
    /// `on_confirm` is told whether it was ticked.
    pub fn agentz_sign_out(on_confirm: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        let ticked = Rc::new(Cell::new(true));
        Self {
            icon: IconName::Exit,
            title: "Sign out of agentZ?".into(),
            message: "Your machines and settings stay in your account.".into(),
            confirm_label: "Sign Out".into(),
            on_confirm: Rc::new({
                let ticked = ticked.clone();
                move |window, cx| on_confirm(ticked.get(), window, cx)
            }),
            detail: None,
            cancel_label: "Cancel".into(),
            is_destructive: false,
            check: Some(ConfirmCheck {
                label: "Delete local data".into(),
                detail: Some("(machines, tokens and settings in this browser)".into()),
                ticked,
            }),
            opens_by_itself: false,
        }
    }

    /// Removing an agentZ account, which deletes its folder.
    pub fn remove_account(
        account_name: &str,
        on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            icon: IconName::Trash,
            title: format!("Remove {account_name}?").into(),
            message: "This deletes the account's login, sessions and history. Its threads stay \
                      in the sidebar, but can't continue."
                .into(),
            confirm_label: "Remove Account".into(),
            detail: None,
            cancel_label: "Cancel".into(),
            is_destructive: true,
            on_confirm: Rc::new(on_confirm),
            check: None,
            opens_by_itself: false,
        }
    }

    /// Picking a machine whose Agent HTTPS exit is off as an account's Network exit
    /// (design/account-sync, topic 6 B): Turn On turns it on there and routes through it.
    pub fn turn_on_https_exit(
        machine_name: &str,
        on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            icon: IconName::Public,
            title: format!("Turn on Agent HTTPS exit on {machine_name}?").into(),
            message: format!(
                "Your machines' agents can then reach Claude, Codex, Devin and Antigravity \
                 through {machine_name}, over Tailscale and this network. Only machines you \
                 pick can use it."
            )
            .into(),
            confirm_label: "Turn On".into(),
            detail: None,
            cancel_label: "Cancel".into(),
            is_destructive: false,
            on_confirm: Rc::new(on_confirm),
            check: None,
            opens_by_itself: false,
        }
    }

    /// Remove from <machine>… on a synced account: its login there goes, and its source keeps
    /// the account.
    pub fn remove_synced_account(
        account_name: &str,
        machine: &str,
        source: &str,
        on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            icon: IconName::Trash,
            title: format!("Remove {account_name} from {machine}?").into(),
            message: format!(
                "This deletes its synced login on {machine}, with its sessions and history \
                 there. {source} keeps the account, and stops syncing it to {machine}."
            )
            .into(),
            confirm_label: "Remove".into(),
            detail: None,
            cancel_label: "Cancel".into(),
            is_destructive: true,
            on_confirm: Rc::new(on_confirm),
            check: None,
            opens_by_itself: false,
        }
    }

    /// Deleting one of agentZ's skills, in Zed's words. There's no trash to move it to on the
    /// server's machine, so it's deleted for good.
    pub fn delete_skill(
        skill_name: &str,
        folder: &str,
        on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            icon: IconName::Trash,
            title: format!("Delete the skill \"{skill_name}\"?").into(),
            message: format!(
                "This will delete {folder} for good. Every agent and account loads this skill, \
                 so it will no longer be available to them either."
            )
            .into(),
            confirm_label: "Delete".into(),
            detail: None,
            cancel_label: "Cancel".into(),
            is_destructive: true,
            on_confirm: Rc::new(on_confirm),
            check: None,
            opens_by_itself: false,
        }
    }

    /// A skill of Shared's, which the machines that use shared settings delete too.
    pub fn delete_shared_skill(
        skill_name: &str,
        folder: &str,
        on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            icon: IconName::Trash,
            title: format!("Delete the skill \"{skill_name}\"?").into(),
            message: format!(
                "This will delete {folder} for good, and every machine that uses shared settings \
                 will delete its copy."
            )
            .into(),
            confirm_label: "Delete".into(),
            detail: None,
            cancel_label: "Cancel".into(),
            is_destructive: true,
            on_confirm: Rc::new(on_confirm),
            check: None,
            opens_by_itself: false,
        }
    }

    /// Settings › Storage's trash on a row: what goes and its size, deleted for good
    /// (design/storage §10).
    pub fn delete_storage(
        title: impl Into<SharedString>,
        message: impl Into<SharedString>,
        on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            icon: IconName::Trash,
            title: title.into(),
            message: message.into(),
            confirm_label: "Delete".into(),
            detail: None,
            cancel_label: "Cancel".into(),
            is_destructive: true,
            on_confirm: Rc::new(on_confirm),
            check: None,
            opens_by_itself: false,
        }
    }

    /// Restarting a server that couldn't hand over to the new one, which stops what it runs
    /// (herdr's "stop the old server now?"). `message` says what restarting starts and stops.
    pub fn restart_after_failed_handoff(
        message: impl Into<SharedString>,
        error: impl Into<SharedString>,
        on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            icon: IconName::StatusFailed,
            title: "Couldn't hand over to the new server".into(),
            message: message.into(),
            detail: Some(error.into()),
            confirm_label: "Restart Server".into(),
            cancel_label: "Keep Running".into(),
            is_destructive: false,
            on_confirm: Rc::new(on_confirm),
            check: None,
            opens_by_itself: true,
        }
    }

    /// Update Server on servers that can't hand off (round topic 8 A in `design/windows/`):
    /// updating restarts them, and `message` says what that stops and how it comes back.
    pub fn restart_to_update(
        title: impl Into<SharedString>,
        message: impl Into<SharedString>,
        on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            icon: IconName::Warning,
            title: title.into(),
            message: message.into(),
            detail: None,
            confirm_label: "Restart and Update".into(),
            cancel_label: "Cancel".into(),
            is_destructive: false,
            on_confirm: Rc::new(on_confirm),
            check: None,
            opens_by_itself: false,
        }
    }

    /// Updating a server whose running turns can't be handed over yet, which stops them.
    pub fn stop_turns_to_update(
        threads: &[String],
        on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        let turns = if threads.len() == 1 {
            "This thread's turn".to_string()
        } else {
            format!("These {} threads' turns", threads.len())
        };
        Self {
            icon: IconName::Warning,
            title: "Stop the running turns and update?".into(),
            message: format!(
                "{turns} will stop: {}. Terminals keep running.",
                threads.join(", ")
            )
            .into(),
            detail: None,
            confirm_label: "Update".into(),
            cancel_label: "Cancel".into(),
            is_destructive: true,
            on_confirm: Rc::new(on_confirm),
            check: None,
            opens_by_itself: true,
        }
    }

    /// Something else that restarts a machine's server, `message` saying what that stops.
    pub fn restart_server(
        title: impl Into<SharedString>,
        message: impl Into<SharedString>,
        confirm_label: &'static str,
        on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            icon: IconName::Warning,
            title: title.into(),
            message: message.into(),
            detail: None,
            confirm_label: confirm_label.into(),
            cancel_label: "Cancel".into(),
            is_destructive: true,
            on_confirm: Rc::new(on_confirm),
            check: None,
            opens_by_itself: false,
        }
    }

    /// Settings › Storage's Clear on the registry's cache or the server's log.
    pub fn clear_storage(
        title: impl Into<SharedString>,
        message: impl Into<SharedString>,
        on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            icon: IconName::Eraser,
            title: title.into(),
            message: message.into(),
            confirm_label: "Clear".into(),
            detail: None,
            cancel_label: "Cancel".into(),
            is_destructive: true,
            on_confirm: Rc::new(on_confirm),
            check: None,
            opens_by_itself: false,
        }
    }
}

/// A question for work that waits for its answer: what to ask, and whether the user agreed,
/// false as the dialog goes any other way.
pub(crate) fn awaited(
    ask: impl FnOnce(Box<dyn Fn(&mut Window, &mut App)>) -> ConfirmRequest,
) -> (ConfirmRequest, impl Future<Output = bool>) {
    let (sender, answer) = futures::channel::oneshot::channel::<()>();
    let sender = Cell::new(Some(sender));
    let request = ask(Box::new(move |_, _| {
        if let Some(sender) = sender.take() {
            sender.send(()).ok();
        }
    }));
    (request, async move { answer.await.is_ok() })
}

pub struct ConfirmDialog {
    focus_handle: FocusHandle,
    request: ConfirmRequest,
}

impl EventEmitter<DismissEvent> for ConfirmDialog {}

impl Focusable for ConfirmDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ConfirmDialog {
    pub fn new(request: ConfirmRequest, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        Self {
            focus_handle,
            request,
        }
    }

    /// Enter, wherever in the dialog the focus is but on one of its buttons.
    fn confirm_with_key(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if !self.request.opens_by_itself {
            self.confirm(window, cx);
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
        (self.request.on_confirm)(window, cx);
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn render_check(check: &ConfirmCheck, cx: &mut Context<Self>) -> AnyElement {
        let ticked = check.ticked.get();
        h_flex()
            .id("confirm-dialog-check")
            .debug_selector(|| "confirm-dialog-check".into())
            .items_start()
            .gap_2()
            .cursor_pointer()
            .on_click(cx.listener({
                let ticked = check.ticked.clone();
                move |_, _, _, cx| {
                    ticked.set(!ticked.get());
                    cx.notify();
                }
            }))
            .child(div().child(Checkbox::new(
                "confirm-dialog-checkbox",
                if ticked {
                    ToggleState::Selected
                } else {
                    ToggleState::Unselected
                },
            )))
            // The detail goes under its label, where a long one wraps instead of running past
            // the dialog's edge.
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        Label::new(check.label.clone())
                            .size(LabelSize::Custom(rems_from_px(13_f32))),
                    )
                    .children(check.detail.clone().map(|detail| {
                        div()
                            .debug_selector(|| "confirm-dialog-check-detail".into())
                            .child(
                                Label::new(detail)
                                    .size(LabelSize::Custom(rems_from_px(13_f32)))
                                    .color(Color::Muted),
                            )
                    })),
            )
            .into_any_element()
    }
}

impl Render for ConfirmDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let check = self
            .request
            .check
            .clone()
            .map(|check| Self::render_check(&check, cx));
        let (role, color) = if self.request.is_destructive {
            (FooterRole::Danger, Color::Error)
        } else {
            (FooterRole::Primary, Color::Accent)
        };
        // The triangle only warns, and is amber wherever it shows; the mark of what failed is
        // red.
        let icon_color = match self.request.icon {
            IconName::Warning => Color::Warning,
            IconName::StatusFailed => Color::Error,
            _ => color,
        };
        dialog_surface(DialogFrame::Card, CONFIRM_WIDTH, window, cx)
            .key_context(KEY_CONTEXT)
            .debug_selector(|| "confirm-dialog".into())
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::confirm_with_key))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(|this, _: &menu::SelectNext, window, cx| {
                focus_next_answer(&this.focus_handle, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &menu::SelectPrevious, window, cx| {
                focus_next_answer(&this.focus_handle, false, window, cx)
            }))
            .child(
                dialog_body(window)
                    .child(question_heading(
                        self.request.icon,
                        icon_color,
                        self.request.title.clone(),
                        window,
                        cx,
                    ))
                    .child(crate::privacy::blur_emails_in_text(
                        "confirm-dialog-message",
                        self.request.message.clone(),
                        question_line,
                        cx,
                    ))
                    .children(self.request.detail.clone().map(|detail| {
                        div()
                            .debug_selector(|| "confirm-dialog-detail".into())
                            .child(
                                Label::new(detail)
                                    .size(LabelSize::XSmall)
                                    .color(Color::Muted),
                            )
                    }))
                    .children(check),
            )
            .child(dialog_footer(
                None,
                vec![
                    footer_button(
                        "confirm-dialog-cancel",
                        self.request.cancel_label.clone(),
                        FooterRole::Cancel,
                        false,
                        cx.listener(|this, _, window, cx| this.cancel(&menu::Cancel, window, cx)),
                        window,
                    ),
                    footer_button(
                        "confirm-dialog-confirm",
                        self.request.confirm_label.clone(),
                        role,
                        false,
                        cx.listener(|this, _, window, cx| this.confirm(window, cx)),
                        window,
                    ),
                ],
                window,
                cx,
            ))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui::TestAppContext;

    use super::*;

    #[gpui::test]
    fn escape_cancels_and_enter_confirms(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            init(cx);
        });
        let confirmed = Rc::new(Cell::new(0));
        let request = {
            let confirmed = confirmed.clone();
            ConfirmRequest::logout("Mock", move |_, _| confirmed.set(confirmed.get() + 1))
        };
        let (dialog, cx) = cx.add_window_view(|window, cx| ConfirmDialog::new(request, window, cx));
        let dismissed = Rc::new(Cell::new(0));
        cx.update(|_, cx| {
            let dismissed = dismissed.clone();
            cx.subscribe(&dialog, move |_, _: &DismissEvent, _| {
                dismissed.set(dismissed.get() + 1)
            })
            .detach();
        });

        cx.simulate_keystrokes("escape");
        assert_eq!((dismissed.get(), confirmed.get()), (1, 0));
        cx.simulate_keystrokes("enter");
        assert_eq!((dismissed.get(), confirmed.get()), (2, 1));
    }

    /// The box shows under the message, ticked, and a click unticks it; Stop then says so.
    #[gpui::test]
    fn the_box_is_ticked_until_clicked(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            init(cx);
        });
        let stopped = Rc::new(Cell::new(None));
        let request = {
            let stopped = stopped.clone();
            ConfirmRequest::stop_thread("Speed up the checkout page", 6, move |all, _, _| {
                stopped.set(Some(all))
            })
        };
        let (_dialog, cx) =
            cx.add_window_view(|window, cx| ConfirmDialog::new(request, window, cx));
        cx.run_until_parked();
        let check = cx.debug_bounds("confirm-dialog-check").expect("the box");
        cx.simulate_click(check.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        assert_eq!(stopped.get(), Some(false));
    }

    /// Sign-out's Delete local data detail is longer than the dialog is wide: it wraps under
    /// its label instead of running past the dialog's edge.
    #[gpui::test]
    fn a_long_check_detail_stays_inside_the_dialog(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            init(cx);
        });
        let request = ConfirmRequest::agentz_sign_out(|_, _, _| {});
        let (_, cx) = cx.add_window_view(|window, cx| ConfirmDialog::new(request, window, cx));
        cx.run_until_parked();
        let dialog = cx.debug_bounds("confirm-dialog").expect("the dialog");
        let detail = cx
            .debug_bounds("confirm-dialog-check-detail")
            .expect("the detail");
        assert!(
            detail.right() <= dialog.right(),
            "the detail ends at {:?}, past the dialog's {:?}",
            detail.right(),
            dialog.right()
        );
    }

    /// A failed server handoff's dialog shows the error under what it says, and Keep Running
    /// (Escape) leaves the server be.
    #[gpui::test]
    fn the_failed_handoff_shows_its_error(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            init(cx);
        });
        let confirmed = Rc::new(Cell::new(0));
        let request = {
            let confirmed = confirmed.clone();
            ConfirmRequest::restart_after_failed_handoff(
                "The server on This Mac is still v0.4.2, so nothing stopped.",
                "The new server didn't take over the terminals.",
                move |_, _| confirmed.set(confirmed.get() + 1),
            )
        };
        let (_, cx) = cx.add_window_view(|window, cx| ConfirmDialog::new(request, window, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("confirm-dialog-detail").is_some());
        cx.simulate_keystrokes("escape");
        assert_eq!(confirmed.get(), 0);
    }
}
