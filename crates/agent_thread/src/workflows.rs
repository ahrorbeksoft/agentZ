//! Claude's Workflow tool, which runs a script of many agents. Claude Agent reports those
//! agents only as text on the tool call, but says as it launches the run where Claude Code
//! writes their conversations down.

use std::path::PathBuf;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::ToolCall;

use crate::{AgentThread, AgentThreadEvent};

impl AgentThread {
    /// The owner follows a workflow the call just launched. One told of as the session's
    /// history loads is over.
    pub(crate) fn note_workflow_launch(&mut self, call: &acp::ToolCallId) {
        if self.opening_session {
            return;
        }
        let Some(folder) = self.find_tool_call(call).and_then(launched_folder) else {
            return;
        };
        self.emit(AgentThreadEvent::WorkflowLaunched {
            call: call.0.to_string(),
            folder,
        });
    }
}

/// Where the run of a Workflow call is written down, from what the tool answers: "Workflow
/// launched in background. Task ID: …", then "Transcript dir: …" on a line of its own.
fn launched_folder(tool_call: &ToolCall) -> Option<PathBuf> {
    if tool_call.tool_name.as_deref() != Some("Workflow") {
        return None;
    }
    tool_call
        .text
        .iter()
        .flat_map(|text| text.lines())
        .find_map(|line| line.trim().strip_prefix("Transcript dir: "))
        .map(PathBuf::from)
}
