//! Sessions and turns: v2's session updates as v1's, the replay of a loading session, and v1's
//! answer to each prompt, given once v2's `idle` ends its turn.

use serde_json::{Map, Value, json};

use super::initialize::{v1_commands, v1_config_options};
use super::{
    ANSWERED_PROMPT, PROMPT_MESSAGE_ID_NOTIFICATION, PROMPT_TAKEN_NOTIFICATION, Prompt, Translator,
    error_line, response_line, string, text_of, update_line,
};

impl Translator {
    pub(super) fn end_replay(&mut self, session: Option<&str>) {
        if let Some(session) = session
            && let Some(index) = self.replaying.iter().position(|known| known == session)
        {
            self.replaying.remove(index);
        }
    }

    pub(super) fn session_update(&mut self, mut message: Map<String, Value>) -> Vec<String> {
        let Some(params) = message.get_mut("params").and_then(Value::as_object_mut) else {
            return vec![Value::Object(message).to_string()];
        };
        let session = string(params.get("sessionId")).unwrap_or_default();
        let meta = params.get("_meta").cloned();
        let Some(Value::Object(mut update)) = params.remove("update") else {
            return vec![Value::Object(message).to_string()];
        };
        let kind = string(update.get("sessionUpdate")).unwrap_or_default();
        let updates = match kind.as_str() {
            "user_message_chunk" | "agent_message_chunk" | "agent_thought_chunk" => {
                if kind == "user_message_chunk"
                    && let Some(lines) = self.take_echo(&session, &update)
                {
                    return lines;
                }
                if update.get("content").is_some_and(is_v1_content_block) {
                    vec![Value::Object(update)]
                } else {
                    Vec::new()
                }
            }
            "user_message" => {
                if let Some(lines) = self.take_echo(&session, &update) {
                    return lines;
                }
                message_chunks(&update, "user_message_chunk")
            }
            "agent_message" => message_chunks(&update, "agent_message_chunk"),
            "agent_thought" => message_chunks(&update, "agent_thought_chunk"),
            // The session's history is over: what follows is live. As it is, for the thread to
            // read, as v1 has no such marker.
            "replay_complete" => {
                self.end_replay(Some(&session));
                return vec![update_line(&session, Value::Object(update), meta)];
            }
            // As it is, for the thread to read: v1 has no state for a session.
            "state_update" => {
                self.name_background_tool_calls(&session, &mut update);
                let answers = if update.get("state").and_then(Value::as_str) == Some("idle") {
                    self.end_turn(&session, &update)
                } else {
                    Vec::new()
                };
                let mut lines = vec![update_line(&session, Value::Object(update), meta)];
                lines.extend(answers);
                return lines;
            }
            "tool_call_update" => vec![self.v1_tool_call_update(&session, update)],
            "tool_call_content_chunk" => self
                .tool_call_content_chunk(&session, &update)
                .into_iter()
                .collect(),
            "terminal_update" | "terminal_output_chunk" => {
                self.terminal_update(&session, &kind, &update)
            }
            "usage_update" => vec![self.v1_usage_update(&session, update)],
            // v1 has the same plans by id.
            "plan_update" | "plan_removed" => vec![Value::Object(update)],
            "available_commands_update" => {
                if let Some(Value::Array(commands)) = update.remove("availableCommands") {
                    update.insert("availableCommands".into(), v1_commands(commands).into());
                }
                vec![Value::Object(update)]
            }
            "config_option_update" => {
                if let Some(options) = update.get_mut("configOptions") {
                    v1_config_options(options);
                }
                vec![Value::Object(update)]
            }
            _ => vec![Value::Object(update)],
        };
        updates
            .into_iter()
            .map(|update| update_line(&session, update, meta.clone()))
            .collect()
    }

    /// What the agent's echo of a prompt comes to, as the thread shows its own prompts already:
    /// a whole `user_message`, or a `user_message_chunk` for each part of it, as Codex sends
    /// one. `None` for a user's message that isn't an echo.
    fn take_echo(&mut self, session: &str, update: &Map<String, Value>) -> Option<Vec<String>> {
        if self.replaying.iter().any(|replaying| replaying == session) {
            return None;
        }
        let message_id = string(update.get("messageId"));
        let is_rest = message_id.is_some()
            && self
                .prompts
                .iter()
                .any(|prompt| prompt.session == session && prompt.echo_message_id == message_id);
        if is_rest {
            return Some(Vec::new());
        }
        let index = self.echoed_prompt(session, update)?;
        self.prompts[index].echoed = true;
        self.prompts[index].echo_message_id = message_id.clone();
        let mut lines = self.take_prompt(index);
        if let Some(message_id) = message_id {
            lines.push(
                json!({
                    "jsonrpc": "2.0",
                    "method": PROMPT_MESSAGE_ID_NOTIFICATION,
                    "params": {"sessionId": session, "messageId": message_id},
                })
                .to_string(),
            );
        }
        Some(lines)
    }

