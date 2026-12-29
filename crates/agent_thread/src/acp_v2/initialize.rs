//! The handshake: `initialize` asks for v2 beside v1's own fields, and an agent's v2 answer
//! is read as v1's, with its auth methods, settings and commands as v1 names them.

use serde_json::{Map, Value, json};

use super::{INVALID_V2_INITIALIZE, Translator, Version, error_line};

impl Translator {
    /// The agent answered `initialize`: v2 goes on translated, anything else as it is.
    pub(super) fn initialized(
        &mut self,
        mut message: Map<String, Value>,
        line: String,
    ) -> Vec<String> {
        let Some(result) = message.get_mut("result") else {
            // The agent's error, such as its refusal of v2, is for the SDK to read.
            self.version = Version::V1;
            return vec![line];
        };
        let version = result.get("protocolVersion").and_then(Value::as_u64);
        if version == Some(1) {
            self.version = Version::V1;
            return vec![line];
        }
        // A reply that says v2 but isn't one (Antigravity 1.5.2 answers v1's shape with
        // version 2), or that names no version it could speak, is retried on v1, as Zed does.
        let is_v2 = version == Some(2)
            && serde_json::from_value::<agent_client_protocol::v2::schema::InitializeResponse>(
                result.clone(),
            )
            .is_ok();
        if !is_v2 {
            self.version = Version::V1;
            let id = message.get("id").cloned().unwrap_or(Value::Null);
            return vec![error_line(
                &id,
                json!({
                    "code": -32700,
                    "message": "agentZ couldn't read the agent's ACP v2 initialize reply",
                    "data": {INVALID_V2_INITIALIZE: true},
                }),
            )];
        }
        self.version = Version::V2;
        *result = v1_initialize(result.take());
        vec![Value::Object(message).to_string()]
    }
}

/// The v1 `initialize` request, with v2's fields beside its own: an agent that speaks v2
/// reads those, and one that doesn't answers v1, as ACP asks.
pub(super) fn ask_for_v2(params: &mut Map<String, Value>) {
    params.insert("protocolVersion".into(), 2.into());
    if let Some(info) = params.get("clientInfo").cloned() {
        params.insert("info".into(), info);
    }
    let v1 = params
        .get("clientCapabilities")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let mut capabilities = Map::new();
    let mut auth = Map::new();
    if v1.pointer("/auth/terminal").and_then(Value::as_bool) == Some(true) {
        auth.insert("terminal".into(), json!({}));
    }
    if let Some(meta) = v1.pointer("/auth/_meta") {
        auth.insert("_meta".into(), meta.clone());
    }
    capabilities.insert("auth".into(), Value::Object(auth));
    // On v2 only, where cursors need no capability.
    let mut session = json!({"rewind": {}});
    if let Some(suggestions) = v1
        .pointer("/session/promptSuggestions")
        .filter(|value| !value.is_null())
    {
        session["promptSuggestions"] = suggestions.clone();
    }
    capabilities.insert("session".into(), session);
    for key in ["elicitation", "_meta"] {
        if let Some(value) = v1.get(key).filter(|value| !value.is_null()) {
            capabilities.insert(key.into(), value.clone());
        }
    }
    params.insert("capabilities".into(), Value::Object(capabilities));
}

