//! What shows that the agent's work goes on past its turn where ACP doesn't say so: on v1,
//! what it sends with no turn running (Claude Agent going on once a background command
//! ended) and a tool call its turn left running. A delegated task's end waits on these, so
//! its parent isn't told it finished while its agent still works.

use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{ConnectionStatus, Entry};

use crate::{AgentThread, BACKGROUND_RESULT_GRACE};

impl AgentThread {
    /// Notes work the agent shows with no turn running: on v1 nothing else tells of it. A
    /// result's cost (Claude Agent's `usage_update` as each result ends) ends it.
    pub(crate) fn note_unprompted_work(&mut self, update: &acp::SessionUpdate) {
        if self.is_working()
            || self.session.is_none()
            || self.view.state.status != ConnectionStatus::Ready
        {
            return;
        }
        let begins_work = match update {
            acp::SessionUpdate::AgentMessageChunk(_)
            | acp::SessionUpdate::AgentThoughtChunk(_)
            | acp::SessionUpdate::ToolCall(_) => true,
            // A command it starts with an update, as OpenCode's shell after its turn; not a
            // tool call's late end.
            acp::SessionUpdate::ToolCallUpdate(update) => matches!(
                update.fields.status,
                Some(acp::ToolCallStatus::Pending | acp::ToolCallStatus::InProgress)
            ),
            _ => false,
        };
        match update {
            _ if begins_work => {
                self.unprompted_work_at = Some(SystemTime::now());
                self.unprompted_work_ended = false;
            }
            acp::SessionUpdate::UsageUpdate(usage) if usage.cost.is_some() => {
                self.unprompted_work_ended = true;
            }
            _ => {}
        }
    }

    /// On v2, the agent's work of its own shows more than a compaction of its context.
    pub(crate) fn note_own_work_shown(&mut self) {
        self.unprompted_work_at = Some(SystemTime::now());
        self.unprompted_work_ended = true;
    }

    /// When the agent last showed work it went on with by itself, with no prompt: on v1 what
    /// it sent with no turn running, on v2 its own work once it showed more than a compaction.
    pub fn unprompted_work_at(&self) -> Option<SystemTime> {
        self.unprompted_work_at
    }

    /// Until when the agent's work with no prompt may still go on, on v1, where only its
    /// silence ends it: [`BACKGROUND_RESULT_GRACE`] after it last sent anything, unless it
    /// ended with a result's cost. On v2 the agent says when it's idle.
    pub fn unprompted_work_due_until(&self) -> Option<SystemTime> {
        if self.is_v2() || self.unprompted_work_ended || self.is_working() {
            return None;
        }
        self.unprompted_work_at
            .map(|at| at + BACKGROUND_RESULT_GRACE)
            .filter(|until| *until > SystemTime::now())
    }

    /// Whether the agent's last turn ended with a tool call of its own still running, which
    /// v2 doesn't list as left in the background: its work may go on with the call's result.
    /// Only one it said it started: a call still pending never ran, as one an agent shows only
    /// to ask for permission or a choice and never ends.
    pub fn left_tool_calls_running(&self) -> bool {
        if self.is_working() {
            return false;
        }
        let start = self
            .view
            .state
            .finished_turns
            .last()
            .map_or(0, |turn| turn.entries_start);
        self.view
            .entries
            .get(start..)
            .unwrap_or_default()
            .iter()
            .any(|entry| {
                matches!(entry, Entry::ToolCall(tool_call)
                    if tool_call.is_running()
                        && tool_call.status == acp::ToolCallStatus::InProgress
                        && tool_call.subthread.is_none()
                        && !self.runs_in_background(&tool_call.id))
            })
    }
}
