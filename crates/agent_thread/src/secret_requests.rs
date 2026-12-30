//! The secrets the agent asked for with agentZ's `agentz_secret_request` tool (design/secrets): the
//! server adds each request and settles it, and the thread keeps them with its conversation.
//! None holds a value: those go to private files on the server, or into the setting the request
//! is for, and never reach the thread.
//!
//! Also hides `value` in the tool call's input the thread keeps (topic 8 A): a secret the user
//! pasted earlier goes to `agentz_secret_request` as `value`, and the agent's report of the call would
//! otherwise put it in the transcript and every app.

use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{Entry, SecretRequest, SecretStatus, ToolCall};
use serde_json::Value;

use crate::AgentThread;
use crate::tool_calls::tool_name;

/// What a kept tool input shows in place of a secret.
const HIDDEN: &str = "(hidden)";

impl AgentThread {
    /// Adds a request the user is to answer, giving it its id, and ties it to the agent's
    /// tool call when there is one. The request's own id is ignored.
    pub fn add_secret_request(&mut self, mut request: SecretRequest) -> u64 {
        let id = self
            .view
            .state
            .secret_requests
            .iter()
            .map(|request| request.id)
            .max()
            .unwrap_or(0)
            + 1;
        request.id = id;
        self.view.state.secret_requests.push(request);
        self.link_secret_tool_calls();
        self.conversation_revision += 1;
        id
    }

    /// Ties requests to the tool calls that made them, once the agent has reported the call:
    /// the newest running call of `agentz_secret_request`, or of the tool whose setting the secret is
    /// for, that no request has yet.
    pub fn link_secret_tool_calls(&mut self) {
        let unlinked: Vec<usize> = (0..self.view.state.secret_requests.len())
            .filter(|index| {
                self.view.state.secret_requests[*index]
                    .tool_call_id
                    .is_none()
            })
            .collect();
        for index in unlinked {
            let setting_tool = self.view.state.secret_requests[index]
                .setting
                .as_ref()
                .map(|setting| setting.tool.clone());
            let linked: Vec<_> = self
                .view
                .state
                .secret_requests
                .iter()
                .filter_map(|request| request.tool_call_id.clone())
                .collect();
            let found = self
                .view
                .entries
                .iter()
                .rev()
                .find_map(|entry| match entry {
                    Entry::ToolCall(tool_call)
                        if tool_call.is_running()
                            && !linked.contains(&tool_call.id)
                            && match &setting_tool {
                                Some(tool) => names_tool(
                                    &tool_call.title,
                                    tool_call.raw_input.as_deref(),
                                    tool,
                                ),
                                None => names_request_secret(
                                    &tool_call.title,
                                    tool_call.raw_input.as_deref(),
                                ),
                            } =>
                    {
                        Some(tool_call.id.clone())
                    }
                    _ => None,
                });
            let Some(found) = found else {
                continue;
            };
            self.view.state.secret_requests[index].tool_call_id = Some(found);
            self.conversation_revision += 1;
        }
    }

    pub fn secret_request(&self, id: u64) -> Option<&SecretRequest> {
        self.view
            .state
            .secret_requests
            .iter()
            .find(|request| request.id == id)
    }

    /// Settles a request: answered, ended, or its files gone.
    pub fn set_secret_request(&mut self, id: u64, settle: impl FnOnce(&mut SecretRequest)) {
        if let Some(request) = self
            .view
            .state
            .secret_requests
            .iter_mut()
            .find(|request| request.id == id)
        {
            settle(request);
            self.conversation_revision += 1;
        }
    }

    /// Closes the waiting requests `ends` picks, whose cards the user can no longer answer.
    /// Returns whether there were any.
    pub fn close_secret_requests(&mut self, ends: impl Fn(&SecretRequest) -> bool) -> bool {
        let mut changed = false;
        for request in &mut self.view.state.secret_requests {
            if request.is_pending() && ends(request) {
                request.status = SecretStatus::Cancelled;
                changed = true;
            }
        }
        if changed {
            self.conversation_revision += 1;
        }
        changed
    }

    /// Marks saved requests whose files are gone as deleted.
    pub fn mark_secret_files_deleted(&mut self, gone: impl Fn(&SecretRequest) -> bool) {
        let mut changed = false;
        for request in &mut self.view.state.secret_requests {
            if matches!(request.status, SecretStatus::Saved { .. }) && gone(request) {
                request.status = SecretStatus::Deleted;
                changed = true;
            }
        }
        if changed {
            self.conversation_revision += 1;
        }
    }
}

/// Requests as a kept transcript brings them back: a card still waits, as its answer goes to
/// the agent as a message (`agentz_server`'s `secret_requests`), and a file can't outlive its
/// time.
pub(crate) fn restored(mut requests: Vec<SecretRequest>) -> Vec<SecretRequest> {
    let now = SystemTime::now();
    for request in &mut requests {
        match &request.status {
            SecretStatus::Saved { deleted_at }
                if *deleted_at <= now || request.files.iter().all(|(_, path)| !path.exists()) =>
            {
                request.status = SecretStatus::Deleted
            }
            _ => {}
        }
    }
    requests
}

/// Whether a tool call is agentZ's `agentz_secret_request`, by its title or, for an agent that
/// reports calls through a proxy, its input.
fn names_request_secret(title: &str, raw_input: Option<&str>) -> bool {
    title.contains("Ask for a secret") || names_tool(title, raw_input, "agentz_secret_request")
}

