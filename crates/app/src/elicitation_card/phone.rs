//! The phone's question card (`design/mobile-view`, topic 11, mock `questions-A`): the agent's
//! own questions one at a time in the dock, radio and check rows a thumb can reach, "Other…"
//! and Answer as touch buttons. Forms and URLs keep the desktop card; the same handlers answer
//! here, so a pick is the same pick as on the desktop.

use agent_client_protocol::v1::schema as acp;
use gpui::{AnyElement, Context, Focusable as _, SharedString, Window, div, px};
use ui::{
    prelude::*,
    utils::{WithRemSize, touch_rem_size},
};

use super::ElicitationCard;
use super::fields::render_recommended;
use super::form::{
    Field, FormState, multi_select_options, property_description, property_title,
    single_select_options,
};
use crate::controls::text_field;
use crate::project_store::ThreadStatus;
use crate::status_marks::render_status_icon;
use crate::theme_colors::control_accent;
use crate::touch_controls::touch_button;

impl ElicitationCard {
    /// One question of the agent's own, in the dock's card: its choices as rows with a radio
    /// or check mark, its own answer behind "Other…", and Next or Answer at the bottom.
    pub(super) fn render_phone_questions(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = self.elicitation.id;
        let (panel_background, text_placeholder) = {
            let colors = cx.theme().colors();
            (colors.panel_background, colors.text_placeholder)
        };
        let error_color = cx.theme().status().error;
        let purple = ThreadStatus::AwaitingInput.color().color(cx);
        let acp::ElicitationMode::Form(mode) = &self.elicitation.request.mode else {
            return div().into_any_element();
        };
        let schema = &mode.requested_schema;
        let (Some(form), Some(questions)) = (&self.form, &self.questions) else {
            return div().into_any_element();
        };
        let Some((name, other)) = questions.get(self.step) else {
            return div().into_any_element();
        };
        let (Some(property), Some(field)) = (schema.properties.get(name), form.fields.get(name))
        else {
            return div().into_any_element();
        };
        let count = questions.len();
        // One question is the request's message; of several, each its own description.
        let question: SharedString = if count > 1 {
            property_description(property).unwrap_or_else(|| property_title(name, property))
        } else {
            self.elicitation.request.message.clone().into()
        };
        let title = property_title(name, property);
        let is_opened = self.elicitation.opened;
        let header = h_flex()
            .items_start()
            .px(px(14.))
            .pt(px(12.))
            .pb(px(6.))
            .gap(px(8.))
            .child(
                div()
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .child(render_status_icon(ThreadStatus::AwaitingInput)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(rems_from_px(15_f32))
                    .child(question.clone()),
            )
            // ACP's third answer, Cancel, as the desktop card's ✕, in a thumb's reach of it.
            .child(
                div()
                    .id(("elicitation-cancel-phone", id))
                    .debug_selector(move || format!("elicitation-cancel-{id}"))
                    .flex_none()
                    .size(px(44.))
                    .mt(px(-12.))
                    .mr(px(-14.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if is_opened {
                            this.dismiss(cx)
                        } else {
                            this.respond(acp::ElicitationAction::Cancel, cx)
                        }
                    }))
                    .child(
                        Icon::new(IconName::Close)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    ),
            );
        let asker = self.asker.as_ref().map(|asker| {
            div()
                .px(px(14.))
                .pb(px(6.))
                .text_size(rems_from_px(11_f32))
                .text_color(cx.theme().colors().text_muted)
                .child(format!("{asker} asks"))
        });
        // Which question of several, with Back.
        let stepper = (count > 1).then(|| {
            h_flex()
                .px(px(14.))
                .pb(px(6.))
                .when(self.step > 0, |this| {
                    this.child(
                        h_flex()
                            .id(("elicitation-back", id))
                            .debug_selector(move || format!("elicitation-back-{id}"))
                            .gap_1()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.step = this.step.saturating_sub(1);
                                cx.notify();
                            }))
                            .child(
                                Label::new("‹ Back")
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            ),
                    )
                })
                .child(div().flex_1())
                .child(
                    div()
                        .debug_selector(move || format!("elicitation-step-{id}"))
                        .child(
                            Label::new(format!("{} of {count}", self.step + 1))
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                )
        });
        // The field's short title, only when it isn't the question itself.
        let field_header = (title != question.as_ref()).then(|| {
            div()
                .px(px(14.))
                .pb(px(4.))
                .text_size(rems_from_px(11_f32))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(text_placeholder)
                .child(title.to_uppercase())
        });

        let error = form.errors.get(name).cloned();
        // Over the keyboard the answer being typed has the room.
        let choices = (!self.is_typing_on_phone(window, cx))
            .then(|| self.render_phone_choices(name, property, field, window, cx))
            .map(|choices| {
                div()
                    .id(("elicitation-choices", id))
                    .flex_shrink(1.)
                    .min_h(px(96.))
                    .overflow_y_scroll()
                    .child(choices)
            });
        let other_field = self.render_phone_other(schema, form, other, window, cx);
        let footer = self.render_phone_footer(schema, form, name, other, cx);

        v_flex()
            .debug_selector(move || format!("elicitation-card-{id}"))
            .key_context(super::KEY_CONTEXT)
            .on_action(
                cx.listener(|this, _: &menu::Confirm, window, cx| {
                    this.go_on_from_phone(window, cx)
                }),
            )
            .when_some(self.phone_room, |card, room| card.max_h(room))
            .w_full()
            .rounded(px(14.))
            .border_1()
            .border_color(purple.opacity(0.5))
            .bg(panel_background)
            .overflow_hidden()
            .child(header.flex_none())
            .children(asker)
            .children(stepper)
            .children(field_header)
            .children(choices)
            .children(error.map(|error| {
                div()
                    .px(px(14.))
                    .py(px(4.))
                    .text_size(rems_from_px(12_f32))
                    .text_color(error_color)
                    .child(error)
            }))
            .children(other_field)
            .child(footer)
            .into_any_element()
    }

    /// The next question, or the answers sent. The next one's choices need the room of the
    /// keyboard an answer was typed on.
    fn go_on_from_phone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was_typing = self.is_typing(window, cx);
        self.confirm(cx);
        if was_typing {
            window.dismiss_virtual_keyboard();
            window.blur(cx);
        }
    }

    /// The question's choices as rows: the same ids, selectors and answers as the desktop's
    /// cards, the mark a ring or a checked box.
    fn render_phone_choices(
        &self,
        name: &str,
        property: &acp::ElicitationPropertySchema,
        field: &Field,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let border = colors.border;
        match field {
            Field::SingleSelect(selected) => {
                let options = match property {
                    acp::ElicitationPropertySchema::String(schema) => single_select_options(schema),
                    _ => Vec::new(),
                };
                let mut column = v_flex().w_full();
                for option in &options {
                    let is_selected = selected.as_ref() == Some(&option.value);
                    let field_name = name.to_string();
                    let value = option.value.clone();
                    column = column.child(self.render_phone_choice_row(
                        format!(
                            "elicitation-select-{}-{name}-{}",
                            self.elicitation.id, option.value
                        ),
                        true,
                        option,
                        is_selected,
                        cx.listener(move |this, _, _, cx| {
                            if let Some(form) = &mut this.form {
                                form.set(&field_name, Field::SingleSelect(Some(value.clone())));
                            }
                            // A pick of the agent's questions goes on to the next, as on the
                            // desktop.
                            let is_question = this.questions.as_ref().is_some_and(|questions| {
                                questions.iter().any(|(field, _)| field == &field_name)
                            });
                            if is_question && !this.is_last_step() {
                                this.step += 1;
                            }
                            cx.notify();
                        }),
                        border,
                        cx,
                    ));
                }
                column.into_any_element()
            }
            Field::MultiSelect(selected) => {
                let options = match property {
                    acp::ElicitationPropertySchema::Array(schema) => multi_select_options(schema),
                    _ => Vec::new(),
                };
                let mut column = v_flex().w_full();
                for option in &options {
                    let is_selected = selected.contains(&option.value);
                    let field_name = name.to_string();
                    let value = option.value.clone();
                    column = column.child(self.render_phone_choice_row(
                        format!(
                            "elicitation-multi-{}-{name}-{}",
                            self.elicitation.id, option.value
                        ),
                        false,
                        option,
                        is_selected,
                        cx.listener(move |this, _, _, cx| {
                            if let Some(form) = &mut this.form {
                                form.toggle(&field_name, &value);
                                cx.notify();
                            }
                        }),
                        border,
                        cx,
                    ));
                }
                column.into_any_element()
            }
            // Anything else is the desktop's control, padded into the card.
            _ => div()
                .px(px(14.))
                .py(px(8.))
                .child(self.render_control(name, property, field, None, window, cx))
                .into_any_element(),
        }
    }

    /// One choice row: the ring or box, the words, the agent's "Recommended" tag.
    fn render_phone_choice_row(
        &self,
        id: String,
        radio: bool,
        option: &super::form::ChoiceOption,
        is_selected: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
        border: gpui::Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let accent = control_accent(cx);
        let (label, is_recommended) = agentz_protocol::thread::recommended_choice(&option.label);
        let mark = if radio {
            div()
                .size(px(20.))
                .flex_none()
                .rounded_full()
                .border(if is_selected { px(6.) } else { px(1.5) })
                .border_color(if is_selected {
                    accent.fill
                } else {
                    accent.edge
                })
                .into_any_element()
        } else {
            div()
                .size(px(20.))
                .flex_none()
                .rounded(px(5.))
                .when(is_selected, |this| {
                    this.bg(accent.fill).child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                Icon::new(IconName::Check)
                                    .size(IconSize::XSmall)
                                    .color(Color::Custom(accent.mark)),
                            ),
                    )
                })
                .when(!is_selected, |this| {
                    this.border(px(1.5)).border_color(accent.edge)
                })
                .into_any_element()
        };
        h_flex()
            .id(SharedString::from(id.clone()))
            .debug_selector(move || id)
            .min_h(px(48.))
            .px(px(14.))
            .py(px(8.))
            .gap(px(10.))
            .border_t_1()
            .border_color(border)
            .cursor_pointer()
            .items_center()
            .on_click(on_click)
            .child(mark)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .flex_wrap()
                            .child(
                                div()
                                    .text_size(rems_from_px(15_f32))
                                    .child(label.to_string()),
                            )
                            .when(is_recommended, |this| this.child(render_recommended(cx))),
                    )
                    .children(option.description.clone().map(|description| {
                        div()
                            .text_size(rems_from_px(12_f32))
                            .text_color(colors.text_muted)
                            .child(description)
                    })),
            )
            .into_any_element()
    }

    /// The user's own answer, once it's open: the field at the phone's 16 px.
    fn render_phone_other(
        &self,
        schema: &acp::ElicitationSchema,
        form: &FormState,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        schema.properties.get(name)?;
        let Some(Field::Text(input)) = form.fields.get(name) else {
            return None;
        };
        let error = form.errors.get(name);
        let is_open = self.opened_others.contains(name)
            || !input.read(cx).text().is_empty()
            || error.is_some();
        if !is_open {
            return None;
        }
        let colors = cx.theme().colors();
        Some(
            div()
                .px(px(14.))
                .py(px(8.))
                .border_t_1()
                .border_color(colors.border)
                .child(
                    WithRemSize::new(touch_rem_size(window.rem_size(), cx))
                        .w_full()
                        .child(text_field(input, error.is_some(), window, cx).w_full()),
                )
                .children(error.map(|error| {
                    div()
                        .pt(px(4.))
                        .text_size(rems_from_px(12_f32))
                        .text_color(cx.theme().status().error)
                        .child(error.clone())
                }))
                .into_any_element(),
        )
    }

    /// "Other…" and Answer or Next, the touch buttons of the mock.
    fn render_phone_footer(
        &self,
        schema: &acp::ElicitationSchema,
        form: &FormState,
        question: &str,
        other: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = self.elicitation.id;
        let is_last_step = self.is_last_step();
        let lacks_required = form.lacks_required(schema, cx);
        // "Other…" only while the question has its Other field closed.
        let other_input = form.fields.get(other).and_then(|field| match field {
            Field::Text(input) => Some(input.clone()),
            _ => None,
        });
        let other_is_open = other_input.as_ref().is_some_and(|input| {
            self.opened_others.contains(other)
                || !input.read(cx).text().is_empty()
                || form.errors.contains_key(other)
        });
        let is_answered = match form.fields.get(question) {
            Some(Field::SingleSelect(picked)) => picked.is_some(),
            Some(Field::MultiSelect(picked)) => !picked.is_empty(),
            _ => true,
        } || other_input
            .as_ref()
            .is_some_and(|input| !input.read(cx).text().trim().is_empty());
        let name = other.to_string();
        let other_button = if let (Some(input), false) = (other_input, other_is_open) {
            Some(
                div().flex_1().child(
                    touch_button(
                        SharedString::from(format!("elicitation-other-{id}-{name}")),
                        "Other…",
                        false,
                        cx,
                    )
                    .debug_selector({
                        let name = name.clone();
                        move || format!("elicitation-other-{id}-{name}")
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.opened_others.insert(name.clone());
                        window.focus(&input.focus_handle(cx), cx);
                        window.request_virtual_keyboard();
                        cx.notify();
                    })),
                ),
            )
        } else {
            None
        };
        let submit = if is_last_step {
            let button = touch_button(
                SharedString::from(format!("elicitation-submit-{id}")),
                "Answer",
                true,
                cx,
            )
            .debug_selector(move || format!("elicitation-submit-{id}"));
            if lacks_required {
                button.opacity(0.5).into_any_element()
            } else {
                button
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx)))
                    .into_any_element()
            }
        } else {
            touch_button(
                SharedString::from(format!("elicitation-submit-{id}")),
                // Nothing picked yet, it goes on without an answer.
                if is_answered { "Next" } else { "Skip" },
                is_answered,
                cx,
            )
            .debug_selector(move || format!("elicitation-submit-{id}"))
            .on_click(cx.listener(|this, _, window, cx| this.go_on_from_phone(window, cx)))
            .into_any_element()
        };
        h_flex()
            .px(px(12.))
            .py(px(10.))
            .gap(px(8.))
            .children(other_button)
            .child(div().flex_1().child(submit))
            .into_any_element()
    }
}
