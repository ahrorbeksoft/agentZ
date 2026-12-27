//! ACP v2 under the SDK's v1 connection. agentZ asks every agent for v2 in `initialize` and
//! speaks v1 with the SDK: with an agent that answers v2, each message is rewritten between
//! the two as it passes the wire, both ways. One that answers v1 goes on unchanged.
//!
//! v2 ends a turn with an `idle` `state_update`, while the prompt's answer only says the prompt
//! was taken in. So the SDK gets v1's answer to each prompt at that `idle`, and the states go
//! on to the thread as the agent sent them, for it to read before the typed updates.

mod initialize;
mod patches;
mod requests;
mod tool_calls;
mod turns;
mod usage;

use std::collections::{HashMap, VecDeque};

use agent_client_protocol::ErrorCode;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use initialize::{ask_for_v2, v1_commands, v1_config_options};

/// Marks a prompt sent into a running turn, by the thread's number for it. It's taken out of the
/// prompt, and [`PROMPT_TAKEN_NOTIFICATION`] reports when the agent takes the prompt in.
pub(crate) const STEERED_PROMPT_META: &str = "agentz/steered";

/// A notification no agent sends: the agent took in a prompt marked [`STEERED_PROMPT_META`]
/// (v2's `user_message` for it), in the session given. `prompt` is its number, as the agent can
/// keep one, such as a slash command, for the turn's end and take the next; none on v1, where
/// it's the oldest.
pub(crate) const PROMPT_TAKEN_NOTIFICATION: &str = "_agentz/prompt_taken";

/// A notification no agent sends: the agent assigned `messageId` to a prompt the thread
/// already showed locally (v2's echoed `user_message`), so rewind cursors can anchor to it.
pub(crate) const PROMPT_MESSAGE_ID_NOTIFICATION: &str = "_agentz/prompt_message_id";

/// A notification no agent sends: the agent couldn't resume the session given, which it may
/// have active still. It goes ahead of the error, which reaches the thread after what the
/// agent sends next.
pub(crate) const RESUME_FAILED_NOTIFICATION: &str = "_agentz/resume_failed";

/// The error by which an agent refuses the protocol version asked for.
pub(crate) const UNSUPPORTED_VERSION: i32 = -32022;

/// Marks the error the SDK gets in place of a v2 `initialize` reply that couldn't be read, so
/// the agent is started again on v1 (Zed's `InvalidInitializeResponse`).
pub(crate) const INVALID_V2_INITIALIZE: &str = "agentzInvalidV2Initialize";

/// How many tool calls' content is kept, which v2's content chunks and terminal output add to.
const TOOL_CALLS_KEPT: usize = 64;
/// How many terminals' output is kept, and how much of each, from its end.
const TERMINALS_KEPT: usize = 32;
const TERMINAL_OUTPUT_KEPT: usize = 64 * 1024;

/// Marks a tool call in v1's `_meta` that the agent lets the client cancel, by itself or by its
/// terminal; [`CANCEL_TOOL_CALL`] cancels it.
pub(crate) const CANCELABLE_META: &str = "agentz/cancelable";

/// v2's request to cancel a tool call, which the thread sends for one marked
/// [`CANCELABLE_META`]. One that's cancelable by its terminal goes as `terminal/cancel`.
pub(crate) const CANCEL_TOOL_CALL: &str = "tool_call/cancel";

/// What a request's answer is, once v1's answer to its prompt was given at the turn's end.
const ANSWERED_PROMPT: &str = "agentz/answered";

