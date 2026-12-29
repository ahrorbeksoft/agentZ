//! The picked method's step, in the methods' place: the login in progress with its page and
//! code, the key or gateway to type in, its terminal, or why it failed.

use std::rc::Rc;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{LoginInput, login_code, login_input};
use gpui::{AnyElement, App, Context, Entity, SharedString, Window, div};
use text_input::TextInput;
use ui::{CopyButton, Tooltip, prelude::*};

use super::layouts::render_method_heading;
use super::{
    AgentLogin, KEY_CONTEXT, LOGIN_TERMINAL_HEIGHT, LoginLayout, LoginStep, LoginWait,
    login_elicitation,
};
use crate::controls::{
    ActionButton, ActionStyle, code_boxes, field_label, link_host, reveal_button, text_field,
};
use crate::dialog_layout::{dialog_input, in_sheet};
use crate::quick_loading::loading_line;
use crate::status_marks::render_failed_icon;
use crate::terminal_view::TerminalView;

impl AgentLogin {
    /// The picked method's step, in the methods' place: the login in progress, the key or
    /// gateway to type in, its terminal, or why it failed. `None` until one is picked.
    pub(super) fn render_step(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let agent_name = thread.agent_name().clone();
        if let Some(method) = thread.authenticating().cloned() {
            return Some(self.render_in_progress(&method, window, cx));
        }
        if let Some(method) = self.entering.clone() {
            let in_dialog = self.layout == LoginLayout::Dialog;
            let heading = render_method_heading(&method, cx);
            let fields = self.render_entry_fields(&method, window, cx);
            return Some(
                v_flex()
                    .key_context(KEY_CONTEXT)
                    .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| this.submit(cx)))
                    // In a dialog, Escape goes on to the dialog, which closes.
                    .when(!in_dialog, |step| {
                        step.on_action(cx.listener(|this, _: &menu::Cancel, _, cx| this.back(cx)))
                    })
                    .gap_3()
                    .child(heading)
                    .child(fields)
                    .into_any_element(),
            );
        }
        if let Some((method_id, terminal)) = self.running_terminal_login(cx) {
            let heading = self
                .thread
                .read(cx)
                .auth_methods()
                .iter()
                .find(|method| method.id() == method_id)
                .map(|method| render_method_heading(method, cx));
            let terminal = self.render_terminal(terminal, window, cx);
            return Some(
                v_flex()
                    .gap_2()
                    .children(heading)
                    .child(terminal)
                    .into_any_element(),
            );
        }
        let method = self.chosen.clone()?;
        if let Some(error) = self.chosen_failure(cx) {
            return Some(
                v_flex()
                    .py_2()
                    .items_center()
                    .gap_3()
                    .text_center()
                    .child(render_failed_icon().size(IconSize::Medium))
                    .child(Label::new("Couldn't log in"))
                    .child(
                        div()
                            .max_w(px(380.))
                            .child(Label::new(error).size(LabelSize::Small).color(Color::Muted)),
                    )
                    .child(
                        div().debug_selector(|| "login-try-again".into()).child(
                            ActionButton::new("login-try-again", "Retry")
                                .style(ActionStyle::Primary)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.choose(method.clone(), window, cx)
                                })),
                        ),
                    )
                    .into_any_element(),
            );
        }
        // Picked, until the agent says it's logging in.
        Some(render_logging_in(&agent_name))
    }

    /// Under a card's step: Back to the methods, and Cancel, or Log In for a key or a gateway.
    pub(super) fn render_footer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (id, action) = match self.step(cx) {
            LoginStep::Choosing => return None,
            LoginStep::Entering { can_submit } => (
                "login-submit",
                ActionButton::new("login-submit", "Log In")
                    .style(ActionStyle::Primary)
                    .disabled(!can_submit)
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            ),
            LoginStep::InProgress | LoginStep::Failed => (
                "login-cancel",
                ActionButton::new("login-cancel", "Cancel")
                    .style(ActionStyle::Ghost)
                    .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
            ),
        };
        Some(
            h_flex()
                .justify_end()
                .gap_2()
                .child(
                    div().debug_selector(|| "login-back".into()).child(
                        ActionButton::new("login-back", "Back")
                            .style(ActionStyle::Ghost)
                            .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
                    ),
                )
                .child(div().debug_selector(move || id.into()).child(action))
                .into_any_element(),
        )
    }

    fn render_terminal(
        &self,
        terminal: Entity<TerminalView>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let agent_name = self.thread.read(cx).agent_name().clone();
        let page = self.render_terminal_page(window, cx);
        v_flex()
            .w_full()
            .gap_2()
            .child(
                div()
                    .w_full()
                    .h(LOGIN_TERMINAL_HEIGHT)
                    .rounded(px(6.))
                    .border_1()
                    .border_color(cx.theme().colors().border)
                    .overflow_hidden()
                    .child(terminal),
            )
            .children(page)
            .child(
                Label::new(format!(
                    "Finish in the terminal. {agent_name} starts again logged in once it's done."
                ))
                .size(LabelSize::Small)
                .color(Color::Muted),
            )
            .into_any_element()
    }

    /// The page the command in the login terminal opened on the agent's machine (see
    /// [`ThreadView::login_page`]), to open here: the same buttons as a login in progress.
    fn render_terminal_page(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let agent_name = thread.agent_name().clone();
        thread.login_page()?;
        let wait = self.login_wait(cx);
        let url = wait.url.clone()?;
        let host = link_host(&url);
        let copy_link = CopyButton::new("login-terminal-copy-link", url)
            .icon_size(IconSize::XSmall)
            .tooltip_label("Copy Link");
        let is_main = wait.must_open;
        let open = open_page_button("login-terminal-open", &Rc::new(wait), is_main, cx);
        let message = needs_login_line(&agent_name, host.as_deref());
        Some(
            v_flex()
                .gap_1()
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            div().flex_1().min_w_0().child(
                                Label::new(message)
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            ),
                        )
                        .child(copy_link)
                        .child(open),
                )
                .children(
                    self.page_callback
                        .read(cx)
                        .error()
                        .cloned()
                        .map(|error| Label::new(error).size(LabelSize::Small).color(Color::Error)),
                )
                .children(
                    self.render_paste_address(window, cx)
                        .map(|field| div().mt_1().child(field)),
                )
                .into_any_element(),
        )
    }

    /// The field under the page's buttons, where the address the browser ended on is pasted back
    /// when nothing on this computer reaches the agent's `localhost` ([`PageCallback`]): the
    /// page doesn't load there, and the server replays its address where the login waits.
    fn render_paste_address(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let callback = self.page_callback.read(cx);
        let page = self.thread.read(cx).login_page()?;
        if !callback.needs_pasting(page, cx) {
            return None;
        }
        let error = callback.address_error().cloned();
        let field = self.login_field(callback.address(), error.is_some(), window, cx);
        Some(
            v_flex()
                .key_context(KEY_CONTEXT)
                .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| {
                    this.page_callback
                        .update(cx, |callback, cx| callback.submit_address(cx))
                }))
                .w_full()
                .max_w(px(380.))
                .gap_1p5()
                .text_left()
                .child(
                    Label::new(
                        "If the page doesn't load after you log in, copy its address and paste \
                         it here",
                    )
                    .size(LabelSize::Small)
                    .color(Color::Muted),
                )
                .child(
                    div()
                        .debug_selector(|| "login-paste-address".into())
                        .child(field),
                )
                .children(
                    error.map(|error| Label::new(error).size(LabelSize::Small).color(Color::Error)),
                )
                .into_any_element(),
        )
    }

    /// A step's text field: a dialog's own, a touch tall in its sheet, or a card's.
    pub(super) fn login_field(
        &self,
        input: &Entity<TextInput>,
        is_invalid: bool,
        window: &Window,
        cx: &App,
    ) -> gpui::Div {
        if self.layout == LoginLayout::Dialog {
            dialog_input(input, is_invalid, window, cx)
        } else {
            text_field(input, is_invalid, window, cx)
        }
    }

    /// [`Self::login_field`] for what's pasted: keys and addresses, in the code font.
    fn credential_field(
        &self,
        input: &Entity<TextInput>,
        is_invalid: bool,
        window: &Window,
        cx: &App,
    ) -> gpui::Div {
        let keeps_size = self.layout == LoginLayout::Dialog && in_sheet(window);
        self.login_field(input, is_invalid, window, cx)
            .font_buffer(cx)
            .when(!keeps_size, |field| field.text_size(rems_from_px(12_f32)))
    }

    /// The API key, or the gateway's address and headers, as the method asks.
    fn render_entry_fields(
        &self,
        method: &acp::AuthMethod,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let agent_name = self.thread.read(cx).agent_name().clone();
        let has_error = self.input_error.is_some();
        let error = self
            .input_error
            .clone()
            .map(|error| Label::new(error).size(LabelSize::Small).color(Color::Error));
        match login_input(method) {
            LoginInput::ApiKey => v_flex()
                .gap_1p5()
                .child(field_label("API key"))
                .child(
                    self.credential_field(&self.api_key, has_error, window, cx)
                        .pr_1()
                        .child(reveal_button(
                            "login-reveal-key",
                            std::slice::from_ref(&self.api_key),
                            cx,
                        )),
                )
                .children(error)
                .child(
                    Label::new(format!(
                        "{agent_name} keeps the key. agentZ doesn't store it."
                    ))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
                )
                .into_any_element(),
            LoginInput::Gateway => v_flex()
                .gap_4()
                .child(
                    v_flex()
                        .gap_1p5()
                        .child(field_label("Base URL"))
                        .child(self.credential_field(&self.base_url, has_error, window, cx))
                        .children(error),
                )
                .child(
                    v_flex()
                        .gap_1p5()
                        .child(field_label("Headers"))
                        .children(self.headers.iter().enumerate().map(|(index, row)| {
                            h_flex()
                                .gap_2()
                                .child(
                                    div()
                                        .w(px(132.))
                                        .flex_none()
                                        .child(self.credential_field(&row.name, false, window, cx)),
                                )
                                .child(
                                    div().flex_1().min_w_0().child(
                                        self.credential_field(&row.value, false, window, cx),
                                    ),
                                )
                                .child(
                                    IconButton::new(("remove-header", index), IconName::Close)
                                        .icon_size(IconSize::Small)
                                        .tooltip(Tooltip::text("Remove Header"))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if index < this.headers.len() {
                                                this.headers.remove(index);
                                            }
                                            cx.notify();
                                        })),
                                )
                        }))
                        .child(
                            h_flex().child(
                                Button::new("add-header", "Add Header")
                                    .style(ButtonStyle::Subtle)
                                    .label_size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .start_icon(
                                        Icon::new(IconName::Plus)
                                            .size(IconSize::XSmall)
                                            .color(Color::Muted),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| this.add_header(cx))),
                            ),
                        ),
                )
                .child(
                    Label::new(format!(
                        "{agent_name} keeps these. agentZ doesn't store them."
                    ))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
                )
                .into_any_element(),
            LoginInput::Nothing => div().into_any_element(),
        }
    }

    /// What the login in progress waits on: the agent's request to open a page, or the links
    /// and code it printed (a remote machine can't open a browser here), or the code in what it
    /// said when it asked for the login (Factory Droid's pairing code).
    fn login_wait(&self, cx: &App) -> LoginWait {
        let thread = self.thread.read(cx);
        let elicitation = login_elicitation(thread).cloned();
        let url = elicitation
            .as_ref()
            .and_then(|elicitation| elicitation.url())
            .map(|url| SharedString::from(url.to_string()))
            .or_else(|| thread.login_page().cloned())
            .or_else(|| thread.auth_links().first().cloned());
        let code = elicitation
            .as_ref()
            .and_then(|elicitation| login_code(&elicitation.request.message))
            .or_else(|| thread.auth_code().map(|code| code.to_string()))
            .or_else(|| thread.auth_description().and_then(|text| login_code(text)));
        let must_open = match &elicitation {
            Some(elicitation) => !elicitation.opened,
            None => thread.login_page().is_some_and(|page| {
                url.as_ref() == Some(page) && !self.page_callback.read(cx).has_opened(page)
            }),
        };
        LoginWait {
            url,
            code,
            elicitation,
            must_open,
        }
    }

    /// The login in progress: a one-time code to enter, the browser to finish in, or only that
    /// it's logging in.
    fn render_in_progress(
        &self,
        method: &acp::AuthMethod,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let agent_name = self.thread.read(cx).agent_name().clone();
        let wait = self.login_wait(cx);
        let host = wait.url.as_deref().and_then(link_host);
        let wait = Rc::new(wait);
        let panel = v_flex().py_2().items_center().gap_3().text_center();

        if let Some(code) = wait.code.clone() {
            let copy_code = CopyButton::new("login-copy-code", code.clone())
                .icon_size(IconSize::XSmall)
                .tooltip_label("Copy Code");
            let instruction = match &host {
                Some(host) => h_flex()
                    .gap_1()
                    .child(
                        Label::new("Enter this code at")
                            .size(LabelSize::Custom(rems_from_px(13_f32)))
                            .color(Color::Muted),
                    )
                    .child(Label::new(host.clone()).size(LabelSize::Custom(rems_from_px(13_f32)))),
                None => h_flex().child(
                    Label::new(format!("Enter this code where {agent_name} asks for it"))
                        .size(LabelSize::Custom(rems_from_px(13_f32)))
                        .color(Color::Muted),
                ),
            };
            return panel
                .child(instruction)
                .child(code_boxes(&code, cx))
                .child(
                    h_flex()
                        .mt_1p5()
                        .gap_2()
                        .child(copy_code)
                        // The code goes there, opened already or not.
                        .children(host.map(|_| open_page_button("login-open", &wait, true, cx))),
                )
                .child(
                    div()
                        .mt_1()
                        .child(loading_line("Waiting for you to finish…")),
                )
                .into_any_element();
        }

        if login_input(method) != LoginInput::Nothing {
            return render_logging_in(&agent_name);
        }

        // A page the agent asked to open that hasn't been yet waits on the user to open it.
        let must_open = wait.must_open;
        let (title, message): (SharedString, SharedString) = if must_open {
            (
                "Continue in your browser".into(),
                match (&wait.elicitation, &host) {
                    (Some(elicitation), _) if !elicitation.request.message.trim().is_empty() => {
                        elicitation.request.message.clone().into()
                    }
                    (_, host) => needs_login_line(&agent_name, host.as_deref()).into(),
                },
            )
        } else {
            (
                "Finish logging in in your browser".into(),
                match &host {
                    Some(host) => format!(
                        "{agent_name} opened {host}. This updates by itself once you're done."
                    )
                    .into(),
                    None => format!(
                        "{agent_name} opens its login page in your browser. This updates by \
                         itself once you're done."
                    )
                    .into(),
                },
            )
        };
        let copy_link = wait.url.clone().map(|url| {
            CopyButton::new("login-copy-link", url)
                .icon_size(IconSize::XSmall)
                .tooltip_label("Copy Link")
        });
        let open = wait
            .url
            .is_some()
            .then(|| open_page_button("login-open", &wait, must_open, cx));
        panel
            .child(Label::new(title).size(LabelSize::Custom(rems_from_px(16_f32))))
            .child(
                div().max_w(px(380.)).child(
                    Label::new(message)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                ),
            )
            .children(self.page_callback.read(cx).error().cloned().map(|error| {
                div()
                    .max_w(px(380.))
                    .child(Label::new(error).size(LabelSize::Small).color(Color::Error))
            }))
            .when(copy_link.is_some() || open.is_some(), |panel| {
                panel.child(
                    h_flex()
                        .debug_selector(|| "login-step-page".into())
                        .mt_1()
                        .gap_2()
                        .children(open)
                        .children(copy_link),
                )
            })
            .children(
                self.render_paste_address(window, cx)
                    .map(|field| div().mt_2().w_full().flex().justify_center().child(field)),
            )
            .child(
                div()
                    .mt_1()
                    .child(loading_line("Waiting for you to finish…")),
            )
            .into_any_element()
    }
}

