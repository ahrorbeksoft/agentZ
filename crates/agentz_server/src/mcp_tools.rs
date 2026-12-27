//! What agentZ's own `agentz` MCP server answers, the same through the `mcp-bridge`'s stdio and
//! on the agent's ACP connection.

use std::time::Duration;

use agentz_protocol::ToolResult;
use serde_json::{Map, Value, json};

/// MCP's word that a request is still being worked on.
pub const PROGRESS_NOTIFICATION: &str = "notifications/progress";
/// How often a call that waits says so, well within the minute most MCP clients give it.
/// Shorter in tests.
const PROGRESS_INTERVAL: Duration = if cfg!(test) {
    Duration::from_millis(100)
} else {
    Duration::from_secs(10)
};

/// Tells the agent that a call it made is still at work. Without it an MCP client gives up on
/// a tool that waits (`agentz_thread_wait`, `agentz_terminal_wait`, a long command): Claude
/// Code after 60 seconds with no answer begun on an HTTP server, as its adapter serves it the
/// tools of the ACP connection, and after 5 minutes without progress. Not every client counts
/// progress, so a wait on the user is short all the same (`tools/setup.rs`).
pub struct Progress {
    /// What the agent told the call by, if it takes its progress.
    token: Option<Value>,
    send: Box<dyn Fn(Map<String, Value>) + Send>,
}

impl Progress {
    /// Progress of the call with this `_meta`, sent as [`PROGRESS_NOTIFICATION`]s with the
    /// params given to `send`.
    pub fn of(meta: Option<&Value>, send: impl Fn(Map<String, Value>) + Send + 'static) -> Self {
        Self {
            token: meta
                .and_then(|meta| meta.get("progressToken"))
                .filter(|token| token.is_string() || token.is_number())
                .cloned(),
            send: Box::new(send),
        }
    }

    /// Does the call's work, saying every [`PROGRESS_INTERVAL`] that it goes on.
    pub async fn during<T>(self, work: impl Future<Output = T>) -> T {
        let Self { token, send } = self;
        let Some(token) = token else {
            return work.await;
        };
        let mut work = std::pin::pin!(work);
        // MCP has it grow with each notification.
        let mut progress = 0;
        loop {
            match tokio::time::timeout(PROGRESS_INTERVAL, &mut work).await {
                Ok(result) => return result,
                Err(_) => {
                    progress += 1;
                    send(Map::from_iter([
                        ("progressToken".to_string(), token.clone()),
                        ("progress".to_string(), json!(progress)),
                    ]));
                }
            }
        }
    }
}

/// The server's instructions, with whether agents use their own subagents.
pub fn instructions(native_subagents: bool) -> String {
    crate::orchestration_instructions::mcp_instructions(native_subagents)
}

pub fn server_info() -> Value {
    json!({"name": "agentz", "title": "agentZ", "version": env!("CARGO_PKG_VERSION")})
}

pub fn capabilities() -> Value {
    json!({"tools": {"listChanged": false}})
}

/// A tool's result as `tools/call` answers it: the value as text, and as structured content too
/// when it's an object.
pub fn call_result(result: ToolResult) -> Value {
    let text =
        serde_json::to_string_pretty(&result.value).unwrap_or_else(|_| result.value.to_string());
    let mut tool_result = json!({
        "content": [{"type": "text", "text": text}],
        "isError": result.is_error,
    });
    if result.value.is_object() {
        tool_result["structuredContent"] = result.value;
    }
    tool_result
}

/// A call that couldn't be run. MCP reports such failures as tool errors, so the agent sees
/// them.
pub fn call_failure(error: impl std::fmt::Display) -> Value {
    json!({
        "content": [{"type": "text", "text": format!("agentZ: {error}")}],
        "isError": true,
    })
}
