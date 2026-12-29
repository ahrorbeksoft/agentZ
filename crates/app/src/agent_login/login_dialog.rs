//! A thread's login after a message, in the shell's modal layer over the thread
//! ([`LoginDialog`]).

use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::ConnectionStatus;
use gpui::{
    AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    SharedString, Subscription, Window, div,
};
use ui::prelude::*;

use super::layouts::{PARTS_GAP, back_button, login_foot, login_head};
use super::{AgentLogin, CARD_WIDTH, DIALOG_KEY_CONTEXT, LoginLayout, LoginStep};
use crate::dialog_layout::{DialogFrame, FooterRole, dialog_body, dialog_surface, footer_button};
use crate::quick_loading::loading_line;
use crate::settings_page::logged_in_title;
use crate::status_marks::render_failed_icon;
use crate::thread_entity::AgentThread;

/// A thread's login after a message: Add Account's dialog over the thread, titled "Log in to
/// …", with the ways to log in, then the picked one's step, then who it's logged in as, with Done.
/// The thread's "needs a login" line opens it; it doesn't open by itself.
pub struct LoginDialog {
    thread: Entity<AgentThread>,
    login: Entity<AgentLogin>,
    agent_id: Option<AgentId>,
    focus_handle: FocusHandle,
    /// From the first render on: what had the keys can go with its step.
    _focus_lost: Option<Subscription>,
    _subscriptions: [Subscription; 2],
}

impl LoginDialog {
    /// `account` is the one the login is for, while the agent has more than one.
    pub fn new(
        thread: Entity<AgentThread>,
        agent_id: Option<AgentId>,
        account: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        let login = cx.new(|cx| {
            let mut login =
                AgentLogin::new(thread.clone(), LoginLayout::Dialog, agent_id.clone(), cx);
            login.set_account(account, cx);
            login
        });
        let subscriptions = [
            cx.observe(&thread, |_, _, cx| cx.notify()),
            cx.observe(&login, |_, _, cx| cx.notify()),
        ];
        Self {
            thread,
            login,
            agent_id,
            focus_handle: cx.focus_handle(),
            _focus_lost: None,
            _subscriptions: subscriptions,
        }
    }

    /// The dialog going away, by Cancel, Escape, a click beside it or its thread closing: a
    /// login under way stops with it.
    pub(crate) fn will_dismiss(&mut self, cx: &mut Context<Self>) {
        if self.thread.read(cx).status() == &ConnectionStatus::AuthRequired {
            self.login.update(cx, |login, cx| login.back(cx));
        }
    }

    /// Whether a login is under way, which the user may be in the browser for.
    pub(crate) fn is_logging_in(&self, cx: &App) -> bool {
        self.thread.read(cx).status() == &ConnectionStatus::AuthRequired
            && self.login.read(cx).step(cx) == LoginStep::InProgress
    }

    /// Enter presses the main button: Done, or Log In.
    fn confirm(&mut self, cx: &mut Context<Self>) {
        match self.thread.read(cx).status() {
            ConnectionStatus::Ready => cx.emit(DismissEvent),
            ConnectionStatus::AuthRequired => self.login.update(cx, |login, cx| login.submit(cx)),
            ConnectionStatus::Connecting | ConnectionStatus::Failed(_) => {}
        }
    }

    /// The body, Back and the other buttons by where the agent stands: logging in, starting again with the
    /// login, logged in, or failed to start.
    fn render_content(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, Option<AnyElement>, Vec<AnyElement>) {
        let thread = self.thread.read(cx);
        let agent_name = thread.agent_name().clone();
        let status = thread.status().clone();
        let auth_status = thread.auth_status().cloned();
        let cancel = |cx: &mut Context<Self>| {
            footer_button(
                "login-dialog-cancel",
                "Cancel",
                FooterRole::Cancel,
                false,
                cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                window,
            )
        };
        let centered = |children: Vec<AnyElement>| {
            v_flex()
                .py_4()
                .items_center()
                .gap_2p5()
                .text_center()
                .children(children)
                .into_any_element()
        };
        match status {
            ConnectionStatus::Ready => {
                let method = self
                    .login
                    .read(cx)
                    .chosen_method()
                    .map(|method| method.name().to_string());
                let title = logged_in_title(auth_status.as_ref(), method.as_deref());
                let body = centered(vec![
                    Icon::new(IconName::Check)
                        .size(IconSize::Medium)
                        .color(Color::Success)
                        .into_any_element(),
                    div()
                        .debug_selector(|| "login-dialog-logged-in".into())
                        .child(Label::new(title))
                        .into_any_element(),
                ]);
                let done = footer_button(
                    "login-dialog-done",
                    "Done",
                    FooterRole::Primary,
                    false,
                    cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                    window,
                );
                (body, None, vec![done])
            }
            ConnectionStatus::Connecting => {
                let body = div()
                    .py_4()
                    .child(
                        loading_line(format!("Starting {agent_name}…"))
                            .label_size(LabelSize::Default),
                    )
                    .into_any_element();
                (body, None, vec![cancel(cx)])
            }
            ConnectionStatus::Failed(error) => {
                let body = centered(vec![
                    render_failed_icon()
                        .size(IconSize::Medium)
                        .into_any_element(),
                    Label::new(format!("Couldn't start {agent_name}")).into_any_element(),
                    Label::new(error)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .into_any_element(),
                ]);
                (body, None, vec![cancel(cx)])
            }
            ConnectionStatus::AuthRequired => {
                let step = self.login.read(cx).step(cx);
                let back = (step != LoginStep::Choosing).then(|| {
                    let login = self.login.clone();
                    // The step's field goes, and Escape still closes the dialog.
                    let focus_handle = self.focus_handle.clone();
                    back_button(
                        "login-dialog-back",
                        move |_, window, cx| {
                            login.update(cx, |login, cx| login.back(cx));
                            window.focus(&focus_handle, cx);
                        },
                        window,
                    )
                });
                let mut buttons = vec![cancel(cx)];
                if let LoginStep::Entering { can_submit } = step {
                    let login = self.login.clone();
                    buttons.push(footer_button(
                        "login-dialog-log-in",
                        "Log In",
                        FooterRole::Primary,
                        !can_submit,
                        move |_, _, cx| login.update(cx, |login, cx| login.submit(cx)),
                        window,
                    ));
                }
                (self.login.clone().into_any_element(), back, buttons)
            }
        }
    }
}

impl EventEmitter<DismissEvent> for LoginDialog {}

impl Focusable for LoginDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for LoginDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self._focus_lost.is_none() {
            self._focus_lost = Some(cx.on_focus_lost(window, |this, window, cx| {
                window.focus(&this.focus_handle, cx)
            }));
        }
        let agent_name = self.thread.read(cx).agent_name().clone();
        let (body, back, buttons) = self.render_content(window, cx);
        let line = (self.thread.read(cx).status() != &ConnectionStatus::Ready)
            .then(|| self.login.read(cx).head_line(window, cx));
        let head = login_head(
            self.agent_id.as_ref(),
            format!("Log in to {agent_name}"),
            line,
            window,
            cx,
        );
        dialog_surface(DialogFrame::Card, CARD_WIDTH, window, cx)
            .key_context(DIALOG_KEY_CONTEXT)
            .debug_selector(|| "login-dialog".into())
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| this.confirm(cx)))
            .text_ui(cx)
            .child(dialog_body(window).gap(PARTS_GAP).child(head).child(body))
            .child(login_foot(back, buttons, window, cx))
    }
}
