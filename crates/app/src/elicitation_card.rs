//! A request for input from an agent (ACP's `elicitation/create`): a form to fill in, or a URL
//! to open. The fields, their choices (`ui::ChoiceCard`), validation and the URL's safety checks
//! are ported from Zed's `agent_ui::conversation_view::elicitation`; the card is agentZ's: who's
//! asking, the fields with their labels above them, and Decline beside Submit or Open
//! (`design/agent-input/decisions.md`). An agent's own questions show one at a time.

mod fields;
mod form;
mod phone;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{Elicitation, form_questions};
use collections::{HashMap, HashSet};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, KeyBinding, MouseButton,
    SharedString, Subscription, Window, div,
};
use text_input::TextInput;
use ui::{
    CopyButton, Tooltip,
    prelude::*,
    utils::{WithRemSize, has_touch_sizes, touch_rem_size},
};

use crate::agent_login::login_elicitation;
use crate::agent_view::FocusMessageEditor;
use crate::controls::{
    ActionButton, ActionSize, ActionStyle, CONTROL_TEXT_SIZE, fold_arrow, key_hint, link_host,
    pressable,
};
use crate::form_fields::tabs_within;
use crate::project_store::ThreadStatus;
use crate::quick_loading::loading_line;
use crate::status_marks::render_status_icon;
use crate::thread_entity::AgentThread;
use fields::one_line;
use form::{Field, FormState, property_description};

const KEY_CONTEXT: &str = "ElicitationForm";
const MIN_URL_DISPLAY_SEGMENT_CHARS: usize = 16;
const MAX_URL_DISPLAY_SEGMENT_CHARS: usize = 64;
/// How many rows a text field grows to before it scrolls.
const TEXT_FIELD_MAX_LINES: usize = 2;

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", FocusMessageEditor, Some(KEY_CONTEXT)),
    ]);
    crate::form_fields::bind_keys(KEY_CONTEXT, cx);
}

/// Keeps one card per elicitation the thread is waiting on, in its order, keeping what the
/// user has typed in the ones still open. The page a login asks to open shows in the login
/// panel instead. `asker` heads each card when it shows outside its own thread (a
/// subthread's, in its parent: "Write the tests asks").
pub(crate) fn sync_elicitation_cards(
    cards: &mut Vec<Entity<ElicitationCard>>,
    thread: &Entity<AgentThread>,
    asker: Option<SharedString>,
    cx: &mut App,
) {
    let login_request = login_elicitation(thread.read(cx)).map(|elicitation| elicitation.id);
    let elicitations: Vec<Elicitation> = thread
        .read(cx)
        .elicitations()
        .iter()
        .filter(|elicitation| Some(elicitation.id) != login_request)
        .cloned()
        .collect();
    let requester_name = thread.read(cx).agent_name().clone();
    let mut previous: HashMap<u64, Entity<ElicitationCard>> = cards
        .drain(..)
        .map(|card| (card.read(cx).elicitation.id, card))
        .collect();
    for elicitation in elicitations {
        let card = match previous.remove(&elicitation.id) {
            Some(card) => {
                card.update(cx, |card, cx| {
                    if card.elicitation != elicitation || card.asker != asker {
                        card.elicitation = elicitation;
                        card.asker = asker.clone();
                        cx.notify();
                    }
                });
                card
            }
            None => {
                let thread = thread.clone();
                let requester_name = requester_name.clone();
                let asker = asker.clone();
                cx.new(|cx| ElicitationCard::new(thread, elicitation, requester_name, asker, cx))
            }
        };
        cards.push(card);
    }
}

/// Whether the agent asks its own questions, still waiting for their answers: the card is the
/// one title of the tool call that asks ([`ElicitationCard::asks_questions_for`]).
pub(crate) fn asks_own_questions(elicitation: &Elicitation) -> bool {
    !elicitation.opened
        && matches!(
            &elicitation.request.mode,
            acp::ElicitationMode::Form(mode) if form_questions(&mode.requested_schema).is_some()
        )
}