const TOOL_KINDS: [&str; 10] = [
    "read",
    "edit",
    "delete",
    "move",
    "search",
    "execute",
    "think",
    "fetch",
    "switch_mode",
    "other",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Version {
    /// `initialize` asked for v2 and wasn't answered yet.
    #[default]
    Asking,
    V1,
    V2,
}

/// What's in flight between the SDK and an agent that may speak v2.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Translator {
    version: Version,
    /// Requests sent to the agent, by id (as JSON text), for their answers.
    requests: HashMap<String, SentRequest>,
    /// Prompts whose v1 answer is still to come, oldest first.
    prompts: Vec<Prompt>,
    /// Sessions whose history replays.
    replaying: Vec<String>,
    /// The latest tool calls' content as the agent gave it, oldest first.
    tool_calls: VecDeque<ToolCallContent>,
    /// The latest terminals' output, oldest first.
    terminals: VecDeque<TerminalOutput>,
    /// Counts the tool calls made up for permission requests that have none.
    next_tool_call: u64,
    /// The tool calls the agent lets the client cancel (`tool_call/cancel`), by session and id,
    /// oldest first.
    cancelable_tool_calls: VecDeque<(String, String)>,
    /// The terminals the agent lets the client cancel (`terminal/cancel`), oldest first.
    cancelable_terminals: VecDeque<String>,
    /// Each session's context counts, which v2's `usage_update` patches.
    usage: HashMap<String, usage::ContextCounts>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SentRequest {
    /// v1's method.
    method: String,
    session: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Prompt {
    id: Value,
    session: String,
    /// The agent took it in: its turn's end answers it.
    taken: bool,
    /// The thread's number for one sent into a running turn.
    #[serde(default)]
    steer: Option<u64>,
    /// Its `user_message` came, which the thread doesn't show again.
    #[serde(default)]
    echoed: bool,
    /// Its text as sent, by which its `user_message` is told from another prompt's.
    #[serde(default)]
    text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ToolCallContent {
    session: String,
    id: String,
    content: Vec<Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TerminalOutput {
    id: String,
    text: String,
}

/// Where the lines for a line the SDK wrote go.
#[derive(Default)]
pub(crate) struct Translated {
    pub(crate) to_agent: Vec<String>,
    /// Answers the agent can't give, as if it gave them.
    pub(crate) to_sdk: Vec<String>,
}

impl Translated {
    fn to_agent(line: String) -> Self {
        Self {
            to_agent: vec![line],
            to_sdk: Vec::new(),
        }
    }
}

impl Translator {
    /// Asks the agent for v2.
    pub(crate) fn asking() -> Self {
        Self::default()
    }

    /// Speaks v1 only, to an agent that refused v2.
    pub(crate) fn v1() -> Self {
        Self {
            version: Version::V1,
            ..Self::default()
        }
    }

    pub(crate) fn is_v2(&self) -> bool {
        self.version == Version::V2
    }

    /// The lines for the agent for one the SDK wrote.
    pub(crate) fn outgoing(&mut self, line: String) -> Translated {
        if self.version == Version::V1 {
            return Translated::to_agent(line);
        }
        let Ok(Value::Object(mut message)) = serde_json::from_str::<Value>(&line) else {
            return Translated::to_agent(line);
        };
        let Some(method) = message
            .get("method")
            .and_then(Value::as_str)
            .map(str::to_string)
        else {
            return Translated::to_agent(line);
        };
        let id = message.get("id").cloned();
        let params = message.entry("params").or_insert_with(|| json!({}));
        let session = string(params.get("sessionId"));
        let v2_method = if self.version == Version::Asking {
            if method != "initialize" {
                return Translated::to_agent(line);
            }
            if let Some(params) = params.as_object_mut() {
                ask_for_v2(params);
            }
            method.clone()
        } else {
            match self.v2_request(&method, id.as_ref(), session.as_deref(), params) {
                Ok(v2_method) => v2_method,
                Err(answer) => {
                    return Translated {
                        to_agent: Vec::new(),
                        to_sdk: answer.into_iter().collect(),
                    };
                }
            }
        };
        if let Some(id) = &id {
            self.requests
                .insert(id.to_string(), SentRequest { method, session });
        }
        message.insert("method".into(), v2_method.into());
        Translated::to_agent(Value::Object(message).to_string())
    }

    /// The lines for the SDK for one the agent wrote.
    pub(crate) fn incoming(&mut self, line: String) -> Vec<String> {
        if self.version == Version::V1 {
            return vec![line];
        }
        let Ok(Value::Object(mut message)) = serde_json::from_str::<Value>(&line) else {
            return vec![line];
        };
        let method = string(message.get("method"));
        match (method.as_deref(), message.get("id").cloned()) {
            (None, Some(id)) => self.answer(id, message, line),
            _ if self.version == Version::Asking => vec![line],
            (Some("session/update"), None) => self.session_update(message),
            (Some("session/request_permission"), Some(_)) => {
                if let Some(params) = message.get_mut("params").and_then(Value::as_object_mut) {
                    self.v1_permission_request(params);
                }
                vec![Value::Object(message).to_string()]
            }
            _ => vec![line],
        }
    }

    fn answer(&mut self, id: Value, mut message: Map<String, Value>, line: String) -> Vec<String> {
        let Some(request) = self.requests.remove(&id.to_string()) else {
            return vec![line];
        };
        if self.version == Version::Asking {
            return self.initialized(message, line);
        }
        if message.contains_key("error") {
            match request.method.as_str() {
                "session/prompt" => self.prompts.retain(|prompt| prompt.id != id),
                "session/load" => {
                    self.end_replay(request.session.as_deref());
                    // An agent that has no such session has nothing active in it either.
                    let not_found = i32::from(ErrorCode::RESOURCE_NOT_FOUND);
                    let code = message
                        .get("error")
                        .and_then(|error| error.get("code"))
                        .and_then(Value::as_i64);
                    if code != Some(not_found.into()) {
                        let failed = json!({
                            "jsonrpc": "2.0",
                            "method": RESUME_FAILED_NOTIFICATION,
                            "params": {"sessionId": request.session},
                        });
                        return vec![failed.to_string(), line];
                    }
                }
                _ => {}
            }
            return vec![line];
        }
        let Some(result) = message.get_mut("result").and_then(Value::as_object_mut) else {
            return vec![line];
        };
        let mut commands = None;
        match request.method.as_str() {
            // Only says the prompt was taken in: v1's answer waits for the turn's end.
            "session/prompt" => {
                return match self.prompts.iter().position(|prompt| prompt.id == id) {
                    Some(index) => self.take_prompt(index),
                    None => Vec::new(),
                };
            }
            ANSWERED_PROMPT => return Vec::new(),
            "session/new" | "session/fork" | "session/load" | "session/resume" => {
                commands = result.remove("availableCommands");
                if let Some(options) = result.get_mut("configOptions") {
                    v1_config_options(options);
                }
                if request.method == "session/load" {
                    self.end_replay(request.session.as_deref());
                }
            }
            "session/set_config_option" => {
                if let Some(options) = result.get_mut("configOptions") {
                    v1_config_options(options);
                }
            }
            _ => {}
        }
        let session = string(result.get("sessionId")).or(request.session);
        let mut lines = vec![Value::Object(message).to_string()];
        // v2 gives a session's commands with it, where v1 agents send them next.
        if let (Some(Value::Array(commands)), Some(session)) = (commands, session)
            && !commands.is_empty()
        {
            lines.push(update_line(
                &session,
                json!({
                    "sessionUpdate": "available_commands_update",
                    "availableCommands": v1_commands(commands),
                }),
                None,
            ));
        }
        lines
    }
}

/// The text blocks of a prompt or a message.
fn text_of(content: Option<&Value>) -> String {
    content
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .collect()
}

fn string(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_string)
}

fn response_line(id: &Value, result: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
}

fn error_line(id: &Value, error: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": error}).to_string()
}

fn update_line(session: &str, update: Value, meta: Option<Value>) -> String {
    let mut params = json!({"sessionId": session, "update": update});
    if let Some(meta) = meta {
        params["_meta"] = meta;
    }
    json!({"jsonrpc": "2.0", "method": "session/update", "params": params}).to_string()
}

/// Takes a number out of the params' `_meta`, and `_meta` with it once it's empty.
fn take_meta_number(params: &mut Map<String, Value>, key: &str) -> Option<u64> {
    let Some(Value::Object(meta)) = params.get_mut("_meta") else {
        return None;
    };
    let number = meta.remove(key).and_then(|number| number.as_u64());
    if meta.is_empty() {
        params.remove("_meta");
    }
    number
}

#[cfg(test)]
mod tests;
