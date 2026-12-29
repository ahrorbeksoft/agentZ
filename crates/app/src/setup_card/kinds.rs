//! Each kind of setup card's heading, body and buttons: a change to allow (topic 4 B), an
//! account to sign in here (2 A), an MCP server's sign-in page (3 A) and a pairing; a failed
//! step keeps its card with Try again (5 C).

use agentz_protocol::thread::{SetupAnswer, SetupCard, SetupKind};
use gpui::{Action, AnyElement, App, Context, Window};
use ui::{CopyButton, Tooltip, prelude::*};

use crate::agent_view::{AllowAlways, AllowOnce, RejectOnce};
use crate::controls::{
    ActionButton, ActionStyle, CONTROL_TEXT_SIZE, code_boxes, error_line, fold_arrow, link_host,
    text_field,
};
use crate::privacy::blur_emails_in_text;
use crate::quick_loading::loading_line;

use super::SetupCardView;

/// The card's title.
pub(super) fn heading(card: &SetupCard) -> String {
    match &card.kind {
        SetupKind::Confirm { title, .. } => title.clone(),
        SetupKind::Login {
            name,
            session: None,
            ..
        } => format!("Sign in to {name} here?"),
        SetupKind::Login { name, .. } => format!("Sign in to {name}"),
        SetupKind::McpSignIn { server, .. } => format!("{server} needs you to sign in"),
        SetupKind::Pairing { browsers, .. } => format!(
            "Pair {} with {}?",
            if *browsers { "a browser" } else { "a device" },
            card.machine
        ),
    }
}

/// The server names an account by its email, which privacy mode blurs.
fn line(key: String, text: impl Into<SharedString>, cx: &App) -> AnyElement {
    let label = |part| Label::new(part).size(LabelSize::Custom(rems_from_px(CONTROL_TEXT_SIZE)));
    blur_emails_in_text(&key, text, label, cx)
}

fn card_error(id: u64, error: SharedString) -> AnyElement {
    error_line(error)
        .debug_selector(move || format!("setup-card-error-{id}"))
        .into_any_element()
}