pub struct ElicitationCard {
    thread: Entity<AgentThread>,
    elicitation: Elicitation,
    requester_name: SharedString,
    /// Who asks, when the card shows outside the thread that asked.
    asker: Option<SharedString>,
    form: Option<FormState>,
    /// The agent's own questions (Claude Agent's), each a field with choices and the field
    /// for an answer of the user's own: `(field, other)`.
    questions: Option<Vec<(String, String)>>,
    /// The question shown, of several, and the one last drawn.
    step: usize,
    drawn_step: usize,
    /// The "Other" fields opened from their folded line.
    opened_others: HashSet<String>,
    /// How high the card may be on a phone's dock: its choices scroll over their buttons then.
    phone_room: Option<gpui::Pixels>,
    /// The URL's whole address, folded behind its host.
    shows_address: bool,
    /// The card's own, which tells whether something in it has the keys.
    focus_handle: FocusHandle,
    /// Text fields check what's in them as they lose focus, from the first render on.
    _blur_subscriptions: Option<Vec<Subscription>>,
}

impl ElicitationCard {
    fn new(
        thread: Entity<AgentThread>,
        elicitation: Elicitation,
        requester_name: SharedString,
        asker: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (form, questions) = match &elicitation.request.mode {
            acp::ElicitationMode::Form(mode) => {
                let schema = &mode.requested_schema;
                let questions = form_questions(schema).map(|questions| {
                    questions
                        .into_iter()
                        .map(|question| (question.field.to_string(), question.other.to_string()))
                        .collect()
                });
                (Some(FormState::new(schema, cx)), questions)
            }
            _ => (None, None),
        };
        Self {
            thread,
            elicitation,
            requester_name,
            asker,
            form,
            questions,
            step: 0,
            drawn_step: 0,
            opened_others: HashSet::default(),
            phone_room: None,
            shows_address: false,
            focus_handle: cx.focus_handle(),
            _blur_subscriptions: None,
        }
    }

    /// Whether the agent waits on it: not yet answered, or a page not yet opened.
    pub fn is_waiting(&self) -> bool {
        !self.elicitation.opened
    }

    /// Whether it asks the agent's own questions for this tool call, and they wait for an
    /// answer.
    pub fn asks_questions_for(&self, tool_call_id: &acp::ToolCallId) -> bool {
        self.is_waiting()
            && self.questions.is_some()
            && self.elicitation.tool_call_id() == Some(tool_call_id)
    }

    /// What it asks, in a line: its message, or of several questions the first, which is its
    /// field's description.
    pub fn asked(&self) -> SharedString {
        let first_question = self
            .questions
            .as_ref()
            .filter(|questions| questions.len() > 1)
            .and_then(|questions| {
                let acp::ElicitationMode::Form(mode) = &self.elicitation.request.mode else {
                    return None;
                };
                let (field, _) = questions.first()?;
                property_description(mode.requested_schema.properties.get(field)?)
            });
        let text =
            first_question.unwrap_or_else(|| self.elicitation.request.message.clone().into());
        one_line(&text).into()
    }

    /// Whether it belongs to a request rather than the conversation: a login asking for a
    /// code, say. Zed shows those beside the composer instead of in the thread.
    pub fn is_for_request(&self) -> bool {
        matches!(
            self.elicitation.request.scope(),
            acp::ElicitationScope::Request(_)
        )
    }

    fn respond(&mut self, action: acp::ElicitationAction, cx: &mut Context<Self>) {
        let id = self.elicitation.id;
        self.thread.update(cx, |thread, cx| {
            thread.respond_to_elicitation(id, action, cx)
        });
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let (Some(form), acp::ElicitationMode::Form(mode)) =
            (&mut self.form, &self.elicitation.request.mode)
        else {
            return;
        };
        match form.validate(&mode.requested_schema, cx) {
            Ok(content) => self.respond(
                acp::ElicitationAction::Accept(
                    acp::ElicitationAcceptAction::new().content(content),
                ),
                cx,
            ),
            Err(errors) => {
                // Back to the first question with a problem, when it's not the one shown.
                if let Some(step) = self.questions.as_ref().and_then(|questions| {
                    questions.iter().position(|(field, other)| {
                        errors.contains_key(field) || errors.contains_key(other)
                    })
                }) {
                    self.step = step;
                }
                form.errors = errors;
                cx.notify();
            }
        }
    }

    /// The pick of one of a field's choices. A pick of one of the agent's own questions goes on
    /// to the next.
    fn choose(&mut self, name: &str, value: &str, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.form {
            form.set(name, Field::SingleSelect(Some(value.to_string())));
        }
        let is_question = self
            .questions
            .as_ref()
            .is_some_and(|questions| questions.iter().any(|(field, _)| field == name));
        if is_question && !self.is_last_step() {
            self.step += 1;
        }
        cx.notify();
    }

