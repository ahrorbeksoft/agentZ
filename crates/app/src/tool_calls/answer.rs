//! What a tool answered, in words (`design/small-and-wide`, topic 10 A): an object's fields as
//! lines, a list one item a line, and what isn't JSON as the text it is, Markdown drawn.

use std::rc::Rc;

use serde_json::{Map, Value};

use super::json_words::words_of_key;
use super::row_parts::counted;
use super::{json_in, text_in};

/// A part of what an opened call shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    /// Lines of a dim name and its value.
    Facts(Vec<Fact>),
    /// A list, one item a line.
    Items(Rc<Vec<Item>>),
    /// A search's results, one a line, each opening its page.
    Pages(Rc<Vec<Page>>),
    /// A short text, in the row's own font.
    Words(String),
    /// The call's text part of that index, as Markdown.
    Markdown(usize),
    /// The call's text part of that index, as printed.
    Printed(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    pub name: String,
    pub value: FactValue,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FactValue {
    Words(String),
    /// A command, a path or an id, in the code font.
    Code(String),
    /// A page, which a click opens in the browser.
    Link(String),
}

impl Fact {
    pub(super) fn words(name: &str, value: impl Into<String>) -> Self {
        Self {
            name: name.to_string(),
            value: FactValue::Words(value.into()),
        }
    }

    pub(super) fn code(name: &str, value: impl Into<String>) -> Self {
        Self {
            name: name.to_string(),
            value: FactValue::Code(value.into()),
        }
    }
}

/// An item of a list: its name, then its other short fields dimmer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub name: String,
    pub details: String,
}

/// A page a search found.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub title: String,
    pub url: String,
    pub site: String,
}

/// Keys whose values name what an item is, in the order they're tried.
const NAME_KEYS: [&str; 8] = [
    "title",
    "name",
    "label",
    "subject",
    "path",
    "email",
    "identifier",
    "key",
];
/// Keys that wrap an answer without saying what it is.
const WRAPPER_KEYS: [&str; 10] = [
    "result",
    "results",
    "data",
    "items",
    "nodes",
    "response",
    "answer",
    "structuredContent",
    "records",
    "output",
];
/// Fields that only say how a list was cut into pages.
const PAGING_KEYS: [&str; 16] = [
    "nextcursor",
    "cursor",
    "hasmore",
    "hasnextpage",
    "haspreviouspage",
    "pageinfo",
    "total",
    "totalcount",
    "count",
    "page",
    "pagesize",
    "perpage",
    "limit",
    "offset",
    "incompleteresults",
    "success",
];
/// The most fields an item shows after its name, and how long each may be.
const ITEM_FIELDS: usize = 6;
const ITEM_VALUE: usize = 80;
/// The longest value shown whole. A longer one is cut, so a file in an answer can't make a
/// line taller than the conversation.
const FACT_VALUE: usize = 4_000;

/// The blocks a call's text parts show, each in its words.
pub(super) fn blocks(texts: &[String]) -> Vec<Block> {
    let mut blocks = Vec::new();
    for (part, text) in texts.iter().enumerate() {
        match json_in(text) {
            Some(value) => blocks.extend(value_blocks(&value)),
            None => blocks.extend(text_block(part, text)),
        }
    }
    blocks
}

/// A text that isn't JSON: a sentence as words, Markdown drawn, and anything else, whose
/// lines mean something, as printed.
pub(super) fn text_block(part: usize, text: &str) -> Option<Block> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if is_markdown(trimmed) {
        return Some(Block::Markdown(part));
    }
    if !trimmed.contains('\n') && !trimmed.starts_with("```") {
        return Some(Block::Words(cut(trimmed, FACT_VALUE)));
    }
    Some(Block::Printed(part))
}

/// Whether a text is written in Markdown, by its headings, lists, links, tables and fences. A
/// text that's one fenced block is something printed.
pub(super) fn is_markdown(text: &str) -> bool {
    /// Enough of a long text to tell.
    const LINES: usize = 200;
    if text.starts_with("```") {
        return text.lines().skip(1).take(LINES).any(|line| line == "```")
            && !text.trim_end().ends_with("```");
    }
    let mut marks = 0;
    for line in text.lines().take(LINES) {
        let line = line.trim_start();
        let is_heading = line
            .trim_start_matches('#')
            .strip_prefix(' ')
            .is_some_and(|_| line.starts_with('#') && !line.starts_with("#######"));
        if is_heading || line.starts_with("```") || line.starts_with("|--") {
            return true;
        }
        if line.contains("](http") || line.contains("](/") || is_bold(line) {
            return true;
        }
        if line.starts_with("- ") || line.starts_with("* ") || is_numbered(line) {
            marks += 1;
        }
    }
    marks > 1
}

