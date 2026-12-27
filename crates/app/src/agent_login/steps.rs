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
    ActionButton, ActionStyle, code_boxes, field_label, link_host, spinner, text_field,
};
use crate::dialog_layout::{dialog_input, in_sheet};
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
                    .child(
                        Icon::new(IconName::XCircle)
                            .size(IconSize::Medium)
                            .color(Color::Error),
                    )
                    .child(Label::new("Couldn't log in"))
                    .child(
                        div()
                            .max_w(px(380.))
                            .child(Label::new(error).size(LabelSize::Small).color(Color::Muted)),
                    )
                    .child(div().debug_selector(|| "login-try-again".into()).child(
                        ActionButton::new("login-try-again", "Retry").on_click(cx.listener(
                            move |this, _, window, cx| this.choose(method.clone(), window, cx),
                        )),
                    ))
                    .into_any_element(),
            );
        }
        // Picked, until the agent says it's logging in.
        Some(
            v_flex()
                .py_2()
                .items_center()
                .gap_3()
                .child(spinner(Color::Accent))
                .child(Label::new(format!("Logging in to {agent_name}…")))
                .into_any_element(),
        )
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
        let must_open = wait.must_open;
        let wait = std::rc::Rc::new(wait);
        let copy_link = CopyButton::new("login-terminal-copy-link", url)
            .icon_size(IconSize::XSmall)
            .tooltip_label("Copy Link");
        let open_label = match (&host, must_open) {
            (_, false) => "Open Again".to_string(),
            (Some(host), true) => format!("Open {host}"),
            (None, true) => "Open Page".to_string(),
        };
        let open = ActionButton::new("login-terminal-open", open_label)
            .style(if must_open {
                ActionStyle::Primary
            } else {
                ActionStyle::Outline
            })
            .end_icon(Icon::new(IconName::ArrowUpRight).size(IconSize::XSmall))
            .on_click(cx.listener(move |this, _, _, cx| this.open(&wait, cx)));
        let message = match &host {
            Some(host) => format!("{agent_name} needs you to log in at {host}."),
            None => format!("{agent_name} needs you to log in in your browser."),
        };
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
                    self.forward_error
                        .clone()
                        .map(|error| Label::new(error).size(LabelSize::Small).color(Color::Error)),
                )
                .children(
                    self.render_paste_address(window, cx)
                        .map(|field| div().mt_1().child(field)),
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
            LoginInput::ApiKey => {
                let is_masked = self.api_key.read(cx).is_masked();
                v_flex()
                    .gap_1p5()
                    .child(field_label("API key"))
                    .child(
                        self.credential_field(&self.api_key, has_error, window, cx)
                            .pr_1()
                            .child(
                                IconButton::new(
                                    "login-reveal-key",
                                    if is_masked {
                                        IconName::Eye
                                    } else {
                                        IconName::EyeOff
                                    },
                                )
                                .icon_size(IconSize::XSmall)
                                .tooltip(Tooltip::text(if is_masked {
                                    "Show Key"
                                } else {
                                    "Hide Key"
                                }))
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.api_key.update(cx, |input, cx| {
                                            input.set_masked(!is_masked, cx)
                                        })
                                    },
                                )),
                            ),
                    )
                    .children(error)
                    .child(
                        Label::new(format!(
                            "{agent_name} keeps the key. agentZ doesn't store it."
                        ))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                    )
                    .into_any_element()
            }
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
                url.as_ref() == Some(page) && self.opened_page.as_ref() != Some(page)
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
        let open_button = |label: String, style: ActionStyle, cx: &mut Context<Self>| {
            let wait = wait.clone();
            ActionButton::new("login-open", label)
                .style(style)
                .end_icon(Icon::new(IconName::ArrowUpRight).size(IconSize::XSmall))
                .on_click(cx.listener(move |this, _, _, cx| this.open(&wait, cx)))
        };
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
                        .when_some(host, |row, host| {
                            row.child(open_button(
                                format!("Open {host}"),
                                ActionStyle::Primary,
                                cx,
                            ))
                        }),
                )
                .child(
                    h_flex()
                        .mt_1()
                        .gap_1p5()
                        .child(spinner(Color::Muted))
                        .child(
                            Label::new("Waiting for you to finish")
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                )
                .into_any_element();
        }

        if login_input(method) != LoginInput::Nothing {
            return panel
                .child(spinner(Color::Accent))
                .child(Label::new(format!("Logging in to {agent_name}…")))
                .into_any_element();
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
                    (_, Some(host)) => {
                        format!("{agent_name} needs you to log in at {host}.").into()
                    }
                    _ => format!("{agent_name} needs you to log in in your browser.").into(),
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
        let open = wait.url.as_ref().map(|_| {
            if must_open {
                open_button(
                    host.as_ref()
                        .map_or("Open Page".to_string(), |host| format!("Open {host}")),
                    ActionStyle::Primary,
                    cx,
                )
            } else {
                open_button("Open the Page Again".to_string(), ActionStyle::Outline, cx)
            }
        });
        panel
            .child(spinner(Color::Accent))
            .child(Label::new(title).size(LabelSize::Custom(rems_from_px(16_f32))))
            .child(
                div().max_w(px(380.)).child(
                    Label::new(message)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                ),
            )
            .children(self.forward_error.clone().map(|error| {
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
            .into_any_element()
    }
}