    /// One of the choices of a field that takes several, on or off.
    fn toggle(&mut self, name: &str, value: &str, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.form {
            form.toggle(name, value);
            cx.notify();
        }
    }

    /// Back, to the question before.
    fn previous_question(&mut self, cx: &mut Context<Self>) {
        self.step = self.step.saturating_sub(1);
        cx.notify();
    }

    /// The field for an answer of the user's own, and whether it shows: once it's opened from
    /// "Other…", or has something in it, or something wrong with it.
    fn other_field<'a>(
        &self,
        form: &'a FormState,
        name: &str,
        cx: &App,
    ) -> Option<(&'a Entity<TextInput>, bool)> {
        let Some(Field::Text(input)) = form.fields.get(name) else {
            return None;
        };
        let is_open = self.opened_others.contains(name)
            || !input.read(cx).text().is_empty()
            || form.errors.contains_key(name);
        Some((input, is_open))
    }

    /// "Other…": its field shows, with the keys.
    fn open_other(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.opened_others.insert(name.to_string());
        if let Some(form) = &self.form
            && let Some((input, _)) = self.other_field(form, name, cx)
        {
            window.focus(&input.focus_handle(cx), cx);
        }
        cx.notify();
    }

    /// Whether the question shown is the last, or the form isn't asked a question at a time.
    fn is_last_step(&self) -> bool {
        self.questions
            .as_ref()
            .is_none_or(|questions| self.step + 1 >= questions.len())
    }

    /// Enter and the foot's button: the next question, or Submit on the last.
    fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.is_last_step() {
            self.submit(cx);
        } else {
            self.step += 1;
            cx.notify();
        }
    }

    /// Checks a text field as it loses focus, so a wrong value says why before Submit. An
    /// empty one waits for Submit to say it's required.
    fn check_field(&mut self, name: &str, cx: &mut Context<Self>) {
        let (Some(form), acp::ElicitationMode::Form(mode)) =
            (&mut self.form, &self.elicitation.request.mode)
        else {
            return;
        };
        let is_empty = matches!(
            form.fields.get(name),
            Some(Field::Text(input)) if input.read(cx).text().trim().is_empty()
        );
        if is_empty {
            return;
        }
        let error = form
            .validate(&mode.requested_schema, cx)
            .err()
            .and_then(|mut errors| errors.remove(name));
        match error {
            Some(error) => {
                form.errors.insert(name.to_string(), error);
            }
            None => {
                form.errors.remove(name);
            }
        }
        cx.notify();
    }

    /// The form's text fields, in the order they show.
    #[cfg(test)]
    pub(crate) fn text_inputs_for_test(&self) -> Vec<Entity<TextInput>> {
        let (Some(form), acp::ElicitationMode::Form(mode)) =
            (&self.form, &self.elicitation.request.mode)
        else {
            return Vec::new();
        };
        mode.requested_schema
            .properties
            .keys()
            .filter_map(|name| match form.fields.get(name) {
                Some(Field::Text(input)) => Some(input.clone()),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn set_phone_room(&mut self, room: gpui::Pixels) {
        self.phone_room = Some(room);
    }

    /// Whether an answer of the user's own is typed over a phone's keyboard, which leaves the
    /// card little room.
    fn is_typing_on_phone(&self, window: &Window, cx: &App) -> bool {
        self.phone_room.is_some_and(|room| room < px(400.)) && self.is_typing(window, cx)
    }

    /// Whether one of its text fields has the keyboard.
    pub(crate) fn is_typing(&self, window: &Window, cx: &App) -> bool {
        self.form.as_ref().is_some_and(|form| {
            form.fields.values().any(|field| match field {
                Field::Text(input) => input.focus_handle(cx).is_focused(window),
                _ => false,
            })
        })
    }

    fn watch_blurs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self._blur_subscriptions.is_some() {
            return;
        }
        let inputs: Vec<(String, Entity<TextInput>)> = self
            .form
            .iter()
            .flat_map(|form| &form.fields)
            .filter_map(|(name, field)| match field {
                Field::Text(input) => Some((name.clone(), input.clone())),
                _ => None,
            })
            .collect();
        let subscriptions = inputs
            .into_iter()
            .map(|(name, input)| {
                cx.on_blur(&input.focus_handle(cx), window, move |this, _, cx| {
                    this.check_field(&name, cx)
                })
            })
            .collect();
        self._blur_subscriptions = Some(subscriptions);
    }

    /// Zed's Open: opening the URL accepts it, and the card waits for the agent to say the
    /// user finished there.
    fn open(&mut self, cx: &mut Context<Self>) {
        let Some(url) = self.elicitation.url() else {
            return;
        };
        cx.open_url(url);
        if !self.elicitation.opened {
            self.respond(
                acp::ElicitationAction::Accept(acp::ElicitationAcceptAction::new()),
                cx,
            );
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        let id = self.elicitation.id;
        self.thread
            .update(cx, |thread, cx| thread.dismiss_elicitation(id, cx));
    }

    /// Where the page is, so it can be checked before opening it: its host, large, a warning
    /// when an internationalized address could imitate another, and the whole address, wrapped,
    /// behind "Show Address".
    fn render_url(&self, url: &str, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let id = self.elicitation.id;
        let shows_address = self.shows_address;
        v_flex()
            .gap_2()
            .when_some(url_host(url), |this, (host, decoded_host)| {
                this.child(
                    h_flex()
                        .debug_selector(move || format!("elicitation-host-{id}"))
                        .gap_2()
                        .child(render_page_security(PageSecurity::of(url), id))
                        .child(Label::new(host).size(LabelSize::Large)),
                )
                .when_some(decoded_host, |this, decoded_host| {
                    this.child(
                        h_flex()
                            .items_start()
                            .gap_1p5()
                            .child(
                                Icon::new(IconName::Warning)
                                    .size(IconSize::XSmall)
                                    .color(Color::Warning),
                            )
                            .child(
                                Label::new(format!(
                                    "This internationalized address displays as \
                                     {decoded_host}. Verify it carefully."
                                ))
                                .size(LabelSize::Small)
                                .color(Color::Warning),
                            ),
                    )
                })
            })
            .child(
                h_flex().child(
                    pressable(
                        h_flex()
                            .id(("elicitation-show-address", id))
                            .debug_selector(move || format!("elicitation-show-address-{id}"))
                            .gap_1()
                            .px_1()
                            .mx(px(-4.))
                            .rounded_sm(),
                        {
                            let card = cx.entity();
                            move |_, cx| {
                                card.update(cx, |this, cx| {
                                    this.shows_address = !this.shows_address;
                                    cx.notify();
                                })
                            }
                        },
                        cx,
                    )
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
                    h_flex()
                        .debug_selector(move || format!("elicitation-address-{id}"))
                        .min_w_0()
                        .flex_wrap()
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.editor_background)
                        .font_buffer(cx)
                        .text_size(rems_from_px(12_f32))
                        .text_color(colors.text_muted)
                        .children(display_url_segments(url)),
                )
            })
            .into_any_element()
    }

    /// × in the card's corner, ACP's third answer: Cancel, or once its page is open, the card
    /// alone goes.
    fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.elicitation.opened {
            self.dismiss(cx)
        } else {
            self.respond(acp::ElicitationAction::Cancel, cx)
        }
    }

    /// Submit or Open, with Decline beside it. Once the page is open, the card waits for the
    /// agent to say the user finished there.
    fn render_footer(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let id = self.elicitation.id;
        let url = self.elicitation.url().map(str::to_string);
        let footer = h_flex()
            .px(px(14.))
            .py(px(10.))
            .gap_2()
            .border_t_1()
            .border_color(colors.border);
        let decline = ActionButton::new(("elicitation-decline", id), "Decline")
            .style(ActionStyle::Ghost)
            .on_click(
                cx.listener(|this, _, _, cx| this.respond(acp::ElicitationAction::Decline, cx)),
            );
        // On a phone the answers share the card's width, as an approval's do.
        let touch = crate::responsive::is_touch_layout(window);
        let fills = has_touch_sizes(cx);
        let size = if fills {
            ActionSize::Sheet
        } else {
            ActionSize::Default
        };
        let decline = if fills {
            div()
                .flex_1()
                .child(decline.style(ActionStyle::Outline).size(size))
        } else {
            div().child(decline)
        };
        let Some(url) = url else {
            let is_last_step = self.is_last_step();
            // Submit stays dim until every required field has something in it.
            let lacks_required = match (&self.form, &self.elicitation.request.mode) {
                (Some(form), acp::ElicitationMode::Form(mode)) => {
                    form.lacks_required(&mode.requested_schema, cx)
                }
                _ => false,
            };
            // No keyboard to press ⏎ on (audit 7): touch hides the hint. So does the message
            // editor having the keys, which ⏎ then goes to.
            let takes_keys = !touch && self.focus_handle.contains_focused(window, cx);
            return footer
                .when(!fills, |footer| {
                    footer.child(h_flex().flex_1().gap_1().when(
                        is_last_step && takes_keys,
                        |this| {
                            this.child(
                                div()
                                    .debug_selector(move || format!("elicitation-hint-{id}"))
                                    .child(key_hint("⏎", cx)),
                            )
                            .child(
                                Label::new("to submit")
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            )
                        },
                    ))
                })
                .child(decline)
                .child(
                    div()
                        .debug_selector(move || format!("elicitation-submit-{id}"))
                        .when(fills, |this| this.flex_1())
                        .child(if is_last_step {
                            ActionButton::new(("elicitation-submit", id), "Submit")
                                .style(ActionStyle::Primary)
                                .size(size)
                                .disabled(lacks_required)
                                .on_click(cx.listener(|this, _, _, cx| this.submit(cx)))
                        } else {
                            ActionButton::new(("elicitation-submit", id), "Next")
                                .style(ActionStyle::Primary)
                                .size(size)
                                .on_click(cx.listener(|this, _, _, cx| this.confirm(cx)))
                        }),
                )
                .into_any_element();
        };
        if self.elicitation.opened {
            return footer
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(loading_line("Waiting for you to finish in your browser…")),
                )
                .child(
                    ActionButton::new(("elicitation-open", id), "Open Again")
                        .end_icon(Icon::new(IconName::ArrowUpRight).size(IconSize::XSmall))
                        .on_click(cx.listener(|this, _, _, cx| this.open(cx))),
                )
                .into_any_element();
        }
        let open_label = link_host(&url).map_or("Open".to_string(), |host| format!("Open {host}"));
        footer
            .when(!fills, |this| this.child(div().flex_1()))
            .child(
                div()
                    .debug_selector(move || format!("elicitation-copy-link-{id}"))
                    .child(
                        CopyButton::new(("elicitation-copy-link", id), url)
                            .icon_size(IconSize::XSmall)
                            .tooltip_label("Copy Link"),
                    ),
            )
            .child(decline)
            .child(
                div().when(fills, |this| this.flex_1().min_w_0()).child(
                    ActionButton::new(("elicitation-open", id), open_label)
                        .style(ActionStyle::Primary)
                        .size(size)
                        .end_icon(Icon::new(IconName::ArrowUpRight).size(IconSize::XSmall))
                        .on_click(cx.listener(|this, _, _, cx| this.open(cx))),
                ),
            )
            .into_any_element()
    }
}

