//! The card an agent's `request_secret` shows (design/secrets, topics 1 to 4 A): t3code's
//! `SecretRequestCard` inside agentZ's form card frame (`elicitation_card.rs`). Its header
//! has a lock and the request's label; its body the reason, "Open {host}" with the address
//! under it, and a field for each value, masked with an eye to show it unless the value isn't
//! secret; its footer where the values go, Decline, and Save Securely when there are several.
//!
//! The card keeps nothing it gave: Save reads its fields, replaces them with empty ones at
//! once (an emptied field's undo would bring the value back), and sends the values once. Only
//! when that fails are they put back, as t3code's card does, so several long values aren't
//! typed again. A failure shows only one of the server's known messages
//! (`secret_answer_error`).
//!
//! [`SecretCard`] is a standalone component: it answers through the [`SendSecretAnswer`] it's
//! given, [`SecretCard::for_thread`] the thread's own server's. A secret that goes into a
//! setting (`design/agent-control-everything`, topic 16 A) is asked for in the same card, whose
//! footer names the setting. [`outcome`] is the answered row's line under the tool call
//! (topic 5 B).

mod outcome;

use std::collections::BTreeMap;
use std::rc::Rc;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{SecretAnswer, SecretRequest, SecretValue};
use collections::HashMap;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, KeyBinding, SharedString,
    Subscription, Task, Window, div,
};
use text_input::{TextInput, TextInputEvent};
use ui::{Tooltip, prelude::*};

use crate::controls::{
    ActionButton, ActionStyle, CONTROL_TEXT_SIZE, error_line, field_label, link_host, text_field,
};
use crate::elicitation_card::display_url_segments;
use crate::form_fields::{FocusNextField, FocusPreviousField};
use crate::project_store::ThreadStatus;
use crate::status_marks::render_status_icon;
use crate::thread_entity::AgentThread;

pub use outcome::render_secret_outcome;

const KEY_CONTEXT: &str = "SecretCard";
/// t3code's placeholder for a single value.
const DEFAULT_PLACEHOLDER: &str = "Paste the secret";
/// The footer's shield, as t3code's privacy line has.
const SHIELD_ICON: &str = "icons/shield_check.svg";

pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT))]);
    crate::form_fields::bind_keys(KEY_CONTEXT, cx);
}

/// Sends a card's answer to its request (by the request's id) where the request lives, and
/// resolves to the one error the card may show.
pub type SendSecretAnswer =
    Rc<dyn Fn(u64, SecretAnswer, &mut App) -> Task<Result<(), &'static str>>>;

/// Keeps one card per pending secret request of the thread, in its order, keeping what's
/// typed in those still open. `asker` heads each card when it shows outside its own thread
/// (a subthread's, in its parent: "Deploy staging asks").
pub fn sync_secret_cards(
    cards: &mut Vec<Entity<SecretCard>>,
    thread: &Entity<AgentThread>,
    asker: Option<SharedString>,
    cx: &mut App,
) {
    let requests: Vec<SecretRequest> = thread
        .read(cx)
        .secret_requests()
        .iter()
        .filter(|request| request.is_pending())
        .cloned()
        .collect();
    let mut previous: HashMap<u64, Entity<SecretCard>> = cards
        .drain(..)
        .map(|card| (card.read(cx).request().id, card))
        .collect();
    for request in requests {
        let card = match previous.remove(&request.id) {
            Some(card) => {
                card.update(cx, |card, cx| {
                    card.set_request(request, cx);
                    card.set_asker(asker.clone(), cx);
                });
                card
            }
            None => {
                let thread = thread.clone();
                let asker = asker.clone();
                cx.new(|cx| SecretCard::for_thread(request, thread, cx).asked_by(asker))
            }
        };
        cards.push(card);
    }
}

/// One value's field.
struct SecretInput {
    /// Its key in the answer: the field's name, or `""` for a single value.
    key: String,
    /// Shown above it when there are several.
    label: String,
    placeholder: String,
    secret: bool,
    input: Entity<TextInput>,
}

pub struct SecretCard {
    request: SecretRequest,
    /// Who asks, when the card shows outside the thread that asked.
    asker: Option<SharedString>,
    inputs: Vec<SecretInput>,
    send: SendSecretAnswer,
    sending: bool,
    error: Option<&'static str>,
    _send: Task<()>,
    /// Save is enabled as the fields fill.
    _input_subscriptions: Vec<Subscription>,
}

impl SecretCard {
    /// A card answering through `send`.
    pub fn new(request: SecretRequest, send: SendSecretAnswer, cx: &mut Context<Self>) -> Self {
        let mut card = Self {
            request,
            asker: None,
            inputs: Vec::new(),
            send,
            sending: false,
            error: None,
            _send: Task::ready(()),
            _input_subscriptions: Vec::new(),
        };
        card.make_inputs(cx);
        card
    }

