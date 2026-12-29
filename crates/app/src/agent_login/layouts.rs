//! The login as each layout shows it: an account's rows, a thread's card and a dialog's body,
//! each with what the agent said and the methods to pick from.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{LoginInput, login_input, logs_in_through_terminal};
use gpui::{AnyElement, App, Context, SharedString, Window, div};
use markdown::{MarkdownElement, MarkdownFont, MarkdownStyle};
use ui::prelude::*;
use util::ResultExt as _;

use super::{AgentLogin, CARD_KEY_CONTEXT, CARD_WIDTH, LoginCheck, LoginLayout};
use crate::agent_icons::agent_logo_or;
use crate::controls::{icon_tile, pressable};
use crate::form_fields::tabs_within;
use crate::quick_loading::loading_line;

impl AgentLogin {
    /// What the agent said when it asked for the login, as markdown (Zed shows it so).
    fn render_description(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        let (_, markdown) = self.description.as_ref()?;
        let mut style = MarkdownStyle::themed(MarkdownFont::Agent, window, cx);
        let font_size = rems_from_px(12_f32);
        style.base_text_style.font_size = font_size.into();
        // The text takes its size from its container, which the element sets over its parent's.
        style.container_style.text.font_size = Some(font_size.into());
        style.base_text_style.color = cx.theme().colors().text_muted;
        Some(MarkdownElement::new(markdown.clone(), style).into_any_element())
    }

    /// Under a card's title, as Zed's: what the agent said, or when it says nothing, that every
    /// thread with it shares the login, or the account it's for.
    fn render_head_line(&self, window: &Window, cx: &App) -> AnyElement {
        if let Some(description) = self.render_description(window, cx) {
            return description;
        }
        let line = self.account.clone().unwrap_or_else(|| {
            format!(
                "Every thread with {} shares the login.",
                self.thread.read(cx).agent_name()
            )
            .into()
        });
        Label::new(line)
            .size(LabelSize::Small)
            .color(Color::Muted)
            .into_any_element()
    }

    /// Each method a row to pick: its icon in a tile, its name, the agent's description of it
    /// and a chevron. None is put forward; Tab and the arrows go through them.
    fn render_methods(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let thread = self.thread.read(cx);
        let agent_name = thread.agent_name().clone();
        let methods = thread.auth_methods().to_vec();
        let login = cx.weak_entity();
        v_flex()
            .gap_0p5()
            .children(methods.into_iter().map(|method| {
                let id = method.id().0.to_string();
                let description = method_description(&method, &agent_name);
                let selector = format!("login-method-{id}");
                let icon = method_icon(&method);
                let name = method.name().to_string();
                let login = login.clone();
                let row = h_flex()
                    .id(SharedString::from(format!("login-method-{id}")))
                    .debug_selector(move || selector)
                    .px_2p5()
                    .py(px(9.))
                    .gap_3()
                    .rounded_md()
                    .hover(|row| row.bg(colors.element_hover))
                    .child(icon_tile(Icon::new(icon).color(Color::Muted), px(24.), cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_px()
                            .child(Label::new(name))
                            .children(description.map(|description| {
                                Label::new(description)
                                    .size(LabelSize::XSmall)
                                    .color(Color::Muted)
                            })),
                    )
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    );
                pressable(
                    row,
                    move |window, cx| {
                        login
                            .update(cx, |login, cx| login.choose(method.clone(), window, cx))
                            .log_err();
                    },
                    cx,
                )
            }))
            .into_any_element()
    }

    /// Under a card's methods, for a login made elsewhere: Check Again, that it checks, then
    /// what it found while that's still nothing.
    fn render_check_again(&self, cx: &mut Context<Self>) -> AnyElement {
        let row = h_flex()
            .debug_selector(|| "login-check-again".into())
            .px_2p5()
            .gap_1();
        let words = match self.check {
            Some(LoginCheck::Checking) => {
                return row.child(loading_line("Checking…")).into_any_element();
            }
            Some(LoginCheck::StillLoggedOut) => "Still logged out.",
            None => "Logged in another way?",
        };
        let login = cx.weak_entity();
        row.child(Label::new(words).size(LabelSize::Small).color(Color::Muted))
            .child(pressable(
                div()
                    .id("login-retry")
                    // Room for the focus ring around the words, which stay in line.
                    .px_1()
                    .mx(px(-4.))
                    .rounded_sm()
                    .text_color(cx.theme().colors().text_accent)
                    .hover(|link| link.underline())
                    .child(
                        Label::new("Check Again")
                            .size(LabelSize::Small)
                            .color(Color::Accent),
                    ),
                move |window, cx| {
                    login
                        .update(cx, |login, cx| login.check_again(window, cx))
                        .log_err();
                },
                cx,
            ))
            .into_any_element()
    }