/// v1's answer to `initialize` for v2's. What v2 has for every agent (listing, resuming with
/// a replay, closing) v1 has as capabilities.
fn v1_initialize(result: Value) -> Value {
    let present = |value: Option<&Value>| value.is_some_and(|value| !value.is_null());
    let session = result
        .pointer("/capabilities/session")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let auth_methods: Vec<Value> = match result.get("authMethods") {
        Some(Value::Array(methods)) => methods.iter().cloned().map(v1_auth_method).collect(),
        _ => Vec::new(),
    };
    let mut session_capabilities = json!({"list": {}, "resume": {}, "close": {}});
    for key in [
        "delete",
        "additionalDirectories",
        "systemPrompt",
        "fork",
        "rewind",
        "archive",
        "status",
        "options",
        "title",
        "_meta",
    ] {
        if let Some(value) = session.get(key).filter(|value| !value.is_null()) {
            session_capabilities[key] = value.clone();
        }
    }
    let mut agent_capabilities = json!({
        "loadSession": true,
        "promptCapabilities": {
            "image": present(session.pointer("/prompt/image")),
            "audio": present(session.pointer("/prompt/audio")),
            "embeddedContext": present(session.pointer("/prompt/embeddedContext")),
        },
        "mcpCapabilities": {
            "http": present(session.pointer("/mcp/http")),
            "sse": false,
            "acp": present(session.pointer("/mcp/acp")),
        },
        "sessionCapabilities": session_capabilities,
        // A v2 agent with logins logs out with `auth/logout`.
        "auth": if auth_methods.is_empty() { json!({}) } else { json!({"logout": {}}) },
    });
    if let Some(status) = result
        .pointer("/capabilities/auth/status")
        .filter(|status| !status.is_null())
    {
        agent_capabilities["auth"]["status"] = status.clone();
    }
    for (key, pointer) in [
        ("providers", "/capabilities/providers"),
        // `quota/status` and its updates have the same shape in both.
        ("quota", "/capabilities/quota"),
        ("_meta", "/capabilities/_meta"),
    ] {
        if let Some(value) = result.pointer(pointer).filter(|value| !value.is_null()) {
            agent_capabilities[key] = value.clone();
        }
    }
    let mut v1 = json!({
        "protocolVersion": 1,
        "agentCapabilities": agent_capabilities,
        "authMethods": auth_methods,
    });
    for (key, v2_key) in [("agentInfo", "info"), ("_meta", "_meta")] {
        if let Some(value) = result.get(v2_key).filter(|value| !value.is_null()) {
            v1[key] = value.clone();
        }
    }
    v1
}

/// v2 names a method's id `methodId`, tags the agent's own with `type`, and lists a terminal
/// login's variables as names and values.
fn v1_auth_method(method: Value) -> Value {
    let Value::Object(mut method) = method else {
        return method;
    };
    if let Some(id) = method.remove("methodId") {
        method.insert("id".into(), id);
    }
    if method.get("type").and_then(Value::as_str) == Some("agent") {
        method.remove("type");
    }
    if let Some(Value::Array(variables)) = method.get("env") {
        let env: Map<String, Value> = variables
            .iter()
            .filter_map(|variable| {
                Some((
                    variable.get("name")?.as_str()?.to_string(),
                    variable.get("value")?.clone(),
                ))
            })
            .collect();
        method.insert("env".into(), Value::Object(env));
    }
    Value::Object(method)
}

/// v2 names an option's id `configId` and a select group's `groupId`.
pub(super) fn v1_config_options(options: &mut Value) {
    let Some(options) = options.as_array_mut() else {
        return;
    };
    for option in options.iter_mut().filter_map(Value::as_object_mut) {
        if let Some(id) = option.remove("configId") {
            option.insert("id".into(), id);
        }
        if let Some(Value::Array(choices)) = option.get_mut("options") {
            for group in choices.iter_mut().filter_map(Value::as_object_mut) {
                if let Some(id) = group.remove("groupId") {
                    group.insert("group".into(), id);
                }
            }
        }
    }
}

/// v2 tags a command's free-text input with `type: "text"`, the only kind v1 has.
pub(super) fn v1_commands(commands: Vec<Value>) -> Vec<Value> {
    commands
        .into_iter()
        .map(|mut command| {
            if let Some(command) = command.as_object_mut()
                && let Some(Value::Object(mut input)) = command.remove("input")
                && input
                    .remove("type")
                    .and_then(|kind| kind.as_str().map(str::to_string))
                    == Some("text".to_string())
            {
                command.insert("input".into(), Value::Object(input));
            }
            command
        })
        .collect()
}
