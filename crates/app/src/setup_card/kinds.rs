//! Each kind of setup card's heading, body and buttons: a change to allow (topic 4 B), an
//! account to sign in here (2 A), an MCP server's sign-in page (3 A) and a pairing; a failed
//! step keeps its card with Try again (5 C).

use agentz_protocol::thread::{SetupAnswer, SetupCard, SetupKind};
use gpui::{AnyElement, Context, Window};
use ui::{CopyButton, Tooltip, prelude::*};

use crate::agent_view::{AllowAlways, AllowOnce, RejectOnce};
use crate::controls::{
    ActionButton, CONTROL_TEXT_SIZE, code_boxes, fold_arrow, link_host, spinner, text_field,
};

use super::SetupCardView;

/// The card's icon and title.
pub(super) fn heading(card: &SetupCard) -> (IconName, String) {
    match &card.kind {
        SetupKind::Confirm { title, .. } => (IconName::Shield, title.clone()),
        SetupKind::Login {
            name,
            session: None,
            ..
        } => (IconName::Person, format!("Sign in to {name} here?")),
        SetupKind::Login { name, .. } => (IconName::Person, format!("Sign in to {name}")),
        SetupKind::McpSignIn { server, .. } => {
            (IconName::Lock, format!("{server} needs you to sign in"))
        }
        SetupKind::Pairing { browsers, .. } => (
            IconName::Shield,
            format!(
                "Pair {} with {}?",
                if *browsers { "a browser" } else { "a device" },
                card.machine
            ),
        ),
    }
}

fn line(text: impl Into<SharedString>) -> Label {
    Label::new(text).size(LabelSize::Custom(rems_from_px(CONTROL_TEXT_SIZE)))
}