    /// A card answering on the thread's own server, over its machine's connection (topic 10 A).
    pub fn for_thread(
        request: SecretRequest,
        thread: Entity<AgentThread>,
        cx: &mut Context<Self>,
    ) -> Self {
        let send: SendSecretAnswer = Rc::new(move |request, answer, cx: &mut App| {
            thread.update(cx, |thread, cx| {
                thread.answer_secret_request(request, answer, cx)
            })
        });
        Self::new(request, send, cx)
    }

    /// Heads the card with who asks, as a subthread's does in its parent (topic 12 B).
    pub fn asked_by(mut self, asker: Option<SharedString>) -> Self {
        self.asker = asker;
        self
    }

    pub fn set_asker(&mut self, asker: Option<SharedString>, cx: &mut Context<Self>) {
        if self.asker != asker {
            self.asker = asker;
            cx.notify();
        }
    }

    pub fn request(&self) -> &SecretRequest {
        &self.request
    }

    /// The request as its thread now has it. Its fields don't change, so what's typed stays.
    pub fn set_request(&mut self, request: SecretRequest, cx: &mut Context<Self>) {
        if self.request != request {
            self.request = request;
            cx.notify();
        }
    }

    /// Whether it waits for the user.
    pub fn is_waiting(&self) -> bool {
        self.request.is_pending()
    }

    /// Whether it's the card of this tool call, waiting: the call's row hides meanwhile, as a
    /// question's does.
    pub fn asks_for(&self, tool_call_id: &acp::ToolCallId) -> bool {
        self.is_waiting() && self.request.tool_call_id.as_ref() == Some(tool_call_id)
    }

    /// The fields, in the order they show.
    #[cfg(test)]
    pub fn inputs(&self) -> Vec<Entity<TextInput>> {
        self.inputs
            .iter()
            .map(|field| field.input.clone())
            .collect()
    }

