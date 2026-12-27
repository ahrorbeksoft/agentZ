//! What Claude Code blocks by itself, without asking: its review in Auto mode, or a deny rule.
//! Claude Agent's adapter reports only the call that failed (Claude Code's `permission_denied`),
//! so the thread says what was blocked and why in a notice, as t3code does (its 033208fda), and
//! whether Claude stopped there rather than finding another way, which needs the user.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{ConnectionStatus, Entry, SessionNotice, ToolCall, TurnOutcome};
use serde::{Deserialize, Serialize};

use crate::AgentThread;
use crate::client_handlers::without_terminal_escapes;
use crate::subagents::subagent_card_id;
use crate::tool_calls::tool_name;

/// How the adapter starts a blocked call's content, before Claude Code's reason.
const DENIED_PREFIX: &str = "Permission denied: ";

/// The most of a reason shown, in characters: without one of its own, Claude Code gives its
/// message to Claude, which can quote the whole command.
const REASON_LIMIT: usize = 400;

/// Claude Code's calls that only plan, look up its tools or report, so they never show that
/// Claude got past a blocked one (t3code's `CLAUDE_BOOKKEEPING_TOOL_NAMES`).
const BOOKKEEPING_TOOLS: [&str; 7] = [
    "TaskCreate",
    "TaskUpdate",
    "TaskList",
    "TaskGet",
    "TodoWrite",
    "ToolSearch",
    "SendUserMessage",
];

/// A call Claude Code blocked, as the adapter reports it.
pub(crate) struct BlockedCall {
    id: acp::ToolCallId,
    tool: Option<String>,
    reason: String,
    /// It's a subagent's, reported in the main conversation's session.
    by_subagent: bool,
}

/// What Claude Code blocked in the thread, with the notice that says so.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct BlockedAction {
    notice: u64,
    title: String,
    reason: String,
    /// The conversation's length as it was blocked: calls and messages from here on came
    /// after. A call sent along with the blocked one was there already.
    entries: usize,
    /// A subagent's, which its parent hears of and goes on from.
    by_subagent: bool,
}

impl BlockedCall {
    /// The call an update says Claude Code blocked: one that failed with the adapter's words
    /// and, unlike one that ran and failed, a `toolResponse` that says why.
    pub(crate) fn of(update: &acp::ToolCallUpdate) -> Option<Self> {
        if update.fields.status != Some(acp::ToolCallStatus::Failed) {
            return None;
        }
        let meta = update.meta.as_ref()?;
        let claude = meta.get("claudeCode")?;
        claude.get("toolResponse")?.as_object()?;
        let reason = update
            .fields
            .content
            .as_ref()?
            .iter()
            .find_map(|item| match item {
                acp::ToolCallContent::Content(content) => match &content.content {
                    acp::ContentBlock::Text(text) => text.text.strip_prefix(DENIED_PREFIX),
                    _ => None,
                },
                _ => None,
            })?;
        let reason = without_terminal_escapes(reason);
        let reason = reason.trim();
        let mut shown: String = reason.chars().take(REASON_LIMIT).collect();
        if shown.len() < reason.len() {
            shown.push('…');
        }
        Some(Self {
            id: update.tool_call_id.clone(),
            tool: tool_name(meta).map(str::to_string),
            reason: shown,
            by_subagent: claude
                .get("parentToolUseId")
                .is_some_and(|parent| !parent.is_null()),
        })
    }
}

impl AgentThread {
    /// Says what Claude Code blocked in the thread's own session.
    pub(crate) fn note_blocked_action(&mut self, call: BlockedCall) {
        let tool = call.tool.or_else(|| {
            self.view
                .entries
                .iter()
                .rev()
                .find_map(|entry| match entry {
                    Entry::ToolCall(tool_call) if tool_call.id == call.id => {
                        tool_call.tool_name.clone()
                    }
                    _ => None,
                })
        });
        let by_subagent = call.by_subagent.then(|| "a subagent".to_string());
        self.add_blocked_action(tool, call.reason, by_subagent);
    }

    /// Says in its parent's thread what Claude Code blocked in the subagent of `session`, as
    /// t3code does.
    pub(crate) fn note_subagents_blocked_action(
        &mut self,
        session: &str,
        update: &acp::SessionUpdate,
    ) {
        let acp::SessionUpdate::ToolCallUpdate(update) = update else {
            return;
        };
        let Some(call) = BlockedCall::of(update) else {
            return;
        };
        let card = subagent_card_id(session);
        let name = self
            .view
            .entries
            .iter()
            .rev()
            .find_map(|entry| match entry {
                Entry::ToolCall(tool_call) if tool_call.id == card => {
                    Some(format!("subagent “{}”", tool_call.title))
                }
                _ => None,
            });
        let name = name.unwrap_or_else(|| "a subagent".to_string());
        self.add_blocked_action(call.tool, call.reason, Some(name));
    }