    /// The prompt an echo is of: the oldest with its text not echoed yet, since an agent can
    /// take one in before another sent earlier, or the oldest where it words it anew. A chunk
    /// has only the text's start.
    fn echoed_prompt(&self, session: &str, update: &Map<String, Value>) -> Option<usize> {
        let text = match update.get("content") {
            Some(Value::Object(block)) => string(block.get("text")).unwrap_or_default(),
            content => text_of(content),
        };
        let waits = |prompt: &Prompt| prompt.session == session && !prompt.echoed;
        let position = |matches: &dyn Fn(&Prompt) -> bool| {
            self.prompts
                .iter()
                .position(|prompt| waits(prompt) && matches(prompt))
        };
        position(&|prompt| prompt.text == text)
            .or_else(|| position(&|prompt| !text.is_empty() && prompt.text.starts_with(&text)))
            .or_else(|| position(&|_| true))
    }

    /// Notes that the agent took in a prompt, by its `user_message` or its answer, whichever
    /// comes first. One sent into a running turn shows in the thread then.
    pub(super) fn take_prompt(&mut self, index: usize) -> Vec<String> {
        let prompt = &mut self.prompts[index];
        if prompt.taken {
            return Vec::new();
        }
        prompt.taken = true;
        let Some(steer) = prompt.steer else {
            return Vec::new();
        };
        vec![
            json!({
                "jsonrpc": "2.0",
                "method": PROMPT_TAKEN_NOTIFICATION,
                "params": {"sessionId": prompt.session, "prompt": steer},
            })
            .to_string(),
        ]
    }

    /// v1's answers to the session's prompts that the agent took in, at the end of its turn.
    fn end_turn(&mut self, session: &str, idle: &Map<String, Value>) -> Vec<String> {
        let (ended, going): (Vec<Prompt>, Vec<Prompt>) = std::mem::take(&mut self.prompts)
            .into_iter()
            .partition(|prompt| prompt.session == session && prompt.taken);
        self.prompts = going;
        let answer = turn_answer(idle);
        ended
            .into_iter()
            .map(|prompt| {
                // Its v2 answer may still be on its way.
                if let Some(request) = self.requests.get_mut(&prompt.id.to_string()) {
                    request.method = ANSWERED_PROMPT.to_string();
                }
                match &answer {
                    Ok(result) => response_line(&prompt.id, result.clone()),
                    Err(error) => error_line(&prompt.id, error.clone()),
                }
            })
            .collect()
    }
}

/// v1's chunks for a whole message, which v2 sends as it replays one (empty first, to clear
/// it). v1 can't clear a message, so an empty one has none.
fn message_chunks(update: &Map<String, Value>, kind: &str) -> Vec<Value> {
    let message_id = update.get("messageId").filter(|id| !id.is_null());
    let Some(Value::Array(content)) = update.get("content") else {
        return Vec::new();
    };
    content
        .iter()
        .filter(|block| is_v1_content_block(block))
        .map(|block| {
            let mut chunk = json!({"sessionUpdate": kind, "content": block});
            if let Some(id) = message_id {
                chunk["messageId"] = id.clone();
            }
            chunk
        })
        .collect()
}

pub(super) fn is_v1_content_block(block: &Value) -> bool {
    matches!(
        block.get("type").and_then(Value::as_str),
        Some("text" | "image" | "audio" | "resource_link" | "resource")
    )
}

/// v1's answer to a prompt, from the `idle` that ended its turn.
fn turn_answer(idle: &Map<String, Value>) -> Result<Value, Value> {
    let stop_reason = idle
        .get("stopReason")
        .and_then(Value::as_str)
        .unwrap_or("end_turn");
    if stop_reason == "error" {
        return Err(idle
            .get("error")
            .filter(|error| error.is_object())
            .cloned()
            .unwrap_or_else(|| json!({"code": -32603, "message": "Internal error"})));
    }
    let stop_reason = match stop_reason {
        "end_turn" | "max_tokens" | "max_turn_requests" | "refusal" | "cancelled" => stop_reason,
        _ => "end_turn",
    };
    let mut result = json!({"stopReason": stop_reason});
    if let Some(meta) = idle.get("_meta").filter(|meta| !meta.is_null()) {
        result["_meta"] = meta.clone();
    }
    Ok(result)
}
