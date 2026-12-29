//! What's been entered in a form, and its validation against the request's schema, ported
//! from Zed's `agent_ui::conversation_view::elicitation`.

use std::collections::BTreeMap;

use agent_client_protocol::v1::schema as acp;
use collections::{HashMap, HashSet};
use gpui::{App, Entity, SharedString};
use text_input::TextInput;
use ui::prelude::*;

use super::TEXT_FIELD_MAX_LINES;

pub(super) enum Field {
    Text(Entity<TextInput>),
    Boolean(bool),
    SingleSelect(Option<String>),
    MultiSelect(HashSet<String>),
}

/// What the user has entered in a form, field by field.
pub(super) struct FormState {
    pub(super) fields: HashMap<String, Field>,
    pub(super) errors: HashMap<String, SharedString>,
}

impl FormState {
    pub(super) fn new(schema: &acp::ElicitationSchema, cx: &mut App) -> Self {
        let required = schema.required.as_deref().unwrap_or_default();
        // Text wraps, as an answer may be a sentence or two; a number stays on one line.
        let text_input = |default: Option<String>, wraps: bool, cx: &mut App| {
            cx.new(|cx| {
                // Tab goes through the form's fields, its checkboxes too, as in Zed's.
                let mut input = TextInput::new("", cx).tab_stop();
                if wraps {
                    input = input.wrapping(TEXT_FIELD_MAX_LINES);
                }
                if let Some(default) = default {
                    input.set_text(default, cx);
                }
                input
            })
        };
        let mut fields = HashMap::default();
        for (name, property) in &schema.properties {
            let is_required = required.contains(name);
            let field = match property {
                acp::ElicitationPropertySchema::String(schema) => {
                    let options = single_select_options(schema);
                    if options.is_empty() {
                        Field::Text(text_input(schema.default.clone(), true, cx))
                    } else {
                        // A default that isn't one of the options is dropped; a required
                        // choice starts on the first.
                        let value = schema
                            .default
                            .clone()
                            .filter(|default| options.iter().any(|option| &option.value == default))
                            .or_else(|| {
                                is_required
                                    .then(|| options.first().map(|option| option.value.clone()))
                                    .flatten()
                            });
                        Field::SingleSelect(value)
                    }
                }
                acp::ElicitationPropertySchema::Number(schema) => Field::Text(text_input(
                    schema.default.map(|default| default.to_string()),
                    false,
                    cx,
                )),
                acp::ElicitationPropertySchema::Integer(schema) => Field::Text(text_input(
                    schema.default.map(|default| default.to_string()),
                    false,
                    cx,
                )),
                acp::ElicitationPropertySchema::Boolean(schema) => {
                    Field::Boolean(schema.default.unwrap_or(false))
                }
                acp::ElicitationPropertySchema::Array(schema) => Field::MultiSelect(
                    schema
                        .default
                        .clone()
                        .unwrap_or_default()
                        .into_iter()
                        .collect(),
                ),
                _ => continue,
            };
            fields.insert(name.clone(), field);
        }
        Self {
            fields,
            errors: HashMap::default(),
        }
    }

    pub(super) fn set(&mut self, name: &str, field: Field) {
        self.fields.insert(name.to_string(), field);
        self.errors.remove(name);
    }

    /// Whether a required field is still empty.
    pub(super) fn lacks_required(&self, schema: &acp::ElicitationSchema, cx: &App) -> bool {
        schema
            .required
            .as_deref()
            .unwrap_or_default()
            .iter()
            .any(|name| match self.fields.get(name) {
                Some(Field::Text(input)) => input.read(cx).text().trim().is_empty(),
                Some(Field::SingleSelect(value)) => value.is_none(),
                Some(Field::MultiSelect(values)) => values.is_empty(),
                Some(Field::Boolean(_)) | None => false,
            })
    }

    pub(super) fn toggle(&mut self, name: &str, value: &str) {
        if let Some(Field::MultiSelect(selected)) = self.fields.get_mut(name) {
            if !selected.remove(value) {
                selected.insert(value.to_string());
            }
            self.errors.remove(name);
        }
    }

    pub(super) fn validate(
        &self,
        schema: &acp::ElicitationSchema,
        cx: &App,
    ) -> Result<BTreeMap<String, acp::ElicitationContentValue>, HashMap<String, SharedString>> {
        let values = self
            .fields
            .iter()
            .map(|(name, field)| {
                let value = match field {
                    Field::Text(input) => Value::Text(input.read(cx).text().to_string()),
                    Field::Boolean(value) => Value::Boolean(*value),
                    Field::SingleSelect(value) => Value::SingleSelect(value.clone()),
                    Field::MultiSelect(values) => Value::MultiSelect(values.clone()),
                };
                (name.clone(), value)
            })
            .collect();
        validate(schema, &values)
    }
}

/// A field's value when the form is submitted.
#[derive(Debug)]
pub(super) enum Value {
    Text(String),
    Boolean(bool),
    SingleSelect(Option<String>),
    MultiSelect(HashSet<String>),
}