fn is_bold(line: &str) -> bool {
    line.split_once("**").is_some_and(|(_, rest)| {
        rest.split_once("**").is_some_and(|(bold, _)| {
            !bold.is_empty() && !bold.starts_with(' ') && !bold.ends_with(' ')
        })
    })
}

fn is_numbered(line: &str) -> bool {
    line.split_once(". ").is_some_and(|(number, rest)| {
        !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()) && !rest.is_empty()
    })
}

fn value_blocks(value: &Value) -> Vec<Block> {
    match unwrapped(value) {
        Value::Object(fields) => object_blocks(fields),
        Value::Array(items) => list_block(items).into_iter().collect(),
        Value::Null => Vec::new(),
        scalar => vec![Block::Words(scalar_words("", scalar))],
    }
}

/// The answer inside what only wraps it: `{"result": {…}}`, `{"issues": […]}`.
pub(super) fn unwrapped(value: &Value) -> &Value {
    let mut value = value;
    // An answer isn't wrapped deeper than this.
    for _ in 0..4 {
        let Value::Object(fields) = value else {
            break;
        };
        let mut present = fields
            .iter()
            .filter(|(key, value)| !value.is_null() && !is_paging(key));
        match (present.next(), present.next()) {
            (Some((_, inner @ (Value::Array(_) | Value::Object(_)))), None) => value = inner,
            _ => break,
        }
    }
    value
}

/// The list an answer is and the key it came under: `issues` of `{"issues": […], "total": 3}`.
pub(super) fn listed(value: &Value) -> Option<(Option<&str>, &[Value])> {
    match value {
        Value::Array(items) => Some((None, items)),
        Value::Object(fields) => {
            let mut lists = fields
                .iter()
                .filter(|(key, value)| !value.is_null() && !is_paging(key));
            let (Some((key, inner)), None) = (lists.next(), lists.next()) else {
                return None;
            };
            let (nested, items) = listed(inner)?;
            let own = (!WRAPPER_KEYS.contains(&key.as_str())).then_some(key.as_str());
            Some((nested.or(own), items))
        }
        _ => None,
    }
}

fn is_paging(key: &str) -> bool {
    let key: String = key
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    PAGING_KEYS.contains(&key.as_str())
}

fn list_block(items: &[Value]) -> Option<Block> {
    (!items.is_empty()).then(|| Block::Items(Rc::new(items.iter().map(item).collect())))
}

fn object_blocks(fields: &Map<String, Value>) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut facts = Vec::new();
    for (key, value) in fields {
        match value {
            Value::Array(items) if items.iter().any(|item| !is_scalar(item)) => {
                facts.push(Fact::words(
                    &words_of_key(key),
                    counted(items.len(), "item", "items"),
                ));
                blocks.push(Block::Facts(std::mem::take(&mut facts)));
                blocks.extend(list_block(items));
            }
            value => facts.extend(fact(key, value)),
        }
    }
    if !facts.is_empty() {
        blocks.push(Block::Facts(facts));
    }
    blocks
}

/// A field as a line; none for one with nothing in it.
fn fact(key: &str, value: &Value) -> Option<Fact> {
    let name = words_of_key(key);
    let value = match value {
        Value::Null => return None,
        Value::String(text) if text.trim().is_empty() => return None,
        Value::String(text) if is_link(text) => FactValue::Link(text.trim().to_string()),
        Value::String(text) if is_code(key, text) => FactValue::Code(cut(text.trim(), FACT_VALUE)),
        Value::Array(items) => {
            if items.is_empty() {
                return None;
            }
            let words: Vec<String> = items.iter().map(|item| scalar_words("", item)).collect();
            FactValue::Words(cut(&words.join(", "), FACT_VALUE))
        }
        Value::Object(fields) => {
            // Beside the name of what a field points at, its ids and colors say nothing.
            let told: Map<String, Value> = fields
                .iter()
                .filter(|(key, _)| {
                    !super::tool_words::words_of(key).last().is_some_and(|word| {
                        matches!(word.as_str(), "id" | "url" | "color" | "icon")
                    })
                })
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            let told = if told.is_empty() {
                fields.clone()
            } else {
                told
            };
            let item = item(&Value::Object(told));
            let words = match (item.name.is_empty(), item.details.is_empty()) {
                (false, false) => format!("{} · {}", item.name, item.details),
                (false, true) => item.name,
                (true, false) => item.details,
                (true, true) => return None,
            };
            FactValue::Words(words)
        }
        scalar => FactValue::Words(cut(&scalar_words(key, scalar), FACT_VALUE)),
    };
    Some(Fact { name, value })
}

