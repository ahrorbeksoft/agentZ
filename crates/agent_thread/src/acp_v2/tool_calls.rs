//! Tool calls and terminals: v2's patches of a tool call and its terminal's output as v1's
//! updates, and cancelling those the agent lets the client cancel.

use base64::Engine as _;
use serde_json::{Map, Value, json};

use super::patches::v1_diffs;
use super::turns::is_v1_content_block;
use super::{
    CANCEL_TOOL_CALL, CANCELABLE_META, TERMINAL_OUTPUT_KEPT, TERMINALS_KEPT, TOOL_CALLS_KEPT,
    TOOL_KINDS, TerminalOutput, ToolCallContent, Translator, string,
};

impl Translator {
    pub(super) fn v1_tool_call_update(
        &mut self,
        session: &str,
        mut update: Map<String, Value>,
    ) -> Value {
        let id = string(update.get("toolCallId")).unwrap_or_default();
        let content = update.remove("content");
        if let Some(capabilities) = update.remove("capabilities") {
            let key = (session.to_string(), id.clone());
            self.cancelable_tool_calls.retain(|known| *known != key);
            if capabilities
                .get("cancel")
                .is_some_and(|cancel| !cancel.is_null())
            {
                self.cancelable_tool_calls.push_back(key);
                while self.cancelable_tool_calls.len() > TOOL_CALLS_KEPT {
                    self.cancelable_tool_calls.pop_front();
                }
            }
        }
        let mut fields = v1_tool_call_fields(update);
        match content {
            Some(Value::Array(content)) => {
                let content = self.remember_content(session, &id, content);
                fields.insert("content".into(), content);
            }
            Some(Value::Null) => {
                let content = self.remember_content(session, &id, Vec::new());
                fields.insert("content".into(), content);
            }
            _ => {}
        }
        self.mark_cancelable(session, &id, &mut fields);
        fields.insert("sessionUpdate".into(), "tool_call_update".into());
        Value::Object(fields)
    }

    /// Says in the tool call's `_meta` whether the client can cancel it, by itself or by its
    /// terminal ([`CANCELABLE_META`]).
    fn mark_cancelable(&self, session: &str, id: &str, fields: &mut Map<String, Value>) {
        let cancelable = self.cancel_request(session, id).is_some();
        let meta = fields.entry("_meta").or_insert_with(|| json!({}));
        if let Some(meta) = meta.as_object_mut() {
            meta.insert(CANCELABLE_META.into(), cancelable.into());
        }
    }

    /// How the agent cancels the tool call, if it lets the client: `tool_call/cancel` itself,
    /// or `terminal/cancel` for its terminal.
    pub(super) fn cancel_request(&self, session: &str, id: &str) -> Option<(&'static str, Value)> {
        if self
            .cancelable_tool_calls
            .iter()
            .any(|(known_session, known_id)| known_session == session && known_id == id)
        {
            return Some((
                CANCEL_TOOL_CALL,
                json!({"sessionId": session, "toolCallId": id}),
            ));
        }
        let call = self
            .tool_calls
            .iter()
            .find(|call| call.session == session && call.id == id)?;
        call.content.iter().find_map(|item| {
            let terminal = item
                .get("terminalId")
                .and_then(Value::as_str)
                .filter(|terminal| {
                    self.cancelable_terminals
                        .iter()
                        .any(|known| known == terminal)
                })?;
            Some((
                "terminal/cancel",
                json!({"sessionId": session, "terminalId": terminal}),
            ))
        })
    }

