//! The login as each layout shows it: a thread's card, a dialog's body and an account's rows,
//! each the usual way to log in as one button with the others under it, or the picked one's
//! step (`design/december-29`, topic 3 A).

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::{LoginInput, login_input, logs_in_through_terminal};
use gpui::{AnyElement, App, ClickEvent, Context, FontWeight, SharedString, Window, div};
use markdown::{MarkdownElement, MarkdownFont, MarkdownStyle};
use ui::{Tooltip, prelude::*};

use super::ways::{self, Way};
use super::{AgentLogin, CARD_KEY_CONTEXT, CARD_WIDTH, LoginCheck, LoginLayout};
use crate::agent_icons::agent_logo_or;
use crate::controls::{
    ActionButton, ActionSize, ActionStyle, CARD_CORNER_RADIUS, error_line, fold_arrow, icon_tile,
};
use crate::dialog_layout::{FooterRole, SHEET_TITLE_SIZE, dialog_footer, footer_button, in_sheet};
use crate::quick_loading::loading_line;

/// Between a login's parts: its head, its button and what's under it.
pub(crate) const PARTS_GAP: Pixels = px(14.);

/// A login's head, in its card and its dialogs: the agent's logo on the title's line, and
/// under it, from the edge, what the agent said or the step's way.
pub(crate) fn login_head(
    agent_id: Option<&AgentId>,
    title: impl Into<SharedString>,
    line: Option<AnyElement>,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    let logo = match agent_id {
        Some(agent_id) => agent_logo_or(agent_id, IconName::Sparkle, Color::Default, cx),
        None => Icon::new(IconName::Sparkle),
    };
    v_flex()
        .gap_1()
        .child(
            h_flex()
                .gap(px(9.))
                .child(logo.size(IconSize::Custom(rems_from_px(20_f32))))
                .child(
                    div()
                        .min_w_0()
                        .text_size(if in_sheet(window) {
                            SHEET_TITLE_SIZE.into()
                        } else {
                            gpui::AbsoluteLength::from(rems_from_px(15_f32))
                        })
                        // As tall as the logo.
                        .when(!in_sheet(window), |title| {
                            title.line_height(rems_from_px(20_f32))
                        })
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(cx.theme().colors().text)
                        .child(title.into()),
                ),
        )
        .children(line)
}

/// The muted line under a login's title.
pub(crate) fn login_line(line: impl Into<SharedString>) -> AnyElement {
    Label::new(line)
        .size(LabelSize::Small)
        .color(Color::Muted)
        .into_any_element()
}

/// A step's foot: Back at the left, and what else there is at the right. On a phone they share
/// the row.
pub(crate) fn login_foot(
    back: Option<AnyElement>,
    buttons: Vec<AnyElement>,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    if in_sheet(window) {
        dialog_footer(None, back.into_iter().chain(buttons).collect(), window, cx)
    } else {
        // Its words, not its box, are on the card's edge.
        let back = back.map(|back| h_flex().ml(px(-12.)).child(back).into_any_element());
        dialog_footer(back, buttons, window, cx)
    }
}