    fn add_blocked_action(
        &mut self,
        tool: Option<String>,
        reason: String,
        subagent: Option<String>,
    ) {
        // A subagent's own thread takes no messages: its parent's says it. Nor is a session's
        // history news.
        if self.runs_in_parent || self.view.state.status != ConnectionStatus::Ready {
            return;
        }
        let tool = tool.as_deref().unwrap_or("an action");
        let title = match &subagent {
            Some(subagent) => format!("Claude Code blocked {tool} in {subagent}"),
            None => format!("Claude Code blocked {tool}"),
        };
        let entries = self.view.entries.len();
        // Tried again, it's blocked as before: one notice says so.
        let index = self
            .blocked_actions
            .iter()
            .position(|action| action.title == title && action.reason == reason);
        if let Some(index) = index {
            self.blocked_actions[index].entries = entries;
            let notice = self.blocked_actions[index].notice;
            if self
                .view
                .state
                .notices
                .iter()
                .any(|shown| shown.id == notice)
            {
                return;
            }
        }
        let notice = self.next_notice_id;
        self.next_notice_id += 1;
        self.view.state.notices.push(SessionNotice {
            id: notice,
            severity: acp::NoticeSeverity::Info,
            title: title.clone(),
            description: Some(reason.clone()).filter(|reason| !reason.is_empty()),
        });
        match index {
            Some(index) => self.blocked_actions[index].notice = notice,
            None => self.blocked_actions.push(BlockedAction {
                notice,
                title,
                reason,
                entries,
                by_subagent: subagent.is_some(),
            }),
        }
    }

    /// Whether Claude's last turn ended on an action Claude Code blocked: it did nothing else
    /// after it, and the user hasn't sent anything since. A turn that was stopped or failed
    /// ended on that.
    pub fn stopped_at_blocked_action(&self) -> bool {
        self.standing_block().is_some()
    }

    /// What the last turn ended on, in words, for the parent of a delegated task.
    pub fn blocked_action_words(&self) -> Option<String> {
        self.standing_block()
            .map(|action| format!("{}: {}", action.title, action.reason))
    }

    fn standing_block(&self) -> Option<&BlockedAction> {
        let completed = !self.is_working()
            && self
                .view
                .state
                .finished_turns
                .last()
                .is_some_and(|turn| turn.outcome == TurnOutcome::Completed);
        completed
            .then(|| {
                self.blocked_actions
                    .iter()
                    .rev()
                    .find(|action| self.stands(action))
            })
            .flatten()
    }

    fn stands(&self, action: &BlockedAction) -> bool {
        !action.by_subagent
            && !self
                .view
                .entries
                .iter()
                .enumerate()
                .skip(action.entries)
                .any(|(index, entry)| match entry {
                    Entry::ToolCall(tool_call) => self.gets_past_a_block(tool_call),
                    _ => self.is_users_message(index),
                })
    }

    /// A later call that worked, or a command that goes on in the background, means Claude
    /// carried on.
    fn gets_past_a_block(&self, tool_call: &ToolCall) -> bool {
        (tool_call.status == acp::ToolCallStatus::Completed
            || self.runs_in_background(&tool_call.id))
            && !tool_call
                .tool_name
                .as_deref()
                .is_some_and(|name| BOOKKEEPING_TOOLS.contains(&name))
    }

    /// Whether the entry is a message the user sent, not another agent or agentZ.
    fn is_users_message(&self, index: usize) -> bool {
        matches!(self.view.entries.get(index), Some(Entry::UserMessage(_)))
            && self.view.prompt_sender(index).is_none()
    }

    /// The turn ended: the notices of what it ended on become warnings. Those Claude found
    /// another way past stay quiet.
    pub(crate) fn warn_of_standing_blocks(&mut self) {
        if !self.stopped_at_blocked_action() {
            return;
        }
        let standing: Vec<u64> = self
            .blocked_actions
            .iter()
            .filter(|action| self.stands(action))
            .map(|action| action.notice)
            .collect();
        for notice in &mut self.view.state.notices {
            if standing.contains(&notice.id) {
                notice.severity = acp::NoticeSeverity::Warning;
            }
        }
    }

    /// The blocks before the user's latest message have their answer, so their notices go, and
    /// they don't pile up over the thread's turns. So do those of messages taken back. As the
    /// agent's next word comes, not as the message goes: another agent's is marked as its own
    /// only once it's sent.
    pub(crate) fn forget_answered_blocks(&mut self) {
        if self.blocked_actions.is_empty() {
            return;
        }
        let length = self.view.entries.len();
        let (answered, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.blocked_actions)
            .into_iter()
            .partition(|action| {
                action.entries > length
                    || (action.entries..length).any(|index| self.is_users_message(index))
            });
        self.blocked_actions = kept;
        self.view
            .state
            .notices
            .retain(|notice| !answered.iter().any(|action| action.notice == notice.id));
    }
}
