//! A form's fields as the card shows them, one question at a time for an agent's own
//! questions: each field's label over its control, a text field, a number, or choices.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::recommended_choice;
use gpui::{AnyElement, App, ClickEvent, Context, Role, SharedString, Window, div};
use ui::{
    Checkbox, ChoiceCard, ToggleState,
    prelude::*,
    utils::{TOUCH_HEIGHT, has_touch_sizes},
};

use super::ElicitationCard;
use super::form::{
    ChoiceOption, Field, FormState, property_description, property_options, property_title,
};
use crate::controls::{CONTROL_TEXT_SIZE, error_line, field_label, pressable, text_field};
use crate::theme_colors::words_on_tint;

impl ElicitationCard {
    pub(super) fn render_form(
        &self,
        mode: &acp::ElicitationFormMode,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(form) = &self.form else {
            return div().into_any_element();
        };
        let schema = &mode.requested_schema;
        if let Some(questions) = &self.questions {
            return self.render_question(schema, form, questions, window, cx);
        }
        v_flex()
            .gap_4()
            .when(
                schema.title.is_some() || schema.description.is_some(),
                |this| {
                    this.child(
                        v_flex()
                            .gap_0p5()
                            .when_some(schema.title.clone(), |this, title| {
                                this.child(Label::new(title).size(LabelSize::Small))
                            })
                            .when_some(schema.description.clone(), |this, description| {
                                this.child(
                                    Label::new(description)
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                )
                            }),
                    )
                },
            )
            .children(schema.properties.iter().filter_map(|(name, property)| {
                let field = form.fields.get(name)?;
                let is_required = schema
                    .required
                    .as_deref()
                    .unwrap_or_default()
                    .contains(name);
                Some(self.render_field(
                    name,
                    property,
                    field,
                    is_required,
                    form.errors.get(name),
                    window,
                    cx,
                ))
            }))
            .into_any_element()
    }

