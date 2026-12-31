//! Requests either way: the SDK's v1 requests and notifications as v2 names and shapes them
//! (or the answer v2 has no request for), and the agent's permission requests as v1 asks them.

use serde_json::{Map, Value, json};

use super::tool_calls::v1_tool_call_fields;
use super::{
    CANCEL_TOOL_CALL, Prompt, STEERED_PROMPT_META, Translator, error_line, string,
    take_meta_number, text_of,
};

impl Translator {
    /// v2's method for a v1 request or notification, with its params rewritten; or the answer
    /// the SDK gets in place of the agent's, for what v2 doesn't have.
    pub(super) fn v2_request(
        &mut self,
        method: &str,
        id: Option<&Value>,
        session: Option<&str>,
        params: &mut Value,
    ) -> Result<String, Option<String>> {
        let v2_method = match method {
            "authenticate" => "auth/login",
            "logout" => "auth/logout",
            // v2 resumes a session, and replays it when asked to.
            "session/load" => {
                if let Some(params) = params.as_object_mut() {
                    params.insert("replayFrom".into(), json!({"type": "start"}));
                    v2_mcp_servers(params);
                }
                if let Some(session) = session {
                    self.replaying.push(session.to_string());
                }
                "session/resume"
            }
            "session/new" | "session/resume" | "session/fork" => {
                if let Some(params) = params.as_object_mut() {
                    v2_mcp_servers(params);
                    if let Some(Value::Array(options)) = params.get_mut("configOptions") {
                        for option in options.iter_mut().filter_map(Value::as_object_mut) {
                            v2_config_value(option);
                        }
                    }
                }
                method
            }
            "session/set_config_option" => {
                if let Some(params) = params.as_object_mut() {
                    v2_config_value(params);
                }
                method
            }
            "session/prompt" => {
                let steer = params
                    .as_object_mut()
                    .and_then(|params| take_meta_number(params, STEERED_PROMPT_META));
                if let (Some(id), Some(session)) = (id, session) {
                    self.prompts.push(Prompt {
                        id: id.clone(),
                        session: session.to_string(),
                        taken: false,
                        steer,
                        echoed: false,
                        echo_message_id: None,
                        text: text_of(params.get("prompt")),
                    });
                }
                method
            }
            CANCEL_TOOL_CALL => {
                let tool_call = string(params.get("toolCallId")).unwrap_or_default();
                let Some((v2_method, v2_params)) =
                    self.cancel_request(session.unwrap_or_default(), &tool_call)
                else {
                    return Err(id.map(|id| {
                        error_line(
                            id,
                            json!({"code": -32602, "message": "The agent can't cancel this tool call"}),
                        )
                    }));
                };
                *params = v2_params;
                v2_method
            }
            // The mode is a config option in v2.
            "session/set_mode" => {
                return Err(id.map(|id| {
                    error_line(id, json!({"code": -32601, "message": "Method not found"}))
                }));
            }
            _ => method,
        };
        Ok(v2_method.to_string())
    }

    /// v1 asks about a tool call, which v2 makes the request's subject, if it has one.
    pub(super) fn v1_permission_request(&mut self, params: &mut Map<String, Value>) {
        let session = string(params.get("sessionId")).unwrap_or_default();
        let title = params.remove("title");
        params.remove("description");
        let mut tool_call = match params.remove("subject") {
            Some(Value::Object(mut subject)) => match subject.get("type").and_then(Value::as_str) {
                Some("tool_call") => match subject.remove("toolCall") {
                    Some(Value::Object(mut tool_call)) => {
                        let id = string(tool_call.get("toolCallId")).unwrap_or_default();
                        let content = tool_call.remove("content");
                        let mut fields = v1_tool_call_fields(tool_call);
                        if let Some(Value::Array(content)) = content {
                            let content = self.remember_content(&session, &id, content);
                            fields.insert("content".into(), content);
                        }
                        fields
                    }
                    _ => Map::new(),
                },
                Some("command") => match subject.remove("toolCallId") {
                    Some(id) => Map::from_iter([("toolCallId".to_string(), id)]),
                    None => Map::from_iter([
                        ("kind".to_string(), "execute".into()),
                        (
                            "rawInput".to_string(),
                            json!({
                                "command": subject.get("command"),
                                "cwd": subject.get("cwd"),
                            }),
                        ),
                    ]),
                },
                _ => Map::new(),
            },
            _ => Map::new(),
        };
        if !tool_call.contains_key("toolCallId") {
            self.next_tool_call += 1;
            tool_call.insert(
                "toolCallId".into(),
                format!("agentz-permission-{}", self.next_tool_call).into(),
            );
            if let Some(title) = title {
                tool_call.insert("title".into(), title);
            }
        }
        params.insert("toolCall".into(), Value::Object(tool_call));
    }
}

/// v2 tags an option's value that's one of its choices, which v1 leaves bare.
fn v2_config_value(option: &mut Map<String, Value>) {
    option
        .entry("type")
        .or_insert_with(|| Value::String("id".into()));
}

/// v2 tags every MCP server, stdio ones too, and has no SSE servers.
fn v2_mcp_servers(params: &mut Map<String, Value>) {
    let Some(Value::Array(servers)) = params.get_mut("mcpServers") else {
        return;
    };
    servers.retain(|server| server.get("type").and_then(Value::as_str) != Some("sse"));
    for server in servers.iter_mut().filter_map(Value::as_object_mut) {
        server
            .entry("type")
            .or_insert_with(|| Value::String("stdio".into()));
    }
}