/// A list's item on a line: what names it, else its first field, then its other short fields.
pub(super) fn item(value: &Value) -> Item {
    let Value::Object(fields) = value else {
        let details = match value {
            Value::Array(cells) => {
                let cells: Vec<String> = cells.iter().map(|cell| short_words("", cell)).collect();
                return Item {
                    name: cut(&cells.join(" · "), 2 * ITEM_VALUE),
                    details: String::new(),
                };
            }
            _ => String::new(),
        };
        return Item {
            name: cut(&scalar_words("", value), 2 * ITEM_VALUE),
            details,
        };
    };
    let named = NAME_KEYS
        .iter()
        .find(|key| text_in(fields.get(**key)).is_some())
        .copied()
        .or_else(|| {
            fields
                .iter()
                .find(|(_, value)| text_in(Some(value)).is_some())
                .or_else(|| {
                    fields
                        .iter()
                        .find(|(_, value)| is_scalar(value) && !value.is_null())
                })
                .map(|(key, _)| key.as_str())
        });
    let name = named
        .and_then(|key| fields.get(key).map(|value| scalar_words(key, value)))
        .map(|name| cut(&name, 2 * ITEM_VALUE))
        .unwrap_or_default();
    let details: Vec<String> = fields
        .iter()
        .filter(|(key, _)| Some(key.as_str()) != named)
        .filter_map(|(key, value)| {
            let words = short_words(key, value);
            (!words.is_empty()).then(|| format!("{} {words}", words_of_key(key).to_lowercase()))
        })
        .take(ITEM_FIELDS)
        .collect();
    Item {
        name,
        details: details.join(" · "),
    }
}

/// A value among others on a line: what's nested in it by its name.
fn short_words(key: &str, value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Object(fields) => NAME_KEYS
            .iter()
            .find_map(|key| text_in(fields.get(*key)))
            .map(|name| cut(&name, ITEM_VALUE))
            .unwrap_or_default(),
        Value::Array(items) => {
            let names: Vec<String> = items
                .iter()
                .map(|item| short_words("", item))
                .filter(|name| !name.is_empty())
                .collect();
            cut(&names.join(", "), ITEM_VALUE)
        }
        Value::String(text) if is_link(text) => cut(&without_scheme(text), ITEM_VALUE),
        scalar => cut(&scalar_words(key, scalar), ITEM_VALUE),
    }
}

fn is_scalar(value: &Value) -> bool {
    !matches!(value, Value::Array(_) | Value::Object(_))
}

pub(super) fn is_link(text: &str) -> bool {
    let text = text.trim();
    (text.starts_with("https://") || text.starts_with("http://"))
        && !text.contains(char::is_whitespace)
}

/// An address as it's read: without its scheme, `www.` and last slash.
pub fn without_scheme(url: &str) -> String {
    let url = url.trim();
    let bare = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let bare = bare.strip_prefix("www.").unwrap_or(bare);
    bare.strip_suffix('/').unwrap_or(bare).to_string()
}

/// Paths and commands are in the code font; words aren't.
fn is_code(key: &str, text: &str) -> bool {
    let key = key.to_ascii_lowercase();
    text.starts_with('/')
        || text.starts_with("~/")
        || ["path", "folder", "dir", "branch", "command", "sql", "sha"]
            .iter()
            .any(|word| key.ends_with(word))
}

pub(super) fn scalar_words(key: &str, value: &Value) -> String {
    match value {
        Value::String(text) => decimal_words(text)
            .filter(|_| counts(key))
            .unwrap_or_else(|| text.trim().to_string()),
        Value::Bool(true) => "yes".to_string(),
        Value::Bool(false) => "no".to_string(),
        Value::Null => "none".to_string(),
        Value::Number(number) if counts(key) => grouped(&number.to_string()),
        other => other.to_string(),
    }
}

/// Whether a key's number is an amount, whose thousands are set apart, and not an id, a year or
/// a time.
fn counts(key: &str) -> bool {
    let words = super::tool_words::words_of(key);
    // A number that nothing names could be an id.
    !words.is_empty()
        && !words.iter().any(|word| {
            matches!(
                word.as_str(),
                "id" | "number"
                    | "port"
                    | "year"
                    | "at"
                    | "time"
                    | "timestamp"
                    | "date"
                    | "version"
                    | "code"
                    | "ts"
                    | "pid"
                    | "line"
            )
        })
}

/// A decimal amount sent as text, as databases send sums ("96410.50").
fn decimal_words(text: &str) -> Option<String> {
    let text = text.trim();
    let (whole, cents) = text.trim_start_matches('-').split_once('.')?;
    let is_digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    (whole.len() > 3 && is_digits(whole) && is_digits(cents)).then(|| grouped(text))
}