/// Zed's checks, with every field's problem at once.
pub(super) fn validate(
    schema: &acp::ElicitationSchema,
    values: &HashMap<String, Value>,
) -> Result<BTreeMap<String, acp::ElicitationContentValue>, HashMap<String, SharedString>> {
    let required = schema.required.as_deref().unwrap_or_default();
    let mut content = BTreeMap::new();
    let mut errors = HashMap::default();
    for (name, property) in &schema.properties {
        let Some(value) = values.get(name) else {
            continue;
        };
        let is_required = required.contains(name);
        let title = property_title(name, property);
        let missing = || -> Result<Option<acp::ElicitationContentValue>, SharedString> {
            if is_required {
                Err(format!("{title} is required").into())
            } else {
                Ok(None)
            }
        };
        let field_content = match (property, value) {
            (acp::ElicitationPropertySchema::String(schema), Value::Text(value)) => {
                if value.is_empty() {
                    missing()
                } else {
                    validate_string(&title, schema, value)
                        .map(|()| Some(acp::ElicitationContentValue::String(value.clone())))
                }
            }
            (acp::ElicitationPropertySchema::String(schema), Value::SingleSelect(value)) => {
                match value {
                    Some(value) => {
                        if single_select_options(schema)
                            .iter()
                            .any(|option| &option.value == value)
                        {
                            validate_string(&title, schema, value)
                                .map(|()| Some(acp::ElicitationContentValue::String(value.clone())))
                        } else {
                            Err(format!("{title} must be one of the provided options").into())
                        }
                    }
                    None => missing(),
                }
            }
            (acp::ElicitationPropertySchema::Number(schema), Value::Text(value)) => {
                let value = value.trim();
                if value.is_empty() {
                    missing()
                } else {
                    validate_number(&title, schema, value)
                        .map(|number| Some(acp::ElicitationContentValue::Number(number)))
                }
            }
            (acp::ElicitationPropertySchema::Integer(schema), Value::Text(value)) => {
                let value = value.trim();
                if value.is_empty() {
                    missing()
                } else {
                    validate_integer(&title, schema, value)
                        .map(|integer| Some(acp::ElicitationContentValue::Integer(integer)))
                }
            }
            (acp::ElicitationPropertySchema::Boolean(schema), Value::Boolean(value)) => {
                if is_required || *value || schema.default.is_some() {
                    Ok(Some(acp::ElicitationContentValue::Boolean(*value)))
                } else {
                    Ok(None)
                }
            }
            (acp::ElicitationPropertySchema::Array(schema), Value::MultiSelect(selected)) => {
                let mut chosen: Vec<String> = multi_select_options(schema)
                    .into_iter()
                    .filter(|option| selected.contains(&option.value))
                    .map(|option| option.value)
                    .collect();
                chosen.sort();
                if chosen.is_empty() && !is_required {
                    Ok(None)
                } else if schema
                    .min_items
                    .is_some_and(|min_items| (chosen.len() as u64) < min_items)
                {
                    Err(format!("{title} needs more selections").into())
                } else if schema
                    .max_items
                    .is_some_and(|max_items| (chosen.len() as u64) > max_items)
                {
                    Err(format!("{title} has too many selections").into())
                } else {
                    Ok(Some(acp::ElicitationContentValue::StringArray(chosen)))
                }
            }
            _ => Ok(None),
        };
        match field_content {
            Ok(Some(value)) => {
                content.insert(name.clone(), value);
            }
            Ok(None) => {}
            Err(error) => {
                errors.insert(name.clone(), error);
            }
        }
    }
    if errors.is_empty() {
        Ok(content)
    } else {
        Err(errors)
    }
}

fn validate_number(
    title: &str,
    schema: &acp::NumberPropertySchema,
    value: &str,
) -> Result<f64, SharedString> {
    let number = value
        .parse::<f64>()
        .map_err(|_| SharedString::from(format!("{title} must be a number")))?;
    if !number.is_finite() {
        return Err(format!("{title} must be a finite number").into());
    }
    if let Some(minimum) = schema.minimum
        && number < minimum
    {
        return Err(format!("{title} must be at least {minimum}").into());
    }
    if let Some(maximum) = schema.maximum
        && number > maximum
    {
        return Err(format!("{title} must be at most {maximum}").into());
    }
    Ok(number)
}

fn validate_integer(
    title: &str,
    schema: &acp::IntegerPropertySchema,
    value: &str,
) -> Result<i64, SharedString> {
    let integer = value
        .parse::<i64>()
        .map_err(|_| SharedString::from(format!("{title} must be an integer")))?;
    if let Some(minimum) = schema.minimum
        && integer < minimum
    {
        return Err(format!("{title} must be at least {minimum}").into());
    }
    if let Some(maximum) = schema.maximum
        && integer > maximum
    {
        return Err(format!("{title} must be at most {maximum}").into());
    }
    Ok(integer)
}

