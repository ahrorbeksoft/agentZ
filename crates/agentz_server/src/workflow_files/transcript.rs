//! An agent's conversation as Claude Code writes it down, as the updates Claude Agent would send
//! for it over ACP: a line for each piece of a message, in the API's form.

use std::collections::HashSet;

use agent_client_protocol::v1::schema as acp;
use serde_json::{Value, json};

/// The most of a tool's output that's kept.
const OUTPUT: usize = 20_000;

/// How the harness introduces a task the script wrote, whose lines it indents.
const COMPUTED_TASK: &str = "The computed task text follows:\n";

#[derive(Default)]
pub(super) struct Transcript {
    was_prompted: bool,
    /// Calls that only hand in the result, which is told on its own.
    result_calls: HashSet<String>,
}

pub(super) enum Read {
    Prompt(String),
    Update(acp::SessionUpdate),
}

impl Transcript {
    pub(super) fn line(&mut self, line: &Value) -> Vec<Read> {
        // What Claude Code adds for the model, such as reminders.
        if line.get("isMeta").and_then(Value::as_bool) == Some(true) {
            return Vec::new();
        }
        let Some(message) = line.get("message") else {
            return Vec::new();
        };
        let content = message.get("content");
        match line.get("type").and_then(Value::as_str) {
            Some("user") => match content {
                Some(Value::String(text)) => self.prompt(text).into_iter().collect(),
                Some(Value::Array(blocks)) => blocks
                    .iter()
                    .filter_map(|block| match block.get("type")?.as_str()? {
                        "tool_result" => self.output(block),
                        "text" => self.prompt(block.get("text")?.as_str()?),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            },
            Some("assistant") => {
                let id = message.get("id").and_then(Value::as_str);
                let blocks = content.and_then(Value::as_array);
                blocks
                    .into_iter()
                    .flatten()
                    .filter_map(|block| self.block(block, id))
                    .map(Read::Update)
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// Only the first is what the agent was asked; later ones are Claude Code's own.
    fn prompt(&mut self, text: &str) -> Option<Read> {
        if std::mem::replace(&mut self.was_prompted, true) {
            return None;
        }
        let task = match text.split_once(COMPUTED_TASK) {
            Some((_, task)) => task
                .lines()
                .map(|line| line.strip_prefix("  ").unwrap_or(line))
                .collect::<Vec<_>>()
                .join("\n"),
            None => text.to_string(),
        };
        Some(Read::Prompt(task))
    }

    fn block(&mut self, block: &Value, message: Option<&str>) -> Option<acp::SessionUpdate> {
        let text = |key: &str| {
            let text = block.get(key)?.as_str()?;
            (!text.trim().is_empty()).then(|| text.to_string())
        };
        let chunk = |text: String| {
            acp::ContentChunk::new(text.into()).message_id(message.map(acp::MessageId::new))
        };
        match block.get("type")?.as_str()? {
            "text" => Some(acp::SessionUpdate::AgentMessageChunk(chunk(text("text")?))),
            "thinking" => Some(acp::SessionUpdate::AgentThoughtChunk(chunk(text(
                "thinking",
            )?))),
            "tool_use" => {
                let (id, name) = (text("id")?, text("name")?);
                if name == "StructuredOutput" {
                    self.result_calls.insert(id);
                    return None;
                }
                let input = block.get("input").cloned().unwrap_or(Value::Null);
                Some(acp::SessionUpdate::ToolCall(tool_call(id, &name, input)))
            }
            _ => None,
        }
    }

    fn output(&mut self, block: &Value) -> Option<Read> {
        let id = block.get("tool_use_id")?.as_str()?;
        if self.result_calls.remove(id) {
            return None;
        }
        let failed = block.get("is_error").and_then(Value::as_bool) == Some(true);
        let text = match block.get("content") {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Array(blocks)) => blocks
                .iter()
                .filter_map(|block| block.get("text")?.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            _ => String::new(),
        };
        let mut fields = acp::ToolCallUpdateFields::new().status(if failed {
            acp::ToolCallStatus::Failed
        } else {
            acp::ToolCallStatus::Completed
        });
        if !text.trim().is_empty() {
            fields = fields.content(vec![cut(text).into()]);
        }
        Some(Read::Update(acp::SessionUpdate::ToolCallUpdate(
            acp::ToolCallUpdate::new(acp::ToolCallId::new(id), fields),
        )))
    }
}

/// A call as Claude Agent titles it (`tool-calls/reporters`).
fn tool_call(id: String, name: &str, input: Value) -> acp::ToolCall {
    let field = |key: &str| input.get(key).and_then(Value::as_str).unwrap_or_default();
    let path = match field("file_path") {
        "" => field("notebook_path"),
        path => path,
    };
    let titled = |verb: &str, what: &str| match what {
        "" => verb.to_string(),
        what => format!("{verb} {what}"),
    };
    let (title, kind) = match name {
        "Bash" | "PowerShell" => (field("command").to_string(), acp::ToolKind::Execute),
        "Read" => (titled("Read", path), acp::ToolKind::Read),
        "Write" => (titled("Write", path), acp::ToolKind::Edit),
        "Edit" | "MultiEdit" | "NotebookEdit" => (titled("Edit", path), acp::ToolKind::Edit),
        "Grep" => (titled("grep", field("pattern")), acp::ToolKind::Search),
        "Glob" => (titled("Find", field("pattern")), acp::ToolKind::Search),
        "WebFetch" => (titled("Fetch", field("url")), acp::ToolKind::Fetch),
        "WebSearch" => (
            format!("Search \"{}\"", field("query")),
            acp::ToolKind::Fetch,
        ),
        _ => match name
            .strip_prefix("mcp__")
            .and_then(|name| name.split_once("__"))
        {
            Some((server, tool)) => (format!("{server}: {tool}"), acp::ToolKind::Other),
            None => (name.to_string(), acp::ToolKind::Other),
        },
    };
    let title = match title.is_empty() {
        true => name.to_string(),
        false => title,
    };
    let diff = match name {
        "Write" => Some(acp::Diff::new(path, field("content"))),
        "Edit" => Some(
            acp::Diff::new(path, field("new_string")).old_text(field("old_string").to_string()),
        ),
        _ => None,
    };
    let meta = json!({"claudeCode": {"toolName": name}});
    let mut call = acp::ToolCall::new(id, title)
        .kind(kind)
        .status(acp::ToolCallStatus::InProgress)
        .meta(meta.as_object().cloned());
    if !path.is_empty() {
        call = call.locations(vec![acp::ToolCallLocation::new(path)]);
    }
    if let Some(diff) = diff {
        call = call.content(vec![acp::ToolCallContent::Diff(diff)]);
    }
    call.raw_input(input)
}

fn cut(text: String) -> String {
    match text.char_indices().nth(OUTPUT) {
        Some((end, _)) => format!("{}\n…", &text[..end]),
        None => text,
    }
}

/// The agent's last words, for a result it gave some other way.
pub(super) fn words(text: String) -> acp::SessionUpdate {
    acp::SessionUpdate::AgentMessageChunk(
        acp::ContentChunk::new(text.into()).message_id(acp::MessageId::new("workflow-result")),
    )
}

/// A result given in fields, as words: what sums it up first, then the others, each under its
/// name.
pub(super) fn result_words(result: &Value) -> Option<String> {
    const SUMMARIES: [&str; 5] = ["summary", "answer", "report", "message", "result"];
    let Value::Object(fields) = result else {
        return (!result.is_null()).then(|| format!("```json\n{result:#}\n```"));
    };
    let summary = SUMMARIES
        .iter()
        .find(|key| fields.get(**key).is_some_and(Value::is_string));
    let mut parts: Vec<String> = summary
        .and_then(|key| fields.get(*key)?.as_str())
        .map(str::to_string)
        .into_iter()
        .collect();
    for (key, value) in fields {
        if Some(&key.as_str()) == summary {
            continue;
        }
        let name = in_words(key);
        parts.push(match value {
            Value::Null => continue,
            Value::Array(items) if items.is_empty() => format!("{name}: none"),
            Value::Array(items) => {
                let items: Vec<String> = items
                    .iter()
                    .map(|item| format!("- {}", line(item)))
                    .collect();
                format!("{name}:\n\n{}", items.join("\n"))
            }
            value => format!("{name}: {}", line(value)),
        });
    }
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// A value on a line: an item's fields one after another.
fn line(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(true) => "yes".to_string(),
        Value::Bool(false) => "no".to_string(),
        Value::Object(fields) => fields
            .iter()
            .filter(|(_, value)| !value.is_null())
            .map(|(key, value)| format!("{}: {}", in_words(key), line(value)))
            .collect::<Vec<_>>()
            .join(" · "),
        Value::Array(items) => items.iter().map(line).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}

/// "behavior_changes" as "Behavior changes".
fn in_words(key: &str) -> String {
    let words = key.replace(['_', '-'], " ");
    let mut characters = words.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
        None => words,
    }
}