/// "1284" as "1,284".
fn grouped(number: &str) -> String {
    let (sign, digits) = match number.strip_prefix('-') {
        Some(digits) => ("-", digits),
        None => ("", number),
    };
    let (whole, rest) = match digits.find(['.', 'e', 'E']) {
        Some(at) => digits.split_at(at),
        None => (digits, ""),
    };
    let mut words = String::new();
    for (place, digit) in whole.chars().enumerate() {
        if place > 0 && (whole.len() - place).is_multiple_of(3) {
            words.push(',');
        }
        words.push(digit);
    }
    format!("{sign}{words}{rest}")
}

pub(super) fn cut(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(value: Value) -> Vec<Block> {
        blocks(&[value.to_string()])
    }

    fn items(value: Value) -> Vec<(String, String)> {
        let blocks = read(value);
        let [Block::Items(items)] = blocks.as_slice() else {
            panic!("a list, not {blocks:?}");
        };
        items
            .iter()
            .map(|item| (item.name.clone(), item.details.clone()))
            .collect()
    }

    #[test]
    fn a_list_is_an_item_a_line() {
        let rows = json!([
            {"status": "paid", "count": 1284, "sum": "96410.50"},
            {"status": "pending", "count": 37, "sum": 2918.0},
        ]);
        let shown = [
            (
                "paid".to_string(),
                "count 1,284 · sum 96,410.50".to_string(),
            ),
            ("pending".to_string(), "count 37 · sum 2,918.0".to_string()),
        ];
        assert_eq!(items(rows.clone()), shown);
        // What only wraps the list, and how it's paged, isn't the answer.
        assert_eq!(
            items(json!({"rows": rows, "nextCursor": "abc", "total": 2})),
            shown
        );
    }

    #[test]
    fn an_object_is_its_fields() {
        let issue = json!({
            "id": "STO-142",
            "title": "Pay button does nothing in Safari",
            "state": {"id": "8f", "name": "Todo"},
            "labels": ["bug", "checkout"],
            "assignee": null,
            "watchers": [],
            "url": "https://linear.app/storefront/issue/STO-142",
        });
        let facts = vec![
            Fact::words("Id", "STO-142"),
            Fact::words("Title", "Pay button does nothing in Safari"),
            Fact::words("State", "Todo"),
            Fact::words("Labels", "bug, checkout"),
            Fact {
                name: "Url".into(),
                value: FactValue::Link("https://linear.app/storefront/issue/STO-142".into()),
            },
        ];
        assert_eq!(read(issue.clone()), [Block::Facts(facts.clone())]);
        assert_eq!(read(json!({"issue": issue})), [Block::Facts(facts)]);
    }

    #[test]
    fn a_list_among_fields_follows_its_name() {
        let blocks = read(json!({"plan": "pro", "seats": [{"name": "Ada", "role": "owner"}]}));
        assert_eq!(
            blocks,
            [
                Block::Facts(vec![
                    Fact::words("Plan", "pro"),
                    Fact::words("Seats", "1 item")
                ]),
                Block::Items(Rc::new(vec![Item {
                    name: "Ada".into(),
                    details: "role owner".into()
                }])),
            ]
        );
    }

    #[test]
    fn text_is_drawn_as_the_text_it_is() {
        let text = |text: &str| blocks(&[text.to_string()]);
        assert_eq!(
            text("Message sent."),
            [Block::Words("Message sent.".into())]
        );
        assert_eq!(
            text("## Confirm the payment\n\nCall `confirmPayment`."),
            [Block::Markdown(0)]
        );
        assert_eq!(text("1. First\n2. Second"), [Block::Markdown(0)]);
        assert_eq!(text("12:01 start\n12:02 ready"), [Block::Printed(0)]);
        assert_eq!(text("```\nnpm error\n```"), [Block::Printed(0)]);
        assert_eq!(text("  \n"), []);
    }

    #[test]
    fn ids_and_times_keep_their_digits() {
        assert_eq!(scalar_words("threadId", &json!(12345)), "12345");
        assert_eq!(scalar_words("created_at", &json!(1766400000)), "1766400000");
        assert_eq!(scalar_words("total", &json!(-1234567)), "-1,234,567");
        assert_eq!(scalar_words("version", &json!("1000.5")), "1000.5");
    }

    #[test]
    fn a_very_long_value_is_cut() {
        let blocks = read(json!({"body": "x".repeat(20_000)}));
        let [Block::Facts(facts)] = blocks.as_slice() else {
            panic!("facts");
        };
        let FactValue::Words(words) = &facts[0].value else {
            panic!("words");
        };
        assert_eq!(words.chars().count(), FACT_VALUE + 1);
    }
}