    /// A dialog's body: what the agent said and the methods, or the picked one's step.
    fn render_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(step) = self.render_step(window, cx) {
            return step;
        }
        v_flex()
            .children(
                self.render_description(window, cx)
                    .map(|description| div().mb_2p5().child(description)),
            )
            .child(self.render_methods(cx))
            .into_any_element()
    }

    /// An account card's rows, under the status row the settings page shows: what the agent
    /// said and the methods, or the picked one's step with Back.
    fn render_rows(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors().clone();
        // The Account tab shows no status row over a login under way.
        let is_authenticating = self.thread.read(cx).is_authenticating();
        if let Some(step) = self.render_step(window, cx) {
            return v_flex()
                .px_4()
                .py_3()
                .gap_3()
                .when(!is_authenticating, |rows| {
                    rows.border_t_1().border_color(colors.border)
                })
                .child(step)
                .children(self.render_footer(cx))
                .into_any_element();
        }
        v_flex()
            .children(self.render_description(window, cx).map(|description| {
                // Reads as part of the status row above, aligned with its text.
                div()
                    .debug_selector(|| "login-description".into())
                    .pl(self.text_indent)
                    .pr_4()
                    .pb_3()
                    .child(description)
            }))
            .child(
                div()
                    .px(px(6.))
                    .pt_1()
                    .pb(px(6.))
                    .border_t_1()
                    .border_color(colors.border)
                    .child(self.render_methods(cx)),
            )
            .into_any_element()
    }

    /// A thread's card, in the look of Add Account's dialog: the agent's icon and "Log in to …"
    /// on one line, with what the agent said under it, then the methods, or the picked one's
    /// step with Back.
    fn render_card(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let thread = self.thread.read(cx);
        let agent_name = thread.agent_name().clone();
        let has_terminal_method = thread.auth_methods().iter().any(logs_in_through_terminal);
        let auth_error = thread.auth_error().cloned();
        let icon = match &self.agent_id {
            Some(agent_id) => agent_logo_or(agent_id, IconName::Sparkle, Color::Default, cx),
            None => Icon::new(IconName::Sparkle),
        };
        let step = self.render_step(window, cx);
        let is_choosing = step.is_none();
        let head_line = self.render_head_line(window, cx);
        let auth_error = auth_error
            .filter(|_| is_choosing)
            .map(|error| Label::new(error).size(LabelSize::Small).color(Color::Error));
        let body = match step {
            Some(step) => step,
            None => {
                let check_again = has_terminal_method.then(|| self.render_check_again(cx));
                v_flex()
                    .gap_2()
                    .child(self.render_methods(cx))
                    .children(check_again)
                    .into_any_element()
            }
        };
        let footer = self.render_footer(cx);
        v_flex()
            .debug_selector(|| "login-card".into())
            .w(CARD_WIDTH)
            .p_4()
            .gap(px(14.))
            .rounded(px(10.))
            .border_1()
            .border_color(colors.border)
            .bg(colors.elevated_surface_background)
            .child(
                h_flex().gap_3().child(icon_tile(icon, px(32.), cx)).child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(
                            Label::new(format!("Log in to {agent_name}"))
                                .size(LabelSize::Custom(rems_from_px(15_f32))),
                        )
                        .child(head_line)
                        .children(auth_error),
                ),
            )
            .child(body)
            .children(footer)
            .into_any_element()
    }
}

/// A method's icon and name, over its step.
pub(super) fn render_method_heading(method: &acp::AuthMethod, cx: &App) -> Div {
    h_flex()
        .gap_2()
        .child(icon_tile(
            Icon::new(method_icon(method)).color(Color::Muted),
            px(24.),
            cx,
        ))
        .child(Label::new(method.name().to_string()))
}

/// A method's icon by how it logs in: a browser, a key, a gateway, or a terminal.
fn method_icon(method: &acp::AuthMethod) -> IconName {
    if logs_in_through_terminal(method) {
        return IconName::Terminal;
    }
    match login_input(method) {
        LoginInput::Nothing => IconName::ToolWeb,
        LoginInput::ApiKey => IconName::Lock,
        LoginInput::Gateway => IconName::Server,
    }
}

/// A method as a button: its name, with "…" when it asks for something before it logs in.
pub(crate) fn method_button_label(method: &acp::AuthMethod) -> String {
    match login_input(method) {
        LoginInput::ApiKey | LoginInput::Gateway => format!("{}…", method.name()),
        LoginInput::Nothing => method.name().to_string(),
    }
}

/// The agent's description of the method, or what a terminal method does when it gives none.
pub(crate) fn method_description(
    method: &acp::AuthMethod,
    agent_name: &SharedString,
) -> Option<String> {
    if let Some(description) = method.description().filter(|text| !text.trim().is_empty()) {
        return Some(description.to_string());
    }
    logs_in_through_terminal(method)
        .then(|| format!("Runs {agent_name}'s login in a terminal where it runs."))
}

impl Render for AgentLogin {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refocus_after_step(window, cx);
        let content = match self.layout {
            LoginLayout::Rows => self.render_rows(window, cx),
            LoginLayout::Card => self.render_card(window, cx),
            LoginLayout::Dialog => self.render_dialog(window, cx),
        };
        let is_card = self.layout == LoginLayout::Card;
        let login = match is_card {
            true => tabs_within(div(), &self.focus_handle).key_context(CARD_KEY_CONTEXT),
            false => div(),
        };
        login
            // What had the keys goes as a step takes the methods' place, so they stay here.
            .track_focus(&self.focus_handle)
            .w_full()
            .text_ui(cx)
            .when(is_card, |this| this.flex().justify_center())
            .child(content)
    }
}