impl SetupCardView {
    pub(super) fn render_body(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = self.card.id;
        let body = v_flex().px(px(14.)).pb(px(14.)).gap_2();
        let body = match self.card.kind.clone() {
            SetupKind::Confirm { lines, .. } => {
                let lines = lines.into_iter().enumerate();
                body.children(
                    lines.map(|(index, text)| {
                        line(format!("setup-card-line-{id}-{index}"), text, cx)
                    }),
                )
            }
            SetupKind::Login {
                account_name,
                session: None,
                ..
            } => {
                let text = format!(
                    "The account {account_name} logs in on {}; agents never see the login.",
                    self.card.machine
                );
                body.child(line(format!("setup-card-line-{id}"), text, cx))
            }
            SetupKind::Login { error, .. } => body
                .children(
                    self.login
                        .as_ref()
                        .and_then(|login| login.login.read(cx).step_line(cx))
                        .map(|step| line(format!("setup-card-step-{id}"), step.to_string(), cx)),
                )
                .children(
                    self.login
                        .as_ref()
                        .map(|login| login.login.clone().into_any_element()),
                )
                .children(self.render_paste_back(window, cx))
                .children(error.map(|error| card_error(id, error.into()))),
            SetupKind::McpSignIn { url, error, .. } => body
                .child(self.render_page(&url, cx))
                .children(error.map(|error| card_error(id, error.into()))),
            SetupKind::Pairing { error, .. } => body
                .child(line(
                    format!("setup-card-line-{id}"),
                    "A device with its code can use this machine's agents, threads and \
                     terminals until you revoke it in Settings › Sharing.",
                    cx,
                ))
                .children(self.offer.as_ref().map(|offer| {
                    v_flex()
                        .debug_selector(move || format!("setup-card-code-{id}"))
                        .pt_1()
                        .gap_2()
                        .child(code_boxes(&offer.spaced_code(), cx))
                        .children(offer.only_here.as_ref().map(|why| {
                            // The computer by its name: the card may show on another.
                            let text = format!(
                                "Only a browser on {} can use this code: {why}",
                                self.card.machine
                            );
                            div()
                                .debug_selector(move || format!("setup-card-only-here-{id}"))
                                .child(line(format!("setup-card-only-here-{id}"), text, cx))
                        }))
                        .child(
                            h_flex()
                                .gap_1()
                                .child(
                                    div().min_w_0().child(
                                        Label::new(offer.link.clone())
                                            .size(LabelSize::Small)
                                            .color(Color::Muted)
                                            .truncate(),
                                    ),
                                )
                                .child(
                                    CopyButton::new(
                                        ("setup-card-copy-link", id),
                                        offer.link.clone(),
                                    )
                                    .icon_size(IconSize::XSmall)
                                    .tooltip_label("Copy Link"),
                                ),
                        )
                        .into_any_element()
                }))
                .children(error.map(|error| card_error(id, error.into()))),
        };
        // What the user said that led here, dim, so a request they didn't make stands out.
        body.when(!self.card.because.is_empty(), |body| {
            body.child(
                div()
                    .debug_selector(move || format!("setup-card-because-{id}"))
                    .child(
                        Label::new(format!("You asked: {}", self.card.because))
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
            )
        })
        .children(self.answer_error.clone().map(|error| card_error(id, error)))
        .into_any_element()
    }

    /// The web app can't reach the agent's `localhost`: the address the browser ended on is
    /// pasted back, for the server to replay on the agent's machine (topic 6 A).
    fn render_paste_back(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !cfg!(target_family = "wasm") {
            return None;
        }
        let login = self.login.as_ref()?;
        login.connection.read(cx).login_page()?;
        let id = self.card.id;
        Some(
            v_flex()
                .debug_selector(move || format!("setup-card-paste-back-{id}"))
                .gap_1()
                .child(
                    Label::new(
                        "When the page says you're signed in, paste the address it ended on:",
                    )
                    .size(LabelSize::Small)
                    .color(Color::Muted),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .child(text_field(&self.paste, false, window, cx)),
                        )
                        .child(
                            ActionButton::new(("setup-card-paste-done", id), "Done")
                                .disabled(self.answering)
                                .on_click(cx.listener(|this, _, _, cx| this.complete_login(cx))),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The sign-in page: its host big with its lock, its whole address folded.
    fn render_page(&self, url: &str, cx: &mut Context<Self>) -> AnyElement {
        let id = self.card.id;
        let shows_address = self.shows_address;
        v_flex()
            .gap_2()
            .children(link_host(url).map(|host| {
                h_flex()
                    .gap_2()
                    .child(
                        Icon::new(IconName::Lock)
                            .size(IconSize::Small)
                            .color(Color::Success),
                    )
                    .child(Label::new(host).size(LabelSize::Large))
            }))
            .child(
                h_flex().child(
                    h_flex()
                        .id(("setup-card-show-address", id))
                        .debug_selector(move || format!("setup-card-show-address-{id}"))
                        .gap_1()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.shows_address = !this.shows_address;
                            cx.notify();
                        }))
                        .child(
                            Label::new(if shows_address {
                                "Hide Address"
                            } else {
                                "Show Address"
                            })
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                        )
                        .child(fold_arrow(shows_address)),
                ),
            )
            .when(shows_address, |this| {
                this.child(
                    Label::new(url.to_string())
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
            })
            .into_any_element()
    }

    /// The card's answers, as a question's (`design/consistency`, topic 8): the yes last and
    /// tinted, the no plain at its left.
    pub(super) fn render_footer(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let id = self.card.id;
        let answering = self.answering;
        let button = |name: &'static str, label: &'static str, answer: SetupAnswer| {
            ActionButton::new((name, id), label)
                .disabled(answering)
                .on_click(cx.listener(move |this, _, _, cx| this.answer(answer, cx)))
        };
        let no = |name, label, answer| button(name, label, answer).style(ActionStyle::Ghost);
        let yes = |name, label, answer| button(name, label, answer).style(ActionStyle::Primary);
        // Touch has no keys to press, as on a question and a permission.
        let has_keys = !crate::responsive::is_touch_layout(window);
        let key = |action: &dyn Action, cx: &App| {
            has_keys.then(|| ui::KeyBinding::for_action(action, cx))
        };
        let footer = h_flex()
            .px(px(14.))
            .py(px(10.))
            .gap_2()
            // Three answers with their keys take a second line in a narrow pane.
            .flex_wrap()
            .justify_end()
            .border_t_1()
            .border_color(colors.border);
        // Beside an answer, what the card waits for, filling the line.
        let waiting = |text: String| div().flex_1().min_w_0().child(loading_line(text));
        let footer = match &self.card.kind {
            SetupKind::Confirm {
                can_always_allow, ..
            } => footer
                .child(named(
                    "setup-card-deny",
                    id,
                    no("setup-card-deny", "Deny", SetupAnswer::Deny)
                        .key_binding(key(&RejectOnce, cx)),
                ))
                .when(*can_always_allow, |footer| {
                    footer.child(
                        named(
                            "setup-card-always-allow",
                            id,
                            button(
                                "setup-card-always-allow",
                                "Always Allow",
                                SetupAnswer::AlwaysAllow,
                            )
                            .key_binding(key(&AllowAlways, cx)),
                        )
                        .id(("setup-card-always-allow-tip", id))
                        .tooltip(Tooltip::text(
                            "Allow, and let agents do this without asking from now on",
                        )),
                    )
                })
                .child(named(
                    "setup-card-allow",
                    id,
                    yes("setup-card-allow", "Allow", SetupAnswer::Allow)
                        .key_binding(key(&AllowOnce, cx)),
                )),
            SetupKind::Login { session: None, .. } => footer
                .child(no("setup-card-not-now", "Not Now", SetupAnswer::NotNow))
                .child(yes("setup-card-sign-in", "Sign In", SetupAnswer::SignIn)),
            SetupKind::Login { error, .. } => footer
                .child(no("setup-card-cancel", "Cancel", SetupAnswer::Cancel))
                .when(error.is_some(), |footer| {
                    footer.child(yes("setup-card-try-again", "Retry", SetupAnswer::TryAgain))
                }),
            SetupKind::McpSignIn {
                url,
                started,
                error,
                ..
            } => {
                let host = link_host(url).unwrap_or_else(|| url.clone());
                if *started && error.is_none() {
                    let url = url.clone();
                    footer
                        .child(waiting(format!(
                            "Waiting for you in the browser at {host}…"
                        )))
                        .child(
                            CopyButton::new(("setup-card-copy-page", id), url.clone())
                                .icon_size(IconSize::XSmall)
                                .tooltip_label("Copy Link"),
                        )
                        .child(no("setup-card-cancel", "Cancel", SetupAnswer::Cancel))
                        .child(
                            ActionButton::new(("setup-card-open-again", id), "Open Again")
                                .disabled(answering)
                                .end_icon(Icon::new(IconName::ArrowUpRight).size(IconSize::XSmall))
                                .on_click(move |_, _, cx| cx.open_url(&url)),
                        )
                } else {
                    let (label, answer) = if error.is_some() {
                        ("Retry", SetupAnswer::TryAgain)
                    } else {
                        ("Sign In", SetupAnswer::SignIn)
                    };
                    footer
                        .child(no("setup-card-cancel", "Cancel", SetupAnswer::Cancel))
                        .child(yes("setup-card-sign-in", label, answer))
                }
            }
            SetupKind::Pairing { started, .. } => {
                if *started && self.offer.is_some() {
                    footer
                        .child(waiting("Waiting for the device…".to_string()))
                        .child(no("setup-card-cancel", "Cancel", SetupAnswer::Cancel))
                } else if *started {
                    // Another app allowed it: the code is there, never here.
                    footer
                        .child(
                            div().flex_1().min_w_0().child(
                                Label::new("The code is on the device that allowed it.")
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            ),
                        )
                        .child(no("setup-card-cancel", "Cancel", SetupAnswer::Cancel))
                } else {
                    footer
                        .child(no("setup-card-deny", "Deny", SetupAnswer::Deny))
                        .child(
                            div()
                                .id(("setup-card-allow-tip", id))
                                .tooltip(Tooltip::text("Shows a code here for the device"))
                                .child(yes("setup-card-allow", "Allow", SetupAnswer::Allow)),
                        )
                }
            }
        };
        footer.into_any_element()
    }
}

/// `button`, as tests find it.
fn named(name: &'static str, id: u64, button: ActionButton) -> Div {
    div()
        .debug_selector(move || format!("{name}-{id}"))
        .child(button)
}