impl Focusable for ElicitationCard {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ElicitationCard {
    // AnyElement, not the v_flex: the phone's question card returns early.
    #[allow(refining_impl_trait_reachable)]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.watch_blurs(window, cx);
        // The choice with the keys goes with its question: they stay in the card.
        if std::mem::replace(&mut self.drawn_step, self.step) != self.step
            && self.focus_handle.contains_focused(window, cx)
        {
            window.focus(&self.focus_handle, cx);
        }
        // On a phone the agent's own questions are the dock's card (topic 11); forms and
        // URLs keep this one.
        if crate::responsive::has_phone_chrome(window) && self.questions.is_some() {
            return self.render_phone_questions(window, cx).into_any_element();
        }
        let border = cx.theme().colors().border;
        let background = cx.theme().colors().panel_background;
        let id = self.elicitation.id;
        let is_url = self.elicitation.url().is_some();
        // A page's card says in its title who sends you there and why, in the agent's words.
        let title = match &self.asker {
            Some(asker) => format!("{asker} asks"),
            None if is_url => one_line(&self.elicitation.request.message),
            None => format!("{} is asking", self.requester_name),
        };
        let title_says_why = is_url && self.asker.is_none();
        // Of several questions, each step shows its own.
        let asks_one_at_a_time = self
            .questions
            .as_ref()
            .is_some_and(|questions| questions.len() > 1);
        let body = v_flex().px(px(14.)).pb(px(14.)).gap_3().when(
            !title_says_why && !asks_one_at_a_time,
            |this| {
                this.child(
                    Label::new(self.elicitation.request.message.clone())
                        .size(LabelSize::Custom(rems_from_px(CONTROL_TEXT_SIZE))),
                )
            },
        );
        let body = match &self.elicitation.request.mode {
            acp::ElicitationMode::Form(mode) => body.child(self.render_form(mode, window, cx)),
            acp::ElicitationMode::Url(mode) => body.child(self.render_url(&mode.url, cx)),
            _ => body,
        };
        // Zed's elicitation card: Tab and Shift-Tab go through what's in it.
        tabs_within(v_flex(), &self.focus_handle)
            .debug_selector(move || format!("elicitation-card-{id}"))
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            // A click beside its fields leaves the keys where they were.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| this.confirm(cx)))
            .w_full()
            .rounded(px(8.))
            .border_1()
            .border_color(border)
            .bg(background)
            .overflow_hidden()
            .child(
                WithRemSize::new(touch_rem_size(window.rem_size(), cx))
                    .flex()
                    .flex_col()
                    .w_full()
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
                            )
                            // ACP's third answer, Cancel: the request goes away unanswered.
                            .child(
                                div()
                                    .on_action(
                                        cx.listener(|this, _: &menu::Confirm, _, cx| {
                                            this.cancel(cx)
                                        }),
                                    )
                                    .child(
                                        IconButton::new(
                                            ("elicitation-cancel", id),
                                            IconName::Close,
                                        )
                                        .icon_size(IconSize::Small)
                                        .tab_index(0isize)
                                        .tooltip(Tooltip::text("Cancel"))
                                        .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                                    ),
                            ),
                    )
                    .child(body),
            )
            .child(self.render_footer(window, cx))
            .into_any_element()
    }
}

