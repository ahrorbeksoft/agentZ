//! What agentZ's own `agentz` MCP server answers, the same through the `mcp-bridge`'s stdio and
//! on the agent's ACP connection.

use agentz_protocol::ToolResult;
use serde_json::{Value, json};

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