    pub(super) fn tool_call_content_chunk(
        &mut self,
        session: &str,
        chunk: &Map<String, Value>,
    ) -> Option<Value> {
        let id = string(chunk.get("toolCallId"))?;
        let item = chunk.get("content")?.clone();
        let mut content = self
            .tool_calls
            .iter()
            .find(|call| call.session == session && call.id == id)
            .map(|call| call.content.clone())
            .unwrap_or_default();
        content.push(item);
        let content = self.remember_content(session, &id, content);
        Some(json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "content": content}))
    }

    /// Keeps the tool call's content, and gives it as v1 has it.
    pub(super) fn remember_content(
        &mut self,
        session: &str,
        id: &str,
        content: Vec<Value>,
    ) -> Value {
        self.tool_calls
            .retain(|call| !(call.session == session && call.id == id));
        let v1_content = self.v1_content(&content);
        self.tool_calls.push_back(ToolCallContent {
            session: session.to_string(),
            id: id.to_string(),
            content,
        });
        // One the agent lets the client cancel, a dev server say, is found by its content for as
        // long as it runs: the agent takes that back once it ends.
        while self.tool_calls.len() > TOOL_CALLS_KEPT
            && let Some(oldest) = self
                .tool_calls
                .iter()
                .position(|call| self.cancel_request(&call.session, &call.id).is_none())
        {
            self.tool_calls.remove(oldest);
        }
        v1_content
    }

    fn v1_content(&self, content: &[Value]) -> Value {
        Value::Array(
            content
                .iter()
                .flat_map(|item| self.v1_content_item(item))
                .collect(),
        )
    }

    fn v1_content_item(&self, item: &Value) -> Vec<Value> {
        match item.get("type").and_then(Value::as_str) {
            Some("content") => item
                .get("content")
                .filter(|block| is_v1_content_block(block))
                .map(|_| item.clone())
                .into_iter()
                .collect(),
            Some("diff") if item.get("changes").is_some() => v1_diffs(item),
            Some("diff") => vec![item.clone()],
            // v2's terminals are the agent's own, shown by their output: v1's are the client's.
            Some("terminal") => {
                let id = item.get("terminalId").and_then(Value::as_str);
                self.terminals
                    .iter()
                    .find(|terminal| Some(terminal.id.as_str()) == id)
                    .filter(|terminal| !terminal.text.trim().is_empty())
                    .map(|terminal| {
                        json!({"type": "content", "content": {
                            "type": "text",
                            "text": format!("```console\n{}\n```", terminal.text.trim_end()),
                        }})
                    })
                    .into_iter()
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// Keeps a terminal's output, and gives the updates of the session's tool calls that
    /// show it.
    /// v2 lists a command left running by its terminal, which the thread knows by the tool
    /// call that shows it: each such item gets that tool call's id as `toolCallId`.
    pub(super) fn name_background_tool_calls(
        &self,
        session: &str,
        update: &mut Map<String, Value>,
    ) {
        let Some(Value::Array(items)) = update.get_mut("background") else {
            return;
        };
        for item in items.iter_mut().filter_map(Value::as_object_mut) {
            if item.get("type").and_then(Value::as_str) != Some("terminal")
                || item.contains_key("toolCallId")
            {
                continue;
            }
            let Some(terminal) = string(item.get("terminalId")) else {
                continue;
            };
            let call = self.tool_calls.iter().rev().find(|call| {
                call.session == session
                    && call.content.iter().any(|content| {
                        content.get("type").and_then(Value::as_str) == Some("terminal")
                            && content.get("terminalId").and_then(Value::as_str) == Some(&terminal)
                    })
            });
            if let Some(call) = call {
                item.insert("toolCallId".into(), call.id.clone().into());
            }
        }
    }

    pub(super) fn terminal_update(
        &mut self,
        session: &str,
        kind: &str,
        update: &Map<String, Value>,
    ) -> Vec<Value> {
        let Some(id) = string(update.get("terminalId")) else {
            return Vec::new();
        };
        let mut terminal = match self.terminals.iter().position(|terminal| terminal.id == id) {
            Some(index) => self.terminals.remove(index),
            None => None,
        }
        .unwrap_or_else(|| TerminalOutput {
            id: id.clone(),
            text: String::new(),
        });
        if let Some(capabilities) = update.get("capabilities") {
            self.cancelable_terminals.retain(|known| *known != id);
            if capabilities
                .get("cancel")
                .is_some_and(|cancel| !cancel.is_null())
            {
                self.cancelable_terminals.push_back(id.clone());
                while self.cancelable_terminals.len() > TERMINALS_KEPT {
                    self.cancelable_terminals.pop_front();
                }
            }
        }
        let appends = kind == "terminal_output_chunk";
        let data = if appends {
            update.get("data")
        } else {
            update.get("output").and_then(|output| output.get("data"))
        };
        if let Some(text) = data.and_then(Value::as_str).and_then(decode_output) {
            if appends {
                terminal.text.push_str(&text);
            } else {
                terminal.text = text;
            }
            // A terminal's lines end in CRLF, which shows as text in a tool call. Normalized
            // over the whole output, as a chunk can end between the two, as Zed does.
            if terminal.text.contains("\r\n") {
                terminal.text = terminal.text.replace("\r\n", "\n");
            }
            keep_end(&mut terminal.text, TERMINAL_OUTPUT_KEPT);
        }
        self.terminals.push_back(terminal);
        while self.terminals.len() > TERMINALS_KEPT
            && let Some(oldest) = self
                .terminals
                .iter()
                .position(|terminal| !self.cancelable_terminals.contains(&terminal.id))
        {
            self.terminals.remove(oldest);
        }
        self.tool_calls
            .iter()
            .filter(|call| {
                call.session == session
                    && call.content.iter().any(|item| {
                        item.get("type").and_then(Value::as_str) == Some("terminal")
                            && item.get("terminalId").and_then(Value::as_str) == Some(&id)
                    })
            })
            .map(|call| {
                let mut fields = Map::new();
                fields.insert("toolCallId".into(), call.id.clone().into());
                fields.insert("content".into(), self.v1_content(&call.content));
                self.mark_cancelable(session, &call.id, &mut fields);
                fields.insert("sessionUpdate".into(), "tool_call_update".into());
                Value::Object(fields)
            })
            .collect()
    }
}

/// v1's fields for v2's patch of a tool call. v2's `null` clears a field, which v1 can do only
/// for its lists; v2's statuses and kinds that v1 lacks become the nearest it has. v2's tool
/// name goes where Claude Agent sends it on v1, which the thread reads.
pub(super) fn v1_tool_call_fields(fields: Map<String, Value>) -> Map<String, Value> {
    let mut fields: Map<String, Value> = fields
        .into_iter()
        .filter_map(|(key, value)| {
            let value = match (key.as_str(), value) {
                ("sessionUpdate", _) => return None,
                ("locations", Value::Null) => json!([]),
                (_, Value::Null) => return None,
                ("status", Value::String(status)) => match status.as_str() {
                    "pending" | "in_progress" | "completed" | "failed" => Value::String(status),
                    "cancelled" => "failed".into(),
                    _ => return None,
                },
                ("kind", Value::String(kind)) if !TOOL_KINDS.contains(&kind.as_str()) => {
                    "other".into()
                }
                (_, value) => value,
            };
            Some((key, value))
        })
        .collect();
    if let Some(name) = fields.remove("name") {
        let claude = fields
            .entry("_meta")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .map(|meta| meta.entry("claudeCode").or_insert_with(|| json!({})));
        if let Some(claude) = claude.and_then(Value::as_object_mut) {
            claude.entry("toolName").or_insert(name);
        }
    }
    fields
}

fn decode_output(data: &str) -> Option<String> {
    base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

fn keep_end(text: &mut String, limit: usize) {
    if text.len() <= limit {
        return;
    }
    let mut start = text.len() - limit;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text.drain(..start);
}
