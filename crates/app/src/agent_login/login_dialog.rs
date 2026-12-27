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
use crate::controls::{ActionButton, ActionStyle, dialog_frame, dialog_title};
use crate::quick_loading::loading_line;
use crate::settings_page::{ADD_ACCOUNT_DIALOG_WIDTH, logged_in_title};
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

    /// The body and buttons by where the agent stands: logging in, starting again with the
    /// login, logged in, or failed to start.
    fn render_content(&self, cx: &mut Context<Self>) -> (AnyElement, Vec<AnyElement>) {
        let thread = self.thread.read(cx);
        let agent_name = thread.agent_name().clone();
        let status = thread.status().clone();
        let says_nothing = thread.auth_description().is_none();
        let auth_status = thread.auth_status().cloned();
        let wrap = |id: &'static str, button: ActionButton| {
            div()
                .debug_selector(move || id.into())
                .child(button)
                .into_any_element()
        };
        let cancel = |style: ActionStyle, cx: &mut Context<Self>| {
            wrap(
                "login-dialog-cancel",
                ActionButton::new("login-dialog-cancel", "Cancel")
                    .style(style)
                    .on_click(cx.listener(|this, _, _, cx| this.dismiss(cx))),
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
                let done = wrap(
                    "login-dialog-done",
                    ActionButton::new("login-dialog-done", "Done")
                        .style(ActionStyle::Primary)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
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
                (body, vec![cancel(ActionStyle::Ghost, cx)])
            }
            ConnectionStatus::Failed(error) => {
                let body = centered(vec![
                    Icon::new(IconName::XCircle)
                        .size(IconSize::Medium)
                        .color(Color::Error)
                        .into_any_element(),
                    Label::new(format!("Couldn't start {agent_name}")).into_any_element(),
                    Label::new(error)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .into_any_element(),
                ]);
                (body, vec![cancel(ActionStyle::Ghost, cx)])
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
                    wrap(
                        "login-dialog-back",
                        ActionButton::new("login-dialog-back", "Back")
                            .style(ActionStyle::Ghost)
                            .on_click(move |_, window, cx| {
                                login.update(cx, |login, cx| login.back(cx));
                                window.focus(&focus_handle, cx);
                            }),
                    )
                };
                let buttons = match step {
                    LoginStep::Choosing => vec![cancel(ActionStyle::Ghost, cx)],
                    LoginStep::InProgress | LoginStep::Failed => {
                        vec![back(), cancel(ActionStyle::Outline, cx)]
                    }
                    LoginStep::Entering { can_submit } => {
                        let login = self.login.clone();
                        vec![
                            back(),
                            cancel(ActionStyle::Outline, cx),
                            wrap(
                                "login-dialog-log-in",
                                ActionButton::new("login-dialog-log-in", "Log In")
                                    .style(ActionStyle::Primary)
                                    .disabled(!can_submit)
                                    .on_click(move |_, _, cx| {
                                        login.update(cx, |login, cx| login.submit(cx))
                                    }),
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
        let viewport = window.viewport_size();
        let agent_name = self.thread.read(cx).agent_name().clone();
        let (body, buttons) = self.render_content(cx);
        div()
            .id("login-dialog-backdrop")
            .key_context(DIALOG_KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &menu::Cancel, _, cx| this.dismiss(cx)))
            .w(viewport.width)
            .h(viewport.height)
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.25))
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
                    .w(crate::dialog_layout::dialog_width(
                        ADD_ACCOUNT_DIALOG_WIDTH,
                        window,
                    ))
                    .px_4()
                    .pt_4()
                    .pb_3p5()
                    .text_ui(cx)
                    .child(dialog_title(format!("Log in to {agent_name}")))
                    .child(body)
                    .child(h_flex().mt_3p5().gap_2().justify_end().children(buttons)),
            )
    }
}