    /// The error answering gave, if the last answer failed.
    #[cfg(test)]
    pub fn error(&self) -> Option<&'static str> {
        self.error
    }

    /// Fresh, empty fields for the request's values.
    fn make_inputs(&mut self, cx: &mut Context<Self>) {
        let request = &self.request;
        let fields: Vec<(String, String, String, bool)> = if request.fields.is_empty() {
            vec![(
                String::new(),
                request.label.clone(),
                request
                    .placeholder
                    .clone()
                    .unwrap_or_else(|| DEFAULT_PLACEHOLDER.to_string()),
                true,
            )]
        } else {
            request
                .fields
                .iter()
                .map(|field| {
                    (
                        field.name.clone(),
                        field.label.clone(),
                        field.placeholder.clone().unwrap_or_default(),
                        field.secret,
                    )
                })
                .collect()
        };
        self.inputs = fields
            .into_iter()
            .map(|(key, label, placeholder, secret)| {
                let input = Self::new_input(&placeholder, secret, cx);
                SecretInput {
                    key,
                    label,
                    placeholder,
                    secret,
                    input,
                }
            })
            .collect();
        self.subscribe_to_inputs(cx);
    }

    fn new_input(placeholder: &str, secret: bool, cx: &mut Context<Self>) -> Entity<TextInput> {
        let placeholder = placeholder.to_string();
        cx.new(|cx| {
            let input = TextInput::new(placeholder, cx).tab_stop();
            if secret { input.masked() } else { input }
        })
    }

    fn subscribe_to_inputs(&mut self, cx: &mut Context<Self>) {
        self._input_subscriptions = self
            .inputs
            .iter()
            .map(|field| {
                cx.subscribe(&field.input, |this, _, event: &TextInputEvent, cx| {
                    if matches!(event, TextInputEvent::Changed) {
                        this.error = None;
                        cx.notify();
                    }
                })
            })
            .collect();
    }

    /// Whether something typed waits to be saved, which goes with the card.
    pub fn has_typed(&self, cx: &App) -> bool {
        self.inputs
            .iter()
            .any(|field| !field.input.read(cx).text().is_empty())
    }

    /// Every value has something in it, as t3code's Save needs.
    fn is_filled(&self, cx: &App) -> bool {
        self.inputs
            .iter()
            .all(|field| !field.input.read(cx).text().trim().is_empty())
    }

    /// Save Securely: reads the values, empties the fields at once and sends the values.
    pub fn save(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        if self.sending || !self.is_filled(cx) {
            return;
        }
        let typed: Vec<SecretValue> = self
            .inputs
            .iter()
            .map(|field| SecretValue::new(field.input.read(cx).text().to_string()))
            .collect();
        let values: BTreeMap<String, SecretValue> = self
            .inputs
            .iter()
            .zip(&typed)
            .map(|(field, value)| {
                let value = value.expose().trim().to_string();
                (field.key.clone(), SecretValue::new(value))
            })
            .collect();
        // New fields in place of the typed ones, whose undo would bring the values back. The
        // focus goes to the new field in the same place.
        let focused = window.as_ref().and_then(|window| {
            self.inputs
                .iter()
                .position(|field| field.input.focus_handle(cx).is_focused(window))
        });
        let emptied: Vec<Entity<TextInput>> = self
            .inputs
            .iter()
            .map(|field| Self::new_input(&field.placeholder, field.secret, cx))
            .collect();
        for (field, input) in self.inputs.iter_mut().zip(emptied) {
            field.input = input;
        }
        self.subscribe_to_inputs(cx);
        if let (Some(window), Some(position)) = (window, focused)
            && let Some(field) = self.inputs.get(position)
        {
            window.focus(&field.input.focus_handle(cx), cx);
        }
        self.answer(SecretAnswer::Save { values }, typed, cx);
    }

    pub fn decline(&mut self, cx: &mut Context<Self>) {
        if !self.sending {
            self.answer(SecretAnswer::Decline, Vec::new(), cx);
        }
    }

    /// Sends the answer. `typed`, what the fields held, is kept only until the server has it.
    fn answer(&mut self, answer: SecretAnswer, typed: Vec<SecretValue>, cx: &mut Context<Self>) {
        self.sending = true;
        self.error = None;
        cx.notify();
        let response = (self.send)(self.request.id, answer, cx);
        self._send = cx.spawn(async move |this, cx| {
            let result = response.await;
            if result.is_err() {
                this.update(cx, |this, cx| this.put_back(&typed, cx)).ok();
            }
            // After the fields' changes, which clear an error.
            this.update(cx, |this, cx| {
                this.sending = false;
                this.error = result.err();
                cx.notify();
            })
            .ok();
        });
    }

    /// Fills the fields still empty with what was typed in them, whose answer failed.
    fn put_back(&mut self, typed: &[SecretValue], cx: &mut Context<Self>) {
        for (field, value) in self.inputs.iter().zip(typed) {
            field.input.update(cx, |input, cx| {
                if input.text().is_empty() {
                    input.set_text(value.expose().to_string(), cx);
                }
            });
        }
    }

    /// One value's field: its label above it when there are several, and the eye on a
    /// masked one, as the API-key login's (`login-reveal-key`).
    fn render_field(
        &self,
        position: usize,
        field: &SecretInput,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = self.request.id;
        let input = field.input.clone();
        let is_masked = input.read(cx).is_masked();
        let frame = text_field(&input, self.error.is_some(), window, cx)
            .debug_selector(move || format!("secret-field-{id}-{position}"))
            .font_buffer(cx)
            .text_size(rems_from_px(12_f32))
            .pr_1()
            .when(field.secret, |this| {
                this.child(
                    div()
                        .debug_selector(move || format!("secret-reveal-{id}-{position}"))
                        .child(
                            IconButton::new(
                                SharedString::from(format!("secret-reveal-{id}-{position}")),
                                if is_masked {
                                    IconName::Eye
                                } else {
                                    IconName::EyeOff
                                },
                            )
                            .icon_size(IconSize::XSmall)
                            .tooltip(Tooltip::text(if is_masked { "Show" } else { "Hide" }))
                            .on_click(move |_, _, cx| {
                                input.update(cx, |input, cx| input.set_masked(!is_masked, cx))
                            }),
                        ),
                )
            });
        if self.inputs.len() == 1 {
            return frame.into_any_element();
        }
        v_flex()
            .gap_1p5()
            .child(field_label(field.label.clone()))
            .child(frame)
            .into_any_element()
    }

    fn render_save(&self, cx: &Context<Self>) -> AnyElement {
        let id = self.request.id;
        div()
            .debug_selector(move || format!("secret-save-{id}"))
            .child(
                ActionButton::new(("secret-save", id), "Save Securely")
                    .style(ActionStyle::Primary)
                    .disabled(self.sending || !self.is_filled(cx))
                    .on_click(cx.listener(|this, _, window, cx| this.save(Some(window), cx))),
            )
            .into_any_element()
    }

    /// t3code's Open link, as a button naming the page's host, with the whole address under
    /// it so the user sees where it goes (topic 3 A).
    fn render_page(&self, page: &str, cx: &Context<Self>) -> AnyElement {
        let id = self.request.id;
        let colors = cx.theme().colors();
        let label = link_host(page).map_or("Open".to_string(), |host| format!("Open {host}"));
        let url = page.to_string();
        v_flex()
            .gap_1()
            .items_start()
            .child(
                div()
                    .debug_selector(move || format!("secret-open-{id}"))
                    .child(
                        ActionButton::new(("secret-open", id), label)
                            .end_icon(Icon::new(IconName::ArrowUpRight).size(IconSize::XSmall))
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    ),
            )
            .child(
                h_flex()
                    .debug_selector(move || format!("secret-address-{id}"))
                    .min_w_0()
                    .flex_wrap()
                    .font_buffer(cx)
                    .text_size(rems_from_px(11_f32))
                    .text_color(colors.text_muted)
                    .children(display_url_segments(page)),
            )
            .into_any_element()
    }
}