/// How the page of a URL to open is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PageSecurity {
    /// Over https.
    Encrypted,
    /// On the machine itself, where nothing is between.
    Local,
    /// Over plain http.
    Open,
}

impl PageSecurity {
    fn of(url: &str) -> Self {
        let Ok(url) = url::Url::parse(url) else {
            return Self::Open;
        };
        let is_local = match url.host() {
            Some(url::Host::Domain(domain)) => domain == "localhost",
            Some(url::Host::Ipv4(address)) => address.is_loopback(),
            Some(url::Host::Ipv6(address)) => address.is_loopback(),
            None => false,
        };
        match url.scheme() {
            "https" => Self::Encrypted,
            _ if is_local => Self::Local,
            _ => Self::Open,
        }
    }
}

/// Before the host of the page an elicitation asks to open: a lock only when it's encrypted.
fn render_page_security(security: PageSecurity, id: u64) -> AnyElement {
    let (icon, color) = match security {
        PageSecurity::Encrypted => (IconName::Lock, Color::Success),
        PageSecurity::Local => (IconName::ToolWeb, Color::Muted),
        PageSecurity::Open => (IconName::Warning, Color::Warning),
    };
    div()
        .id(("elicitation-page-security", id))
        .child(Icon::new(icon).size(IconSize::Small).color(color))
        .when(security == PageSecurity::Open, |mark| {
            mark.tooltip(Tooltip::text("Not encrypted"))
        })
        .into_any_element()
}

