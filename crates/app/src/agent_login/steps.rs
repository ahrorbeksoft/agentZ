//! The picked method's step, in the methods' place: the login in progress with its page and
//! code, the key or gateway to type in, its terminal, or why it failed.

use std::rc::Rc;
use std::time::Duration;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{LoginInput, login_code, login_input};
use gpui::{AnyElement, App, ClipboardItem, Context, Entity, SharedString, Task, Window, div};
use text_input::TextInput;
use ui::{Tooltip, prelude::*};

use super::layouts::{PARTS_GAP, back_button, login_foot, login_line};
use super::{
    AgentLogin, KEY_CONTEXT, LOGIN_TERMINAL_HEIGHT, LoginLayout, LoginStep, LoginWait,
    login_elicitation,
};
use crate::controls::{
    ActionButton, ActionSize, ActionStyle, CONTROL_TEXT_SIZE, code_boxes, error_line, field_label,
    link_host, reveal_button, text_field,
};
use crate::dialog_layout::{FooterRole, dialog_input, footer_button, in_sheet};
use crate::quick_loading::loading_line;
use crate::status_marks::render_failed_icon;
use crate::terminal_view::TerminalView;

/// How long a Copy button says "Copied".
const COPIED_FOR: Duration = Duration::from_secs(2);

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
            let fields = self.render_entry_fields(&method, window, cx);
            return Some(
                v_flex()
                    .key_context(KEY_CONTEXT)
                    .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| this.submit(cx)))
                    // In a dialog, Escape goes on to the dialog, which closes.
                    .when(!in_dialog, |step| {
                        step.on_action(cx.listener(|this, _: &menu::Cancel, _, cx| this.back(cx)))
                    })
                    .child(fields)
                    .into_any_element(),
            );
        }
        if let Some((_, terminal)) = self.running_terminal_login(cx) {
            return Some(self.render_terminal(terminal, window, cx));
        }
        let method = self.chosen.clone()?;
        if let Some(error) = self.chosen_failure(cx) {
            return Some(
                v_flex()
                    .gap(PARTS_GAP)
                    .child(
                        v_flex()
                            .items_center()
                            .pt(px(2.))
                            .gap(px(6.))
                            .text_center()
                            .child(
                                render_failed_icon().size(IconSize::Custom(rems_from_px(18_f32))),
                            )
                            .child(Label::new("Couldn't log in"))
                            .child(step_words(error).color(Color::Muted)),
                    )
                    .child(
                        div().debug_selector(|| "login-try-again".into()).child(
                            ActionButton::new("login-try-again", "Retry")
                                .style(ActionStyle::Primary)
                                .size(step_button_size(window))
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

    /// Under a card's step: Back to the ways, and Log In for a key or a gateway.
    pub(super) fn render_footer(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let submit = match self.step(cx) {
            LoginStep::Choosing => return None,
            LoginStep::Entering { can_submit } => Some(footer_button(
                "login-submit",
                "Log In",
                FooterRole::Primary,
                !can_submit,
                cx.listener(|this, _, _, cx| this.submit(cx)),
                window,
            )),
            LoginStep::InProgress | LoginStep::Failed => None,
        };
        let back = back_button(
            "login-back",
            cx.listener(|this, _, _, cx| this.back(cx)),
            window,
        );
        Some(login_foot(
            Some(back),
            submit.into_iter().collect(),
            window,
            cx,
        ))
    }

    fn render_terminal(
        &self,
        terminal: Entity<TerminalView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let agent_name = self.thread.read(cx).agent_name().clone();
        // The page the command opened on the agent's machine (see
        // [`ThreadView::login_page`]), to open here.
        let wait = self.login_wait(cx);
        let has_page = self.thread.read(cx).login_page().is_some();
        let page = wait
            .url
            .clone()
            .filter(|_| has_page)
            .map(|url| self.render_page_buttons(url, Rc::new(wait), true, window, cx));
        let paste = self.render_paste_address(window, cx);
        v_flex()
            .w_full()
            .gap(PARTS_GAP)
            .child(
                div()
                    .w_full()
                    .h(LOGIN_TERMINAL_HEIGHT)
                    .rounded(px(7.))
                    .border_1()
                    .border_color(cx.theme().colors().border)
                    .bg(cx.theme().colors().terminal_background)
                    .py_2()
                    .px_1()
                    .overflow_hidden()
                    .child(terminal),
            )
            .children(page)
            .children(self.page_callback.read(cx).error().cloned().map(error_line))
            .child(login_line(format!(
                "Finish in the terminal. {agent_name} starts again once it's done."
            )))
            .children(paste)
            .into_any_element()
    }

    /// Copy Link and Open for the login's page. Open is the one to press until the page is
    /// open; after that both are there in case it's needed again.
    fn render_page_buttons(
        &self,
        url: SharedString,
        wait: Rc<LoginWait>,
        // Beside a terminal, Open keeps the row's width once it's pressed.
        keeps_width: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let must_open = wait.must_open;
        let open_label = match (link_host(&url), must_open) {
            (_, false) => "Open Again".to_string(),
            (Some(host), true) => format!("Open {host}"),
            (None, true) => "Open Page".to_string(),
        };
        let copy = copy_button("login-copy-link", "Copy Link", url, window, cx);
        let style = if must_open {
            ActionStyle::Primary
        } else {
            ActionStyle::Outline
        };
        let open = self.open_button(open_label, style, wait, window, cx);
        h_flex()
            .debug_selector(|| "login-step-page".into())
            .w_full()
            .flex_wrap()
            .gap_2()
            .child(if must_open || keeps_width {
                div().flex_none().child(copy)
            } else {
                div().flex_1().child(copy)
            })
            // On a narrow phone a long address goes under Copy.
            .child(if must_open || keeps_width {
                div().flex_grow(1.).child(open)
            } else {
                div().flex_1().child(open)
            })
            .into_any_element()
    }

    fn open_button(
        &self,
        label: String,
        style: ActionStyle,
        wait: Rc<LoginWait>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> ActionButton {
        ActionButton::new("login-open", label)
            .style(style)
            .size(step_button_size(window))
            .end_icon(Icon::new(IconName::ArrowUpRight).size(IconSize::Small))
            .on_click(cx.listener(move |this, _, _, cx| this.open(&wait, cx)))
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
                .children(error.map(error_line))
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
        let error = self.input_error.clone().map(error_line);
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let agent_name = self.thread.read(cx).agent_name().clone();
        let wait = self.login_wait(cx);
        let host = wait.url.as_deref().and_then(link_host);
        let wait = Rc::new(wait);
        let waiting = || {
            h_flex()
                .justify_center()
                .child(loading_line("Waiting for you to finish…"))
        };

        if let Some(code) = wait.code.clone() {
            let instruction = match &host {
                Some(host) => h_flex()
                    .flex_wrap()
                    .gap_1()
                    .child(step_words("Enter this code at").color(Color::Muted))
                    .child(step_words(host.clone())),
                None => h_flex().child(
                    step_words(format!("Enter this code where {agent_name} asks for it"))
                        .color(Color::Muted),
                ),
            };
            let copy = copy_button(
                "login-copy-code",
                "Copy Code",
                code.clone().into(),
                window,
                cx,
            );
            let has_page = host.is_some();
            let open = host.map(|host| {
                let label = format!("Open {host}");
                self.open_button(label, ActionStyle::Primary, wait, window, cx)
            });
            return v_flex()
                .gap(PARTS_GAP)
                .child(instruction.justify_center().pt(px(3.)))
                .child(h_flex().justify_center().child(code_boxes(&code, cx)))
                .child(
                    h_flex()
                        .w_full()
                        .flex_wrap()
                        .gap_2()
                        .child(if has_page {
                            div().flex_none().child(copy)
                        } else {
                            div().flex_1().child(copy)
                        })
                        .children(open.map(|open| div().flex_grow(1.).child(open))),
                )
                .child(waiting())
                .into_any_element();
        }

        if login_input(method) != LoginInput::Nothing {
            return render_logging_in(&agent_name);
        }

        // A page the agent asked to open that hasn't been yet waits on the user to open it.
        let (title, message): (&'static str, SharedString) = if wait.must_open {
            (
                "Continue in your browser",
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
                "Finish in your browser",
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
        let page = wait
            .url
            .clone()
            .map(|url| self.render_page_buttons(url, wait, false, window, cx));
        v_flex()
            .gap(PARTS_GAP)
            .child(
                v_flex()
                    .items_center()
                    .text_center()
                    .child(Label::new(title))
                    .child(
                        div()
                            .max_w(px(300.))
                            .child(step_words(message).color(Color::Muted)),
                    ),
            )
            .children(self.page_callback.read(cx).error().cloned().map(error_line))
            .children(page)
            .children(self.render_paste_address(window, cx))
            .child(waiting())
            .into_any_element()
    }
}

/// A step's words over its buttons.
fn step_words(words: impl Into<SharedString>) -> Label {
    Label::new(words).size(LabelSize::Custom(rems_from_px(CONTROL_TEXT_SIZE)))
}

/// How big a step's buttons are, across the card.
fn step_button_size(window: &Window) -> ActionSize {
    if in_sheet(window) {
        ActionSize::Sheet
    } else {
        ActionSize::Wide
    }
}

/// A step's Copy, which says so once it's copied, for a moment, no narrower than it was, so
/// what's beside it stays put.
fn copy_button(
    id: &'static str,
    label: &'static str,
    text: SharedString,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let copied = window.use_keyed_state(id, cx, |_, _| None::<Task<()>>);
    let is_copied = copied.read(cx).is_some();
    let icon = if is_copied {
        IconName::Check
    } else {
        IconName::Copy
    };
    div()
        .debug_selector(move || id.into())
        .min_w(rems_from_px(match label {
            "Copy Code" => 118_f32,
            _ => 111.,
        }))
        .child(
            ActionButton::new(id, if is_copied { "Copied" } else { label })
                .size(step_button_size(window))
                .start_icon(Icon::new(icon).size(IconSize::Small))
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
                    copied.update(cx, |copied, cx| {
                        *copied = Some(cx.spawn(async |copied, cx| {
                            cx.background_executor().timer(COPIED_FOR).await;
                            copied
                                .update(cx, |copied, cx| {
                                    *copied = None;
                                    cx.notify();
                                })
                                .ok();
                        }));
                        cx.notify();
                    });
                }),
        )
        .into_any_element()
}

/// A login with nothing for the user to do yet.
fn render_logging_in(agent_name: &str) -> AnyElement {
    div()
        .debug_selector(|| "login-logging-in".into())
        .child(loading_line(format!("Logging in to {agent_name}…")).label_size(LabelSize::Default))
        .into_any_element()
}