impl Render for SecretCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let border = cx.theme().colors().border;
        let background = cx.theme().colors().panel_background;
        let id = self.request.id;
        let several = self.inputs.len() > 1;
        let title = match &self.asker {
            Some(asker) => format!("{asker} asks"),
            None => self.request.label.clone(),
        };
        let fields: Vec<AnyElement> = self
            .inputs
            .iter()
            .enumerate()
            .map(|(position, field)| self.render_field(position, field, window, cx))
            .collect();
        let fields = if several {
            v_flex().gap_3().children(fields).into_any_element()
        } else {
            h_flex()
                .gap_2()
                .child(div().flex_1().min_w_0().children(fields))
                .child(self.render_save(cx))
                .into_any_element()
        };
        let page = self.request.page().map(str::to_string);
        let body = v_flex()
            .px(px(14.))
            .pb(px(14.))
            .gap_3()
            .when(self.asker.is_some(), |this| {
                this.child(
                    Label::new(self.request.label.clone())
                        .size(LabelSize::Custom(rems_from_px(CONTROL_TEXT_SIZE)))
                        .weight(gpui::FontWeight::MEDIUM),
                )
            })
            .when(!self.request.reason.trim().is_empty(), |this| {
                this.child(
                    Label::new(self.request.reason.trim().to_string())
                        .size(LabelSize::Custom(rems_from_px(CONTROL_TEXT_SIZE)))
                        .color(Color::Muted),
                )
            })
            .when_some(page, |this, page| this.child(self.render_page(&page, cx)))
            .child(fields)
            .when_some(self.error, |this, error| {
                this.child(
                    div()
                        .debug_selector(move || format!("secret-error-{id}"))
                        .child(error_line(error)),
                )
            });
        // t3code's note on where the values go: a file only this thread's commands read, or
        // the setting they're for.
        let note: SharedString = match &self.request.setting {
            Some(setting) => format!("Kept out of chat, in {}", setting.kept_in).into(),
            None if several => "Kept out of chat, in private files only this thread's commands \
                can read, for 24 hours"
                .into(),
            None => "Kept out of chat, in a private file only this thread's commands can read, \
                for 24 hours"
                .into(),
        };
        let footer = h_flex()
            .px(px(14.))
            .py(px(10.))
            .gap_2()
            .border_t_1()
            .border_color(border)
            .child(
                Icon::from_path(SHIELD_ICON)
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Label::new(note).size(LabelSize::Small).color(Color::Muted)),
            )
            .child(
                div()
                    .debug_selector(move || format!("secret-decline-{id}"))
                    .child(
                        ActionButton::new(("secret-decline", id), "Decline")
                            .style(ActionStyle::Ghost)
                            .disabled(self.sending)
                            .on_click(cx.listener(|this, _, _, cx| this.decline(cx))),
                    ),
            )
            .when(several, |this| this.child(self.render_save(cx)));
        v_flex()
            .debug_selector(move || format!("secret-card-{id}"))
            .key_context(KEY_CONTEXT)
            .on_action(
                cx.listener(|this, _: &menu::Confirm, window, cx| this.save(Some(window), cx)),
            )
            .on_action(|_: &FocusNextField, window, cx| window.focus_next(cx))
            .on_action(|_: &FocusPreviousField, window, cx| window.focus_prev(cx))
            .w_full()
            .rounded(px(8.))
            .border_1()
            .border_color(border)
            .bg(background)
            .overflow_hidden()
            .child(
                h_flex()
                    .px(px(14.))
                    .py(px(10.))
                    .gap_2()
                    .child(render_status_icon(ThreadStatus::AwaitingInput))
                    .child(
                        div().flex_1().min_w_0().child(
                            Label::new(title)
                                .size(LabelSize::Custom(rems_from_px(CONTROL_TEXT_SIZE)))
                                .truncate(),
                        ),
                    ),
            )
            .child(body)
            .child(footer)
    }
}

#[cfg(test)]
mod tests;