/// The button that opens the login's page: while that's the main thing to do, it says where.
fn open_page_button(
    id: &'static str,
    wait: &Rc<LoginWait>,
    is_main: bool,
    cx: &mut Context<AgentLogin>,
) -> ActionButton {
    let host = wait.url.as_deref().and_then(link_host);
    let (label, style) = match host {
        _ if !is_main => ("Open Again".to_string(), ActionStyle::Outline),
        Some(host) => (format!("Open {host}"), ActionStyle::Primary),
        None => ("Open Page".to_string(), ActionStyle::Primary),
    };
    let wait = wait.clone();
    ActionButton::new(id, label)
        .style(style)
        .end_icon(Icon::new(IconName::ArrowUpRight).size(IconSize::XSmall))
        .on_click(cx.listener(move |this, _, _, cx| this.open(&wait, cx)))
}

/// Where the agent's page is, for a login that waits for the user to open it.
fn needs_login_line(agent_name: &str, host: Option<&str>) -> String {
    match host {
        Some(host) => format!("{agent_name} needs you to log in at {host}."),
        None => format!("{agent_name} needs you to log in in your browser."),
    }
}

/// A login with nothing for the user to do yet.
fn render_logging_in(agent_name: &str) -> AnyElement {
    div()
        .debug_selector(|| "login-logging-in".into())
        .py_2()
        .child(loading_line(format!("Logging in to {agent_name}…")).label_size(LabelSize::Default))
        .into_any_element()
}