fn error_line(id: u64, error: SharedString) -> AnyElement {
    h_flex()
        .debug_selector(move || format!("setup-card-error-{id}"))
        .items_start()
        .gap_1p5()
        .child(
            Icon::new(IconName::Warning)
                .size(IconSize::XSmall)
                .color(Color::Error),
        )
        .child(Label::new(error).size(LabelSize::Small).color(Color::Error))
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
                body.children(lines.into_iter().map(|text| line(text).into_any_element()))
            }
            SetupKind::Login {
                account_name,
                session: None,
                ..
            } => body.child(line(format!(
                "The account {account_name} logs in on {}; agents never see the login.",
                self.card.machine
            ))),
            SetupKind::Login { error, .. } => body
                .children(
                    self.login
                        .as_ref()
                        .map(|login| login.login.clone().into_any_element()),
                )
                .children(self.render_paste_back(window, cx))
                .children(error.map(|error| error_line(id, error.into()))),
            SetupKind::McpSignIn { url, error, .. } => body
                .child(self.render_page(&url, cx))
                .children(error.map(|error| error_line(id, error.into()))),
            SetupKind::Pairing { error, .. } => body
                .child(line(
                    "A device with its code can use this machine's agents, threads and \
                     terminals until you revoke it in Settings › Sharing.",
                ))
                .children(self.offer.as_ref().map(|offer| {
                    v_flex()
                        .debug_selector(move || format!("setup-card-code-{id}"))
                        .pt_1()
                        .gap_2()
                        .child(code_boxes(&offer.spaced_code(), cx))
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
                .children(error.map(|error| error_line(id, error.into()))),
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
        .children(self.answer_error.clone().map(|error| error_line(id, error)))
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

    pub(super) fn render_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let id = self.card.id;
        let answering = self.answering;
        let button = |name: &'static str, label: &'static str, answer: SetupAnswer| {
            Button::new((name, id), label)
                .label_size(LabelSize::Small)
                .disabled(answering)
                .on_click(cx.listener(move |this, _, _, cx| this.answer(answer, cx)))
        };
        let footer = h_flex()
            .px(px(14.))
            .py(px(10.))
            .gap_2()
            .border_t_1()
            .border_color(colors.border);
        let footer = match &self.card.kind {
            SetupKind::Confirm {
                can_always_allow, ..
            } => footer
                .child(div().flex_1())
                .child(
                    Button::new(("setup-card-deny", id), "Deny")
                        .label_size(LabelSize::Small)
                        .disabled(answering)
                        .key_binding(
                            ui::KeyBinding::for_action(&RejectOnce, cx).size(rems_from_px(10_f32)),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.answer(SetupAnswer::Deny, cx))),
                )
                .when(*can_always_allow, |footer| {
                    footer.child(
                        div()
                            .debug_selector(move || format!("setup-card-always-allow-{id}"))
                            .child(
                                Button::new(("setup-card-always-allow", id), "Always Allow")
                                    .label_size(LabelSize::Small)
                                    .disabled(answering)
                                    .tooltip(Tooltip::text(
                                        "Allow, and let agents do this without asking from now on",
                                    ))
                                    .key_binding(
                                        ui::KeyBinding::for_action(&AllowAlways, cx)
                                            .size(rems_from_px(10_f32)),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.answer(SetupAnswer::AlwaysAllow, cx)
                                    })),
                            ),
                    )
                })
                .child(
                    Button::new(("setup-card-allow", id), "Allow")
                        .label_size(LabelSize::Small)
                        .style(ButtonStyle::Filled)
                        .disabled(answering)
                        .key_binding(
                            ui::KeyBinding::for_action(&AllowOnce, cx).size(rems_from_px(10_f32)),
                        )
                        .on_click(
                            cx.listener(|this, _, _, cx| this.answer(SetupAnswer::Allow, cx)),
                        ),
                ),
            SetupKind::Login { session: None, .. } => footer
                .child(div().flex_1())
                .child(button("setup-card-not-now", "Not Now", SetupAnswer::NotNow))
                .child(
                    button("setup-card-sign-in", "Sign In", SetupAnswer::SignIn)
                        .style(ButtonStyle::Filled),
                ),
            SetupKind::Login { error, .. } => footer
                .child(div().flex_1())
                .child(button("setup-card-cancel", "Cancel", SetupAnswer::Cancel))
                .when(error.is_some(), |footer| {
                    footer.child(
                        button("setup-card-try-again", "Retry", SetupAnswer::TryAgain)
                            .style(ButtonStyle::Filled),
                    )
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
                        .child(
                            h_flex()
                                .flex_1()
                                .gap_1p5()
                                .child(spinner(Color::Muted))
                                .child(
                                    Label::new(format!(
                                        "Waiting for you in the browser at {host}…"
                                    ))
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                                ),
                        )
                        .child(button("setup-card-cancel", "Cancel", SetupAnswer::Cancel))
                        .child(
                            CopyButton::new(("setup-card-copy-page", id), url.clone())
                                .icon_size(IconSize::XSmall)
                                .tooltip_label("Copy Link"),
                        )
                        .child(
                            Button::new(("setup-card-open-again", id), "Open Again")
                                .label_size(LabelSize::Small)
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
                        .child(div().flex_1())
                        .child(button("setup-card-cancel", "Cancel", SetupAnswer::Cancel))
                        .child(
                            button("setup-card-sign-in", label, answer).style(ButtonStyle::Filled),
                        )
                }
            }
            SetupKind::Pairing { started, .. } => {
                if *started && self.offer.is_some() {
                    footer
                        .child(
                            h_flex()
                                .flex_1()
                                .gap_1p5()
                                .child(spinner(Color::Muted))
                                .child(
                                    Label::new("Waiting for the device…")
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                ),
                        )
                        .child(button("setup-card-cancel", "Cancel", SetupAnswer::Cancel))
                } else if *started {
                    // Another app allowed it: the code is there, never here.
                    footer
                        .child(
                            div().flex_1().child(
                                Label::new("The code is on the device that allowed it.")
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            ),
                        )
                        .child(button("setup-card-cancel", "Cancel", SetupAnswer::Cancel))
                } else {
                    footer
                        .child(div().flex_1())
                        .child(button("setup-card-deny", "Deny", SetupAnswer::Deny))
                        .child(
                            div()
                                .id(("setup-card-allow-tip", id))
                                .tooltip(Tooltip::text("Shows a code here for the device"))
                                .child(
                                    button("setup-card-allow", "Allow", SetupAnswer::Allow)
                                        .style(ButtonStyle::Filled),
                                ),
                        )
                }
            }
        };
        footer.into_any_element()
    }
}
