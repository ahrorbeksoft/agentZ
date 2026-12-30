//! What one of agentZ's tools gave back, in words, when the tool has no view of its own (the
//! setup catalog's, and the answers its views leave out): each field a line with its name
//! dim and its value after it, lists one item a line by their names, so an opened row never
//! shows a tool's raw JSON.

use serde_json::{Map, Value};
use ui::utils::capitalize;

use super::row_parts::{OwnPart, Span};

/// The most items of a list shown, the rest counted.
const MAX_ITEMS: usize = 20;

/// The longest value shown on a line before it's cut.
const MAX_VALUE: usize = 160;

/// Keys whose values name what an item is, in the order they're tried.
const NAME_KEYS: [&str; 9] = [
    "name", "title", "label", "path", "text", "id", "threadId", "key", "email",
];

/// Whether a key holds one of agentZ's ids, which are for agents to pass on and say nothing to
/// the user beside a name.
fn is_id(key: &str) -> bool {
    key == "id" || key.ends_with("Id")
}

/// `output` as lines of words.
pub fn parts(output: &Value) -> Vec<OwnPart> {
    match output {
        Value::Object(fields) => object_parts(fields, ""),
        Value::Array(items) => list_parts(items),
        Value::Null => Vec::new(),
        Value::String(text) if text.contains('\n') => vec![OwnPart::Printed(text.clone())],
        scalar => vec![OwnPart::Line(vec![Span::plain(scalar_words(scalar))])],
    }
}

fn object_parts(fields: &Map<String, Value>, prefix: &str) -> Vec<OwnPart> {
    let mut parts = Vec::new();
    let has_more = fields.keys().any(|key| !is_id(key));
    for (key, value) in fields {
        if is_id(key) && has_more {
            continue;
        }
        let label = format!("{prefix}{}", words_of_key(key));
        match value {
            Value::Null => {}
            Value::String(text) if text.contains('\n') => {
                parts.push(OwnPart::Line(vec![Span::dim(label)]));
                parts.push(OwnPart::Printed(text.clone()));
            }
            Value::Array(items) if items.iter().all(is_scalar) => {
                if items.is_empty() {
                    parts.push(OwnPart::Line(vec![Span::dim(label), Span::plain("none")]));
                } else {
                    let shown: Vec<String> = items.iter().map(scalar_words).collect();
                    parts.push(OwnPart::Line(vec![
                        Span::dim(label),
                        Span::code(cut(&shown.join(", "))),
                    ]));
                }
            }
            Value::Array(items) => {
                parts.push(OwnPart::Line(vec![
                    Span::dim(label),
                    Span::plain(counted(items.len())),
                ]));
                parts.extend(list_parts(items));
            }
            // One level in, so a nested answer reads as "Account › Email: …".
            Value::Object(inner) if prefix.is_empty() => {
                parts.extend(object_parts(inner, &format!("{label} › ")));
            }
            Value::Object(inner) => {
                parts.push(OwnPart::Line(vec![
                    Span::dim(label),
                    Span::code(cut(&Value::Object(inner.clone()).to_string())),
                ]));
            }
            scalar => parts.push(OwnPart::Line(vec![
                Span::dim(label),
                value_span(key, scalar),
            ])),
        }
    }
    parts
}

/// A list, an item a line: its name brighter, then its other short fields dim.
fn list_parts(items: &[Value]) -> Vec<OwnPart> {
    let mut parts: Vec<OwnPart> = items
        .iter()
        .take(MAX_ITEMS)
        .map(|item| match item {
            Value::Object(fields) => OwnPart::Line(item_spans(fields)),
            other => OwnPart::Line(vec![Span::plain(cut(&scalar_words(other)))]),
        })
        .collect();
    if items.len() > MAX_ITEMS {
        parts.push(OwnPart::Line(vec![Span::dim(format!(
            "{} more",
            items.len() - MAX_ITEMS
        ))]));
    }
    parts
}

fn item_spans(fields: &Map<String, Value>) -> Vec<Span> {
    let name_key = NAME_KEYS
        .iter()
        .find(|key| fields.get(**key).is_some_and(is_scalar_text));
    let mut spans = Vec::new();
    if let Some(key) = name_key {
        spans.push(Span::bright(cut(&scalar_words(&fields[*key]))));
    }
    let details: Vec<String> = fields
        .iter()
        .filter(|(key, value)| Some(&key.as_str()) != name_key && is_scalar(value))
        .filter(|(key, _)| name_key.is_none_or(|name_key| is_id(name_key)) || !is_id(key))
        .filter(|(_, value)| !value.is_null())
        .take(4)
        .map(|(key, value)| {
            format!(
                "{} {}",
                words_of_key(key).to_lowercase(),
                scalar_words(value)
            )
        })
        .collect();
    if !details.is_empty() {
        spans.push(Span::dim(cut(&details.join(" · "))));
    }
    if spans.is_empty() {
        spans.push(Span::dim(cut(&Value::Object(fields.clone()).to_string())));
    }
    spans
}