/// Back to the ways to log in, at the left of a step's foot.
pub(crate) fn back_button(
    id: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &Window,
) -> AnyElement {
    if in_sheet(window) {
        return footer_button(id, "Back", FooterRole::Cancel, false, on_click, window);
    }
    div()
        .debug_selector(move || id.into())
        .child(
            ActionButton::new(id, "Back")
                .style(ActionStyle::Ghost)
                .start_icon(Icon::new(IconName::ChevronLeft).size(IconSize::Small))
                .on_click(on_click),
        )
        .into_any_element()
}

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

    /// The picked method while its step shows: its name, or for a key or a gateway, whose
    /// fields have labels, what it is.
    pub(crate) fn step_line(&self, cx: &App) -> Option<SharedString> {
        let thread = self.thread.read(cx);
        let method = thread
            .authenticating()
            .or(self.entering.as_ref())
            .or(self.chosen.as_ref())?;
        let way = Way::of(self.agent_id.as_ref(), method, thread.agent_name());
        match login_input(method) {
            LoginInput::Nothing => Some(way.name),
            LoginInput::ApiKey | LoginInput::Gateway => way.line.or(Some(way.name)),
        }
    }

    /// Under the title: the step's way, else what the agent said, else the account it's for,
    /// else that every thread with the agent shares the login.
    pub(crate) fn head_line(&self, window: &Window, cx: &App) -> AnyElement {
        if let Some(line) = self.step_line(cx) {
            return login_line(line);
        }
        if let Some(description) = self.render_description(window, cx) {
            return description;
        }
        login_line(self.account.clone().unwrap_or_else(|| {
            format!(
                "Every thread with {} shares the login.",
                self.thread.read(cx).agent_name()
            )
            .into()
        }))
    }

    /// The usual way as the one button, with the others folded under it. `inset` is how far a
    /// row lights up past its text.
    fn render_ways(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let thread = self.thread.read(cx);
        let agent_name = thread.agent_name().clone();
        let has_terminal_method = thread.auth_methods().iter().any(logs_in_through_terminal);
        let Some((usual, others)) = ways::by_use(self.agent_id.as_ref(), thread.auth_methods())
        else {
            return div().into_any_element();
        };
        let sheet = in_sheet(window);
        let way = Way::of(self.agent_id.as_ref(), &usual, &agent_name);
        let selector = format!("login-method-{}", usual.id().0);
        let main = v_flex()
            .gap(px(7.))
            .child(
                div()
                    .debug_selector({
                        let selector = selector.clone();
                        move || selector
                    })
                    .child(
                        ActionButton::new(SharedString::from(selector), way.button)
                            .style(ActionStyle::Primary)
                            .size(if sheet {
                                ActionSize::Sheet
                            } else {
                                ActionSize::Wide
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.choose(usual.clone(), window, cx)
                            })),
                    ),
            )
            .children(way.button_line.map(|line| {
                h_flex()
                    .justify_center()
                    .text_center()
                    .child(Label::new(line).size(LabelSize::Small).color(Color::Muted))
            }));
        let check_again = has_terminal_method.then(|| self.render_check_again(cx));
        if others.is_empty() {
            return v_flex()
                .gap(PARTS_GAP)
                .child(main)
                .children(check_again)
                .into_any_element();
        }
        let is_open = self.shows_other_ways;
        let has_check_again = check_again.is_some();
        let fold = h_flex()
            .id("login-other-ways")
            .debug_selector(|| "login-other-ways".into())
            .h(if sheet { px(44.) } else { px(32.) })
            // Room for the focus ring around the words, which stay in line.
            .px(px(6.))
            .mx(px(-6.))
            .justify_between()
            .rounded_sm()
            .cursor_pointer()
            .child(
                Label::new("Other ways")
                    .size(LabelSize::Custom(rems_from_px(13_f32)))
                    .color(Color::Muted),
            )
            .child(fold_arrow(is_open).size(IconSize::Small))
            .on_click(cx.listener(|this, _, _, cx| {
                this.shows_other_ways = !this.shows_other_ways;
                cx.notify();
            }));
        let rows: Vec<AnyElement> = if is_open {
            others
                .into_iter()
                .map(|method| self.render_way(method, &agent_name, sheet, cx))
                .collect()
        } else {
            Vec::new()
        };
        v_flex()
            .gap(PARTS_GAP)
            .child(main)
            .child(
                v_flex()
                    .gap_0p5()
                    // The line and the rows are taller than their text, which the card's edge
                    // is measured from.
                    .mb(if sheet || is_open && has_check_again {
                        px(0.)
                    } else if !is_open {
                        px(-4.)
                    } else {
                        px(-8.)
                    })
                    .child(fold)
                    .children(rows)
                    .children(check_again.filter(|_| is_open).map(|line| line.pt_1())),
            )
            .into_any_element()
    }

    /// For a login made elsewhere: Check Again, that it checks, then what it found while that's
    /// still nothing.
    fn render_check_again(&self, cx: &mut Context<Self>) -> gpui::Div {
        let row = h_flex()
            .debug_selector(|| "login-check-again".into())
            .gap_1();
        let words = match self.check {
            Some(LoginCheck::Checking) => return row.child(loading_line("Checking…")),
            Some(LoginCheck::StillLoggedOut) => "Still logged out.",
            None => "Logged in another way?",
        };
        row.child(Label::new(words).size(LabelSize::Small).color(Color::Muted))
            .child(
                div()
                    .id("login-retry")
                    // Room for the focus ring around the words, which stay in line.
                    .px_1()
                    .mx(px(-4.))
                    .rounded_sm()
                    .cursor_pointer()
                    .text_color(cx.theme().colors().text_accent)
                    .hover(|link| link.underline())
                    .child(
                        Label::new("Check Again")
                            .size(LabelSize::Small)
                            .color(Color::Accent),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.check_again(window, cx))),
            )
    }

    /// One of the other ways: its icon in a tile, its name, what it does and a chevron.
    fn render_way(
        &self,
        method: acp::AuthMethod,
        agent_name: &SharedString,
        sheet: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hover = cx.theme().colors().element_hover;
        let way = Way::of(self.agent_id.as_ref(), &method, agent_name);
        let selector = format!("login-method-{}", method.id().0);
        // What the agent says of it, where the row says it in other words or cuts it.
        let description = ways::method_description(&method, agent_name);
        h_flex()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector)
            // It lights up past its text at both sides.
            .mx(px(-10.))
            .px(px(10.))
            .h(if sheet { px(56.) } else { px(50.) })
            .flex_none()
            .gap_3()
            .rounded_md()
            .cursor_pointer()
            .hover(move |row| row.bg(hover))
            .child(icon_tile(Icon::new(way.icon).color(Color::Muted), px(28.), cx).rounded(px(7.)))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(Label::new(way.name).truncate())
                    .children(way.line.map(|line| {
                        Label::new(line)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate()
                    })),
            )
            .child(
                Icon::new(IconName::ChevronRight)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .when_some(description, |row, description| {
                row.tooltip(Tooltip::text(description))
            })
            .on_click(
                cx.listener(move |this, _, window, cx| this.choose(method.clone(), window, cx)),
            )
            .into_any_element()
    }

    /// A dialog's body, under the head and over the foot that are the dialog's own.
    fn render_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.render_step(window, cx) {
            Some(step) => step,
            None => self.render_ways(window, cx),
        }
    }

    /// In an account's card, whose own head is over it: the ways, or the picked one's step
    /// with Back.
    fn render_rows(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let border = cx.theme().colors().border;
        let step = self.render_step(window, cx);
        let is_choosing = step.is_none();
        let body = match step {
            Some(step) => step,
            None => self.render_ways(window, cx),
        };
        let description = is_choosing
            .then(|| self.render_description(window, cx))
            .flatten();
        v_flex()
            .border_t_1()
            .border_color(border)
            .child(
                v_flex()
                    .p_4()
                    .gap(PARTS_GAP)
                    .children(description)
                    .child(body),
            )
            // In line with the account's card.
            .children(self.render_footer(window, cx).map(|foot| foot.px_4()))
            .into_any_element()
    }

    /// A thread's card, in the look of the login's dialogs.
    fn render_card(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let agent_name = self.thread.read(cx).agent_name().clone();
        let step = self.render_step(window, cx);
        let error = self
            .thread
            .read(cx)
            .auth_error()
            .filter(|_| step.is_none())
            .cloned()
            .map(error_line);
        let line = self.head_line(window, cx);
        let head = login_head(
            self.agent_id.as_ref(),
            format!("Log in to {agent_name}"),
            Some(line),
            window,
            cx,
        );
        let body = match step {
            Some(step) => step,
            None => self.render_ways(window, cx),
        };
        v_flex()
            .debug_selector(|| "login-card".into())
            .w_full()
            .max_w(CARD_WIDTH)
            .rounded(CARD_CORNER_RADIUS)
            .border_1()
            .border_color(colors.border)
            .bg(colors.elevated_surface_background)
            .child(
                v_flex()
                    .p_5()
                    .gap(PARTS_GAP)
                    .child(head.children(error))
                    .child(body),
            )
            .children(self.render_footer(window, cx))
            .into_any_element()
    }
}

impl Render for AgentLogin {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refocus_after_step(window, cx);
        let content = match self.layout {
            LoginLayout::Rows => self.render_rows(window, cx),
            LoginLayout::Card => self.render_card(window, cx),
            LoginLayout::Dialog => self.render_dialog(window, cx),
        };
        div()
            // What had the keys goes as a step takes the ways' place, so they stay here.
            .track_focus(&self.focus_handle)
            .w_full()
            .text_ui(cx)
            .when(self.layout == LoginLayout::Card, |this| {
                this.key_context(CARD_KEY_CONTEXT).flex().justify_center()
            })
            .child(content)
    }
}
