//! A thread's login after a message, in a dialog over the thread ([`LoginDialog`]).

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::ConnectionStatus;
use gpui::{
    AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    MouseButton, SharedString, Subscription, Window, div,
};
use ui::prelude::*;

use super::{AgentLogin, DIALOG_KEY_CONTEXT, LoginLayout, LoginStep};
use crate::controls::dialog_frame;
use crate::dialog_layout::{
    DIALOG_DIM, FooterRole, dialog_body, dialog_footer, dialog_max_height, dialog_title,
    dialog_width, footer_button,
};
use crate::form_fields::tabs_within;
use crate::quick_loading::loading_line;
use crate::settings_page::{ADD_ACCOUNT_DIALOG_WIDTH, logged_in_title};
use crate::status_marks::render_failed_icon;
use crate::thread_entity::AgentThread;

/// A thread's login after a message: Add Account's dialog over the thread, titled "Log in to
/// …", with the methods, then the picked one's step, then who it's logged in as, with Done.
/// The thread's "needs a login" line opens it; it doesn't open by itself.
pub struct LoginDialog {
    thread: Entity<AgentThread>,
    login: Entity<AgentLogin>,
    /// Over the methods when the agent says nothing: that every thread with it shares the
    /// login, or the account it's for.
    line: SharedString,
    focus_handle: FocusHandle,
    /// From the first render on: what had the keys can go with its step.
    _focus_lost: Option<Subscription>,
    _subscriptions: [Subscription; 2],
}

impl LoginDialog {
    pub fn new(
        thread: Entity<AgentThread>,
        agent_id: Option<AgentId>,
        line: SharedString,
        cx: &mut Context<Self>,
    ) -> Self {
        let login = cx.new(|cx| AgentLogin::new(thread.clone(), LoginLayout::Dialog, agent_id, cx));
        let subscriptions = [
            cx.observe(&thread, |_, _, cx| cx.notify()),
            cx.observe(&login, |_, _, cx| cx.notify()),
        ];
        Self {
            thread,
            login,
            line,
            focus_handle: cx.focus_handle(),
            _focus_lost: None,
            _subscriptions: subscriptions,
        }
    }

    /// Opens on the method's step, as when it's picked in the dialog: the thread's login line
    /// offers its methods as buttons.
    pub(crate) fn choose(
        &mut self,
        method: acp::AuthMethod,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.login
            .update(cx, |login, cx| login.choose(method, window, cx));
    }

    /// Cancel, Escape and a click beside it: a login under way stops with it.
    fn dismiss(&mut self, cx: &mut Context<Self>) {
        if self.thread.read(cx).status() == &ConnectionStatus::AuthRequired {
            self.login.update(cx, |login, cx| login.back(cx));
        }
        cx.emit(DismissEvent);
    }

    /// Enter presses the main button: Done, or Log In.
    fn confirm(&mut self, cx: &mut Context<Self>) {
        match self.thread.read(cx).status() {
            ConnectionStatus::Ready => cx.emit(DismissEvent),
            ConnectionStatus::AuthRequired => self.login.update(cx, |login, cx| login.submit(cx)),
            ConnectionStatus::Connecting | ConnectionStatus::Failed(_) => {}
        }
    }

    /// The body and buttons by where the agent stands: logging in, starting again with the
    /// login, logged in, or failed to start.
    fn render_content(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, Vec<AnyElement>) {
        let thread = self.thread.read(cx);
        let agent_name = thread.agent_name().clone();
        let status = thread.status().clone();
        let says_nothing = thread.auth_description().is_none();
        let auth_status = thread.auth_status().cloned();
        let cancel = |cx: &mut Context<Self>| {
            footer_button(
                "login-dialog-cancel",
                "Cancel",
                FooterRole::Cancel,
                false,
                cx.listener(|this, _, _, cx| this.dismiss(cx)),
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
                (body, vec![done])
            }
            ConnectionStatus::Connecting => {
                let body = div()
                    .py_4()
                    .child(
                        loading_line(format!("Starting {agent_name}…"))
                            .label_size(LabelSize::Default),
                    )
                    .into_any_element();
                (body, vec![cancel(cx)])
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
                (body, vec![cancel(cx)])
            }
            ConnectionStatus::AuthRequired => {
                let step = self.login.read(cx).step(cx);
                let body = v_flex()
                    .when(step == LoginStep::Choosing && says_nothing, |body| {
                        body.child(
                            div().mb_2p5().child(
                                Label::new(self.line.clone())
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            ),
                        )
                    })
                    .child(self.login.clone())
                    .into_any_element();
                let back = || {
                    let login = self.login.clone();
                    // The step's field goes, and Escape still closes the dialog.
                    let focus_handle = self.focus_handle.clone();
                    footer_button(
                        "login-dialog-back",
                        "Back",
                        FooterRole::Cancel,
                        false,
                        move |_, window, cx| {
                            login.update(cx, |login, cx| login.back(cx));
                            window.focus(&focus_handle, cx);
                        },
                        window,
                    )
                };
                let buttons = match step {
                    LoginStep::Choosing => vec![cancel(cx)],
                    LoginStep::InProgress | LoginStep::Failed => {
                        vec![back(), cancel(cx)]
                    }
                    LoginStep::Entering { can_submit } => {
                        let login = self.login.clone();
                        vec![
                            back(),
                            cancel(cx),
                            footer_button(
                                "login-dialog-log-in",
                                "Log In",
                                FooterRole::Primary,
                                !can_submit,
                                move |_, _, cx| login.update(cx, |login, cx| login.submit(cx)),
                                window,
                            ),
                        ]
                    }
                };
                (body, buttons)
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
        let viewport = window.viewport_size();
        let agent_name = self.thread.read(cx).agent_name().clone();
        let (body, buttons) = self.render_content(window, cx);
        tabs_within(div(), &self.focus_handle)
            .id("login-dialog-backdrop")
            .key_context(DIALOG_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &menu::Cancel, _, cx| this.dismiss(cx)))
            .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| this.confirm(cx)))
            .w(viewport.width)
            .h(viewport.height)
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(DIALOG_DIM))
            // As the shell's modal backdrop: nothing under it gets the mouse, and pressing on it
            // closes the dialog.
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.dismiss(cx)),
            )
            .child(
                dialog_frame(cx)
                    .debug_selector(|| "login-dialog".into())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .w(dialog_width(ADD_ACCOUNT_DIALOG_WIDTH, window))
                    .max_h(dialog_max_height(window))
                    .text_ui(cx)
                    .child(
                        dialog_body(window)
                            .gap_1()
                            .child(dialog_title(format!("Log in to {agent_name}"), window, cx))
                            .child(body),
                    )
                    .child(dialog_footer(None, buttons, window, cx)),
            )
    }
}
