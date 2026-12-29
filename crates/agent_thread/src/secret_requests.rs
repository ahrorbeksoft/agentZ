//! The secrets the agent asked for with agentZ's `request_secret` tool (design/secrets): the
//! server adds each request and settles it, and the thread keeps them with its conversation.
//! None holds a value: those go to private files on the server, or into the setting the request
//! is for, and never reach the thread.
//!
//! Also hides `value` in the tool call's input the thread keeps (topic 8 A): a secret the user
//! pasted earlier goes to `request_secret` as `value`, and the agent's report of the call would
//! otherwise put it in the transcript and every app.

use std::time::SystemTime;

use agentz_protocol::thread::{Entry, SecretRequest, SecretStatus};
use serde_json::Value;

use crate::AgentThread;

/// What a kept tool input shows in place of a secret.
pub const HIDDEN: &str = "(hidden)";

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
    /// the newest running call of `request_secret`, or of the tool whose setting the secret is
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

/// Whether a tool call is agentZ's `request_secret`, by its title or, for an agent that
/// reports calls through a proxy, its input.
pub fn names_request_secret(title: &str, raw_input: Option<&str>) -> bool {
    title.contains("Ask for a secret") || names_tool(title, raw_input, "request_secret")
}

fn names_tool(title: &str, raw_input: Option<&str>, tool: &str) -> bool {
    title.contains(tool) || raw_input.is_some_and(|input| input.contains(tool))
}

/// The input with every `request_secret` value hidden: any object with `value` beside the
/// tool's `label` or `reason`, at any depth, as a proxied call nests its arguments.
pub(crate) fn hide_secret_values(value: &Value) -> Option<Value> {
    fn hide(value: &mut Value) -> bool {
        match value {
            Value::Object(object) => {
                let mut hidden = false;
                if (object.contains_key("label") || object.contains_key("reason"))
                    && object
                        .get("value")
                        .is_some_and(|value| value.as_str() != Some(HIDDEN))
                {
                    object.insert("value".into(), Value::String(HIDDEN.into()));
                    hidden = true;
                }
                for child in object.values_mut() {
                    hidden |= hide(child);
                }
                hidden
            }
            Value::Array(values) => values
                .iter_mut()
                .fold(false, |hidden, child| hide(child) | hidden),
            // A proxy may pass the arguments as a JSON string.
            Value::String(text) if text.contains("\"value\"") => {
                let Ok(mut parsed) = serde_json::from_str::<Value>(text) else {
                    return false;
                };
                let hidden = hide(&mut parsed);
                if hidden {
                    *text = parsed.to_string();
                }
                hidden
            }
            _ => false,
        }
    }
    let mut value = value.clone();
    hide(&mut value).then_some(value)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn hides_values_at_any_depth() {
        let input = json!({"label": "Token", "reason": "Deploys", "value": "hunter2"});
        assert_eq!(
            hide_secret_values(&input),
            Some(json!({"label": "Token", "reason": "Deploys", "value": "(hidden)"}))
        );
        let proxied = json!({"tool": "request_secret", "arguments": "{\"label\":\"T\",\"value\":\"hunter2\"}"});
        let hidden = hide_secret_values(&proxied).expect("hidden");
        assert!(!hidden.to_string().contains("hunter2"));
        assert_eq!(
            hide_secret_values(&json!({"command": "ls", "value": 1})),
            None
        );
    }
}