fn names_tool(title: &str, raw_input: Option<&str>, tool: &str) -> bool {
    title.contains(tool) || raw_input.is_some_and(|input| input.contains(tool))
}

/// Whether anything names the call as `agentz_secret_request`: what a message of it says, or what the
/// thread `known` of it already, as updates leave out what they don't change.
pub(crate) fn is_request_secret(
    known: Option<&ToolCall>,
    title: Option<&str>,
    meta: Option<&acp::Meta>,
    raw_input: Option<&Value>,
) -> bool {
    fn mentions(value: &Value) -> bool {
        match value {
            Value::String(text) => names_request_secret(text, None),
            Value::Array(values) => values.iter().any(mentions),
            Value::Object(object) => object
                .iter()
                .any(|(name, child)| names_request_secret(name, None) || mentions(child)),
            _ => false,
        }
    }
    known.is_some_and(|call| {
        names_request_secret(&call.title, call.raw_input.as_deref())
            || call
                .tool_name
                .as_deref()
                .is_some_and(|name| names_request_secret(name, None))
    }) || title.is_some_and(|title| names_request_secret(title, None))
        || meta
            .and_then(tool_name)
            .is_some_and(|name| names_request_secret(name, None))
        || raw_input.is_some_and(mentions)
}

/// The input with every `agentz_secret_request` value hidden, at any depth, as a proxied call nests its
/// arguments: a `value` beside the tool's `label` and `reason`, or beside one of them when the
/// call `is_request_secret`. Other tools' options and chart data have a `label` beside their
/// `value` too, and stay. `None` when there's nothing to hide.
pub(crate) fn hide_secret_values(
    value: &Value,
    is_request_secret: &dyn Fn() -> bool,
) -> Option<Value> {
    match value {
        Value::Object(object) => {
            let has = |name: &str| object.contains_key(name);
            let hides_value = object
                .get("value")
                .and_then(Value::as_str)
                .is_some_and(|value| value != HIDDEN)
                && match (has("label"), has("reason")) {
                    (true, true) => true,
                    (false, false) => false,
                    _ => is_request_secret(),
                };
            let mut hidden = hides_value.then(|| {
                let mut hidden = object.clone();
                hidden.insert("value".into(), HIDDEN.into());
                hidden
            });
            for (name, child) in object {
                if hides_value && name == "value" {
                    continue;
                }
                if let Some(child) = hide_secret_values(child, is_request_secret) {
                    hidden
                        .get_or_insert_with(|| object.clone())
                        .insert(name.clone(), child);
                }
            }
            hidden.map(Value::Object)
        }
        Value::Array(values) => {
            let mut hidden: Option<Vec<Value>> = None;
            for (index, child) in values.iter().enumerate() {
                if let Some(child) = hide_secret_values(child, is_request_secret) {
                    hidden.get_or_insert_with(|| values.clone())[index] = child;
                }
            }
            hidden.map(Value::Array)
        }
        // A proxy may pass the arguments as a JSON string.
        Value::String(text) if text.contains("\"value\"") => {
            let parsed = serde_json::from_str::<Value>(text).ok()?;
            let hidden = hide_secret_values(&parsed, is_request_secret)?;
            Some(Value::String(hidden.to_string()))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn hides_values_at_any_depth() {
        let input = json!({"label": "Token", "reason": "Deploys", "value": "hunter2"});
        assert_eq!(
            hide_secret_values(&input, &|| false),
            Some(json!({"label": "Token", "reason": "Deploys", "value": "(hidden)"}))
        );
        let proxied = json!({"tool": "agentz_secret_request", "arguments": "{\"label\":\"T\",\"value\":\"hunter2\"}"});
        let named = || is_request_secret(None, Some("Call a tool"), None, Some(&proxied));
        let hidden = hide_secret_values(&proxied, &named).expect("hidden");
        assert!(!hidden.to_string().contains("hunter2"));
        assert_eq!(
            hide_secret_values(&json!({"command": "ls", "value": 1}), &|| true),
            None
        );
    }

    /// The options of a select and a chart's data are written as a label with its value.
    #[test]
    fn leaves_other_tools_labeled_values() {
        let options =
            json!({"options": [{"label": "Large", "value": "lg"}, {"label": "Sum", "value": 3}]});
        let hidden = |title: &str, input: &serde_json::Value| {
            let named = || is_request_secret(None, Some(title), None, Some(input));
            hide_secret_values(input, &named)
        };
        assert_eq!(hidden("mcp__forms__add_select", &options), None);
        // Without its reason, a secret is known by the call's name.
        let secret = json!({"label": "Token", "value": "hunter2"});
        let shown = hidden("mcp__agentz__agentz_secret_request", &secret).expect("hidden");
        assert!(!shown.to_string().contains("hunter2"));
    }

    /// An update names neither the tool nor its title, which the thread has already.
    #[test]
    fn knows_a_secrets_call_from_its_first_message() {
        let mut call = ToolCall::new(
            acp::ToolCallId::new("call"),
            "Ask for a secret".into(),
            acp::ToolKind::Other,
            acp::ToolCallStatus::InProgress,
        );
        assert!(is_request_secret(Some(&call), None, None, None));
        call.title = "GitHub token".into();
        assert!(!is_request_secret(Some(&call), None, None, None));
        call.tool_name = Some("mcp__agentz__agentz_secret_request".into());
        assert!(is_request_secret(Some(&call), None, None, None));
    }
}