    /// One of the agent's own questions: which it is of several, with Back, then the
    /// question, its header, its choices, and "Other…" folded until it's clicked.
    fn render_question(
        &self,
        schema: &acp::ElicitationSchema,
        form: &FormState,
        questions: &[(String, String)],
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = self.elicitation.id;
        let Some((name, other)) = questions.get(self.step) else {
            return div().into_any_element();
        };
        let (Some(property), Some(field)) = (schema.properties.get(name), form.fields.get(name))
        else {
            return div().into_any_element();
        };
        let count = questions.len();
        let error = form.errors.get(name);
        let stepper = (count > 1).then(|| {
            h_flex()
                .gap_2()
                .when(self.step > 0, |this| {
                    let card = cx.entity();
                    this.child(
                        pressable(
                            h_flex()
                                .id(("elicitation-back", id))
                                .debug_selector(move || format!("elicitation-back-{id}"))
                                .gap_1()
                                .px_1()
                                .mx(px(-4.))
                                .rounded_sm(),
                            move |_, cx| card.update(cx, |this, cx| this.previous_question(cx)),
                            cx,
                        )
                        .child(
                            Icon::new(IconName::ChevronLeft)
                                .size(IconSize::XSmall)
                                .color(Color::Muted),
                        )
                        .child(
                            Label::new("Back")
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
        // Of several, each question is its field's description; one alone is the message.
        let question = (count > 1)
            .then(|| property_description(property))
            .flatten()
            .map(|question| {
                Label::new(question).size(LabelSize::Custom(rems_from_px(CONTROL_TEXT_SIZE)))
            });
        v_flex()
            .gap_3()
            .children(stepper)
            .children(question)
            .child(
                v_flex()
                    .gap_1p5()
                    .child(field_label(property_title(name, property)))
                    .child(self.render_control(name, property, field, error, window, cx))
                    .children(error.map(|error| error_line(error.clone()))),
            )
            .children(self.render_other(schema, form, other, window, cx))
            .into_any_element()
    }

    /// The field for an answer of the user's own: a folded "Other…" line until it's clicked
    /// or has something in it.
    fn render_other(
        &self,
        schema: &acp::ElicitationSchema,
        form: &FormState,
        name: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let id = self.elicitation.id;
        let property = schema.properties.get(name)?;
        let (input, is_open) = self.other_field(form, name, cx)?;
        let error = form.errors.get(name);
        let title = property_title(name, property);
        if !is_open {
            let name = name.to_string();
            let card = cx.entity();
            let selector = format!("elicitation-other-{id}-{name}");
            return Some(
                h_flex()
                    .child(
                        pressable(
                            h_flex()
                                .id(SharedString::from(selector.clone()))
                                .debug_selector(move || selector)
                                .gap_1()
                                .px_1()
                                .mx(px(-4.))
                                .rounded_sm(),
                            move |window, cx| {
                                card.update(cx, |this, cx| this.open_other(&name, window, cx))
                            },
                            cx,
                        )
                        .child(
                            Icon::new(IconName::Plus)
                                .size(IconSize::XSmall)
                                .color(Color::Muted),
                        )
                        .child(
                            Label::new(format!("{title}…"))
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                    )
                    .into_any_element(),
            );
        }
        Some(
            v_flex()
                .gap_1p5()
                .child(field_label(title))
                .children(property_description(property).map(|description| {
                    Label::new(description)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                }))
                .child(text_field(input, error.is_some(), window, cx))
                .children(error.map(|error| error_line(error.clone())))
                .into_any_element(),
        )
    }

    fn render_field(
        &self,
        name: &str,
        property: &acp::ElicitationPropertySchema,
        field: &Field,
        is_required: bool,
        error: Option<&SharedString>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = self.elicitation.id;
        let title = property_title(name, property);
        let description = property_description(property).map(|description| {
            Label::new(description)
                .size(LabelSize::Small)
                .color(Color::Muted)
        });
        let error_label = error.map(|error| {
            let selector = format!("elicitation-error-{id}-{name}");
            error_line(error.clone()).debug_selector(move || selector)
        });
        let control = {
            let selector = format!("elicitation-field-{id}-{name}");
            div()
                .debug_selector(move || selector)
                .child(self.render_control(name, property, field, error, window, cx))
        };
        // A checkbox has its label beside it.
        let label = (!matches!(field, Field::Boolean(_))).then(|| {
            h_flex()
                .child(field_label(title))
                .when(is_required, |this| this.child(required_mark(name)))
        });
        v_flex()
            .gap_1p5()
            .children(label)
            .children(description)
            .child(control)
            .children(error_label)
            .into_any_element()
    }

    /// A field's control: a checkbox with its label, a text field, or its choices. A choice of
    /// one of the agent's questions goes on to the next question.
    pub(super) fn render_control(
        &self,
        name: &str,
        property: &acp::ElicitationPropertySchema,
        field: &Field,
        error: Option<&SharedString>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = self.elicitation.id;
        match field {
            Field::Boolean(value) => {
                let next_value = !*value;
                let field_name = name.to_string();
                let is_required = match &self.elicitation.request.mode {
                    acp::ElicitationMode::Form(mode) => mode
                        .requested_schema
                        .required
                        .as_deref()
                        .unwrap_or_default()
                        .iter()
                        .any(|required| required == name),
                    _ => false,
                };
                let focus_ring = ui::utils::focus_ring(cx);
                let state = if *value {
                    ToggleState::Selected
                } else {
                    ToggleState::Unselected
                };
                h_flex()
                    .id(SharedString::from(format!("elicitation-bool-{id}-{name}")))
                    .tab_index(0)
                    // As wide as its words, with room for the ring around them.
                    .self_start()
                    .mx(px(-4.))
                    .px(px(4.))
                    .gap_2()
                    .when(has_touch_sizes(cx), |this| this.min_h(TOUCH_HEIGHT))
                    .cursor_pointer()
                    .rounded_sm()
                    .focus_visible(move |this| this.shadow(focus_ring))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(form) = &mut this.form {
                            form.set(&field_name, Field::Boolean(next_value));
                            cx.notify();
                        }
                    }))
                    .child(div().child(Checkbox::new(
                        SharedString::from(format!("elicitation-bool-check-{id}-{name}")),
                        state,
                    )))
                    .child(
                        Label::new(property_title(name, property))
                            .size(LabelSize::Custom(rems_from_px(CONTROL_TEXT_SIZE))),
                    )
                    .when(is_required, |this| this.child(required_mark(name)))
                    .into_any_element()
            }
            Field::Text(input) => text_field(input, error.is_some(), window, cx).into_any_element(),
            Field::SingleSelect(selected) => {
                let options = property_options(property);
                v_flex()
                    .id(SharedString::from(format!(
                        "elicitation-select-{id}-{name}"
                    )))
                    .role(Role::RadioGroup)
                    .aria_label(property_title(name, property))
                    .gap_1()
                    .children(options.iter().map(|option| {
                        let is_selected = selected.as_ref() == Some(&option.value);
                        let field_name = name.to_string();
                        let value = option.value.clone();
                        choice(
                            ChoiceCard::radio,
                            format!("elicitation-select-{id}-{name}-{}", option.value),
                            option,
                            is_selected,
                            error.is_some(),
                            cx.listener(move |this, _, _, cx| this.choose(&field_name, &value, cx)),
                            cx,
                        )
                    }))
                    .into_any_element()
            }
            Field::MultiSelect(selected) => {
                let options = property_options(property);
                v_flex()
                    .id(SharedString::from(format!("elicitation-multi-{id}-{name}")))
                    .role(Role::Group)
                    .aria_label(property_title(name, property))
                    .gap_1()
                    .children(options.iter().map(|option| {
                        let is_selected = selected.contains(&option.value);
                        let field_name = name.to_string();
                        let value = option.value.clone();
                        choice(
                            ChoiceCard::checkbox,
                            format!("elicitation-multi-{id}-{name}-{}", option.value),
                            option,
                            is_selected,
                            error.is_some(),
                            cx.listener(move |this, _, _, cx| this.toggle(&field_name, &value, cx)),
                            cx,
                        )
                    }))
                    .into_any_element()
            }
        }
    }
}

/// A choice as Zed's `ChoiceCard` (`ChoiceCard::radio` or `ChoiceCard::checkbox`). The one
/// the agent suggests ("… (Recommended)") has a tag instead.
fn choice(
    card: fn(SharedString, SharedString, bool) -> ChoiceCard,
    id: String,
    option: &ChoiceOption,
    is_selected: bool,
    is_invalid: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let (label, is_recommended) = recommended_choice(&option.label);
    let card = card(
        SharedString::from(id.clone()),
        SharedString::from(label.to_string()),
        is_selected,
    )
    .when_some(option.description.clone(), |this, description| {
        this.description(description)
    })
    .when(is_recommended, |this| this.tag(render_recommended(cx)))
    .invalid(is_invalid)
    .on_click(on_click);
    div().debug_selector(move || id).child(card)
}

/// The tag on the answer an agent recommends, in the accent on a tint of it.
pub(super) fn render_recommended(cx: &App) -> impl IntoElement + use<> {
    const TINT: f32 = 0.15;
    let accent = cx.theme().colors().border_focused;
    div()
        .flex_none()
        .px(px(6.))
        .rounded(px(4.))
        .bg(accent.opacity(TINT))
        .text_size(rems_from_px(11_f32))
        .text_color(words_on_tint(accent, TINT, cx))
        .child("Recommended")
}

/// The red star after a required field's label.
fn required_mark(name: &str) -> impl IntoElement {
    let name = name.to_string();
    div()
        .debug_selector(move || format!("elicitation-required-{name}"))
        .child(Label::new(" *").size(LabelSize::Small).color(Color::Error))
}

pub(super) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
