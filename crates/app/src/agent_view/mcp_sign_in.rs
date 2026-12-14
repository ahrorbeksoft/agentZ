//! The conversation's sign-in cards (design/mcp-auth topics 3–4): while a tool call waits
//! on one, a bordered card holds Not now — which lets the call go on — and Sign In, which
//! opens the sign-in dialog; a grant that ended mid-thread is an amber notice with
//! Authenticate; and a finished one settles to a quiet "Signed in to" line.

use agentz_protocol::Request;
use agentz_protocol::mcp_sign_in::{McpSignInCard, McpSignInRequest};
use gpui::{AnyElement, ClickEvent, Context, SharedString};
use ui::prelude::*;

use crate::controls::{ActionButton, ActionStyle};
use crate::mcp_sign_in::McpSignInDialog;

use super::{AgentView, AgentViewEvent};

impl AgentView {
    /// A card in `thread.state.mcp_sign_in_cards`, by its index there.
    pub(super) fn render_mcp_sign_in(
        &self,
        card_index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(card) = self
            .thread
            .read(cx)
            .state
            .mcp_sign_in_cards
            .get(card_index)
            .cloned()
        else {
            return div().into_any_element();
        };
        if card.signed_in {
            return self.mcp_sign_in_settled(&card, card_index);
        }
        let (title, line): (String, String) = if card.waiting {
            (
                format!("{} needs a sign-in in agentZ", card.server),
                format!(
                    "{} needs this sign-in to use the server. You'll finish it in your browser.",
                    self.agent_name(cx)
                ),
            )
        } else {
            (
                format!("{} needs a sign-in in agentZ", card.server),
                "The agent needs it to use the server. You'll finish it in your browser."
                    .to_string(),
            )
        };
        v_flex()
            .debug_selector(move || format!("mcp-sign-in-card-{card_index}"))
            .w_full()
            .px_5()
            .pb_3()
            .child(
                h_flex()
                    .gap_2p5()
                    .p_3()
                    .max_w(rems(38.))
                    .rounded_lg()
                    .border_1()
                    // Neutral for both: the notice's ⚠ is its only color
                    // (`design/thread-callouts`, 3 D).
                    .border_color(cx.theme().colors().border)
                    .bg(cx.theme().colors().panel_background)
                    .when(!card.waiting, |card| card.items_center())
                    .child(
                        // The waiting card's plug in its square; the notice's is the bare
                        // warning icon.
                        if card.waiting {
                            div()
                                .flex_none()
                                .size(px(28.))
                                .rounded_md()
                                .bg(cx.theme().colors().ghost_element_background)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(IconName::Plug)
                                        .size(IconSize::Small)
                                        .color(Color::Default),
                                )
                                .into_any_element()
                        } else {
                            Icon::new(IconName::Warning)
                                .size(IconSize::Small)
                                .color(Color::Warning)
                                .into_any_element()
                        },
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(if card.waiting {
                                Label::new(title)
                            } else {
                                Label::new(title).size(LabelSize::Custom(rems_from_px(13.0_f32)))
                            })
                            .child(
                                Label::new(if card.waiting {
                                    card.url.clone()
                                } else {
                                    line.clone()
                                })
                                .when(card.waiting, |url| {
                                    url.size(LabelSize::XSmall).color(Color::Placeholder)
                                })
                                .when(!card.waiting, |line| {
                                    line.size(LabelSize::Small).color(Color::Muted)
                                })
                                .when(card.waiting, |url| url.buffer_font(cx))
                                .truncate(),
                            )
                            .when(card.waiting, |body| {
                                body.child(
                                    Label::new(line.clone())
                                        .size(LabelSize::XSmall)
                                        .color(Color::Placeholder),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .gap_2()
                            .when(card.waiting, |buttons| {
                                let server = card.server.clone();
                                let tool_call_id = card.requested_by.clone();
                                buttons.child(
                                    div()
                                        .debug_selector(move || {
                                            format!("mcp-sign-in-not-now-{card_index}")
                                        })
                                        .child(
                                            ActionButton::new(
                                                ("mcp-sign-in-not-now", card_index),
                                                "Not now",
                                            )
                                            .style(ActionStyle::Ghost)
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    let Some(tool_call_id) = tool_call_id.clone()
                                                    else {
                                                        return;
                                                    };
                                                    this.client.read(cx).send(
                                                        Request::McpSignIn(
                                                            McpSignInRequest::NotNow {
                                                                thread_id: this.thread_id,
                                                                server: server.clone(),
                                                                tool_call_id,
                                                            },
                                                        ),
                                                        cx,
                                                    );
                                                }),
                                            ),
                                        ),
                                )
                            })
                            .child({
                                let server = card.server.clone();
                                let label: SharedString = if card.waiting {
                                    "Sign In".into()
                                } else {
                                    "Authenticate".into()
                                };
                                let id = if card.waiting {
                                    "mcp-sign-in-sign-in"
                                } else {
                                    "mcp-sign-in-authenticate"
                                };
                                let open =
                                    cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
                                        this.open_mcp_sign_in(&server, cx)
                                    });
                                div()
                                    .debug_selector(move || format!("{id}-{card_index}"))
                                    .child(if card.waiting {
                                        ActionButton::new((id, card_index), label)
                                            .style(ActionStyle::Primary)
                                            .on_click(open)
                                            .into_any_element()
                                    } else {
                                        // Filled, 22 px, a 12 px label (3 D).
                                        Button::new((id, card_index), label)
                                            .style(ButtonStyle::Filled)
                                            .label_size(LabelSize::Small)
                                            .on_click(open)
                                            .into_any_element()
                                    })
                            }),
                    ),
            )
            .into_any_element()
    }

    /// A done card's quiet line: the plug and a green check (agent-added-B, right).
    fn mcp_sign_in_settled(&self, card: &McpSignInCard, card_index: usize) -> AnyElement {
        h_flex()
            .debug_selector(move || format!("mcp-sign-in-settled-{card_index}"))
            .w_full()
            .px_5()
            .pb_3()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Icon::new(IconName::Plug)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .child(
                        Label::new(format!("Signed in to {}", card.server))
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .child(
                        Icon::new(IconName::Check)
                            .size(IconSize::XSmall)
                            .color(Color::Success),
                    ),
            )
            .into_any_element()
    }

    /// Opens the server's sign-in dialog on the thread's machine, hosted by the shell.
    fn open_mcp_sign_in(&self, server: &str, cx: &mut Context<Self>) {
        let server = server.to_string();
        let dialog = cx.new(|cx| McpSignInDialog::new(self.client.clone(), server, None, cx));
        cx.emit(AgentViewEvent::OpenMcpSignIn(dialog));
    }
}