/// A value's span: paths, ids and commands in the code font, words as they are.
fn value_span(key: &str, value: &Value) -> Span {
    let text = cut(&scalar_words(value));
    let lowered = key.to_ascii_lowercase();
    let is_code = matches!(value, Value::String(_))
        && (text.starts_with('/')
            || text.starts_with("~/")
            || ["path", "folder", "dir", "branch", "command", "url", "ref"]
                .iter()
                .any(|word| lowered.ends_with(word)));
    if is_code {
        Span::code(text)
    } else {
        Span::plain(text)
    }
}

fn is_scalar(value: &Value) -> bool {
    !matches!(value, Value::Array(_) | Value::Object(_))
}

fn is_scalar_text(value: &Value) -> bool {
    matches!(value, Value::String(text) if !text.is_empty()) || value.is_number()
}

fn scalar_words(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(true) => "yes".to_string(),
        Value::Bool(false) => "no".to_string(),
        Value::Null => "none".to_string(),
        other => other.to_string(),
    }
}

fn counted(count: usize) -> String {
    match count {
        0 => "none".to_string(),
        1 => "1 item".to_string(),
        count => format!("{count} items"),
    }
}

fn cut(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();
    if line.chars().count() <= MAX_VALUE && line.len() == text.len() {
        return text.to_string();
    }
    let mut cut: String = line.chars().take(MAX_VALUE).collect();
    cut.push('…');
    cut
}

/// A JSON key as words: `alreadyAdded` and `already_added` as "Already added".
pub(super) fn words_of_key(key: &str) -> String {
    let mut words = String::new();
    let mut previous_lower = false;
    for character in key.chars() {
        if character == '_' || character == '-' {
            words.push(' ');
            previous_lower = false;
            continue;
        }
        if character.is_uppercase() && previous_lower {
            words.push(' ');
        }
        previous_lower = character.is_lowercase() || character.is_ascii_digit();
        words.extend(character.to_lowercase());
    }
    capitalize(words.trim())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn text(parts: &[OwnPart]) -> Vec<String> {
        parts
            .iter()
            .map(|part| match part {
                OwnPart::Line(spans) => spans
                    .iter()
                    .map(|span| span.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" | "),
                OwnPart::Printed(text) => format!("printed: {text}"),
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn an_answer_reads_as_its_fields_in_words() {
        let output = json!({
            "removed": true,
            "workspacePath": "/tmp/demo-agentz-1",
            "account": {"email": "someone@example.com", "plan": "max"},
            "skills": ["review", "ship"],
            "machines": [
                {"name": "devbox1", "connected": true, "version": "0.6.7"},
                {"name": "proton", "connected": false}
            ],
            "note": null,
        });
        assert_eq!(
            text(&parts(&output)),
            // In the tool's own order.
            [
                "Removed | yes",
                "Workspace path | /tmp/demo-agentz-1",
                "Account › Email | someone@example.com",
                "Account › Plan | max",
                "Skills | review, ship",
                "Machines | 2 items",
                "devbox1 | connected yes · version 0.6.7",
                "proton | connected no",
            ]
        );
    }

    /// Its ids are for the agent to pass on.
    #[test]
    fn ids_are_left_out_beside_a_name() {
        let output = json!({"threadId": 8, "messages": [
            {"id": 3, "threadId": 8, "text": "Then the tests", "waiting": true}
        ]});
        assert_eq!(
            text(&parts(&output)),
            ["Messages | 1 item", "Then the tests | waiting yes"]
        );
        assert_eq!(text(&parts(&json!({"threadId": 8}))), ["Thread id | 8"]);
    }

    #[test]
    fn long_lists_and_values_are_cut() {
        let items: Vec<Value> = (0..25).map(|index| json!({"id": index})).collect();
        let shown = parts(&Value::Array(items));
        assert_eq!(shown.len(), MAX_ITEMS + 1);
        assert_eq!(text(&shown).last().map(String::as_str), Some("5 more"));
        let long = "x".repeat(400);
        let [OwnPart::Line(spans)] = &parts(&json!({"value": long}))[..] else {
            panic!("one line");
        };
        assert_eq!(spans[1].text.chars().count(), MAX_VALUE + 1);
    }

    #[test]
    fn keys_read_as_words() {
        assert_eq!(words_of_key("alreadyAdded"), "Already added");
        assert_eq!(words_of_key("last_activity_at"), "Last activity at");
        assert_eq!(words_of_key("id"), "Id");
    }
}