/// The URL's host, and how it reads decoded when it's an internationalized address, which can
/// imitate another (Zed warns about those).
fn url_host(url: &str) -> Option<(String, Option<String>)> {
    let url = url::Url::parse(url).ok()?;
    let host = url.host_str()?.to_string();
    let is_internationalized = host.split('.').any(|label| label.starts_with("xn--"));
    let decoded_host = is_internationalized
        .then(|| idna::domain_to_unicode(&host).0)
        .filter(|decoded| decoded != &host);
    Some((host, decoded_host))
}

/// Splits a URL into pieces that can wrap, at `/`, `?`, `&` or `#` once a piece is long
/// enough, never dropping a character, as Zed does.
pub(crate) fn display_url_segments(url: &str) -> Vec<SharedString> {
    let mut segments = Vec::new();
    let mut segment = String::new();
    let mut segment_chars = 0;
    let mut characters = url.chars().peekable();
    while let Some(character) = characters.next() {
        segment.push(character);
        segment_chars += 1;
        let at_boundary = segment_chars >= MIN_URL_DISPLAY_SEGMENT_CHARS
            && matches!(character, '/' | '?' | '&' | '#');
        let at_length = segment_chars >= MAX_URL_DISPLAY_SEGMENT_CHARS;
        if characters.peek().is_some() && (at_boundary || at_length) {
            segments.push(std::mem::take(&mut segment).into());
            segment_chars = 0;
        }
    }
    if !segment.is_empty() {
        segments.push(segment.into());
    }
    segments
}

#[cfg(test)]
mod tests;