/// Length, pattern and format. Zed checks the last two with a JSON Schema validator; this
/// checks them with the crates already at hand, so an agent's own check stays the last word.
fn validate_string(
    title: &str,
    schema: &acp::StringPropertySchema,
    value: &str,
) -> Result<(), SharedString> {
    let length = value.chars().count();
    if schema
        .min_length
        .is_some_and(|min_length| length < min_length as usize)
    {
        return Err(format!("{title} is too short").into());
    }
    if schema
        .max_length
        .is_some_and(|max_length| length > max_length as usize)
    {
        return Err(format!("{title} is too long").into());
    }
    let matches_pattern = match &schema.pattern {
        // JSON Schema's patterns are JavaScript's, and some of theirs (a lookahead) can't be
        // read here: the agent checks those itself.
        Some(pattern) => regex::Regex::new(pattern)
            .inspect_err(|error| log::warn!("not checking {title}'s pattern: {error}"))
            .map_or(true, |regex| regex.is_match(value)),
        None => true,
    };
    let format = schema.format.and_then(|format| {
        let (label, matches): (&str, bool) = match format {
            acp::StringFormat::Email => (
                "an email address",
                value.split_once('@').is_some_and(|(user, domain)| {
                    !user.is_empty()
                        && domain.contains('.')
                        && !domain.starts_with('.')
                        && !domain.ends_with('.')
                        && !value.contains(char::is_whitespace)
                }),
            ),
            acp::StringFormat::Uri => ("a URI", url::Url::parse(value).is_ok()),
            acp::StringFormat::Date => (
                "a date",
                chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok(),
            ),
            acp::StringFormat::DateTime => (
                "a date and time",
                chrono::DateTime::parse_from_rfc3339(value).is_ok(),
            ),
            _ => return None,
        };
        Some((label, matches))
    });
    match (schema.pattern.is_some(), matches_pattern, format) {
        (_, true, None) | (_, true, Some((_, true))) => Ok(()),
        (true, _, Some(_)) => {
            Err(format!("{title} does not match the requested constraints").into())
        }
        (true, false, None) => Err(format!("{title} does not match the requested pattern").into()),
        (false, _, Some((label, _))) => Err(format!("{title} must be {label}").into()),
        (false, false, None) => Ok(()),
    }
}

#[derive(Clone)]
pub(super) struct ChoiceOption {
    pub(super) value: String,
    pub(super) label: SharedString,
    pub(super) description: Option<SharedString>,
}

/// What a choice picks from.
pub(super) fn property_options(property: &acp::ElicitationPropertySchema) -> Vec<ChoiceOption> {
    match property {
        acp::ElicitationPropertySchema::String(schema) => single_select_options(schema),
        acp::ElicitationPropertySchema::Array(schema) => multi_select_options(schema),
        _ => Vec::new(),
    }
}

fn single_select_options(schema: &acp::StringPropertySchema) -> Vec<ChoiceOption> {
    if let Some(options) = &schema.one_of {
        return options.iter().map(enum_option).collect();
    }
    schema
        .enum_values
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|value| ChoiceOption {
            value: value.clone(),
            label: value.clone().into(),
            description: None,
        })
        .collect()
}

fn multi_select_options(schema: &acp::MultiSelectPropertySchema) -> Vec<ChoiceOption> {
    match &schema.items {
        acp::MultiSelectItems::String(items) => items
            .values
            .iter()
            .map(|value| ChoiceOption {
                value: value.clone(),
                label: value.clone().into(),
                description: None,
            })
            .collect(),
        acp::MultiSelectItems::Titled(items) => items.options.iter().map(enum_option).collect(),
        _ => Vec::new(),
    }
}

fn enum_option(option: &acp::EnumOption) -> ChoiceOption {
    ChoiceOption {
        value: option.value.clone(),
        label: option.title.clone().into(),
        description: option.description.clone().map(SharedString::from),
    }
}

pub(super) fn property_title(
    name: &str,
    property: &acp::ElicitationPropertySchema,
) -> SharedString {
    let title = match property {
        acp::ElicitationPropertySchema::String(schema) => schema.title.as_deref(),
        acp::ElicitationPropertySchema::Number(schema) => schema.title.as_deref(),
        acp::ElicitationPropertySchema::Integer(schema) => schema.title.as_deref(),
        acp::ElicitationPropertySchema::Boolean(schema) => schema.title.as_deref(),
        acp::ElicitationPropertySchema::Array(schema) => schema.title.as_deref(),
        _ => None,
    };
    SharedString::from(title.unwrap_or(name).to_string())
}

pub(super) fn property_description(
    property: &acp::ElicitationPropertySchema,
) -> Option<SharedString> {
    match property {
        acp::ElicitationPropertySchema::String(schema) => schema.description.clone(),
        acp::ElicitationPropertySchema::Number(schema) => schema.description.clone(),
        acp::ElicitationPropertySchema::Integer(schema) => schema.description.clone(),
        acp::ElicitationPropertySchema::Boolean(schema) => schema.description.clone(),
        acp::ElicitationPropertySchema::Array(schema) => schema.description.clone(),
        _ => None,
    }
    .map(SharedString::from)
}
