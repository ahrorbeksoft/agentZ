//! A call that's no file, command or tool of agentZ's, put in words for its row and what it
//! opens to (`design/small-and-wide`, topics 9, 10, 32, 34 and 35): an MCP server's tool, a web
//! search or a page, or one of the agent's own small tools. Reading a long answer costs, so a
//! row keeps its description until the call changes.

use std::rc::Rc;

use agentz_protocol::thread::ToolCall;
use ui::IconName;

use super::answer::{Block, blocks};
use super::mcp::{McpCall, RequestLine};
use super::row_parts::{ActionLabel, CallState};
use super::small_calls::{Reference, Referred, SmallCall};
use super::web::{self, WebCall};
use super::workflow::Workflow;
use super::{commands, own_tool_named_in};

#[derive(Clone, Debug, PartialEq)]
pub struct Described {
    pub label: ActionLabel,
    pub icon: IconName,
    /// It says nothing to the user: a smaller, dimmer line without its icon.
    pub is_quiet: bool,
    /// What it has so far is what it's doing, not what it was asked, so its row says it while
    /// it runs.
    pub tells_progress: bool,
    /// What it opens to.
    pub blocks: Vec<Block>,
    /// What an MCP call asked for, behind Request at its foot.
    pub request: Vec<RequestLine>,
}

enum Kind {
    Mcp(McpCall),
    Web(WebCall),
    Small(SmallCall),
    Workflow(Workflow),
}

impl Kind {
    fn of(tool_call: &ToolCall) -> Option<Self> {
        if tool_call.subthread.is_some()
            || tool_call.mode_switch.is_some()
            || commands::joined(tool_call).is_some()
            || own_tool_named_in(tool_call).is_some()
        {
            return None;
        }
        // An answered question or a plan has its own words.
        if tool_call
            .answer
            .as_ref()
            .is_some_and(|answer| answer.asked().is_some())
        {
            return None;
        }
        if let Some(workflow) = Workflow::of(tool_call) {
            return Some(Self::Workflow(workflow));
        }
        if let Some(call) = McpCall::of(tool_call) {
            return Some(Self::Mcp(call));
        }
        if let Some(call) = WebCall::of(tool_call) {
            return Some(Self::Web(call));
        }
        SmallCall::of(tool_call).map(Self::Small)
    }
}

/// What the call refers to elsewhere in the conversation, which its description then says.
pub fn reference(tool_call: &ToolCall) -> Option<Reference> {
    match Kind::of(tool_call)? {
        Kind::Small(call) => call.reference(tool_call),
        _ => None,
    }
}

/// The call in words, or `None` for one its row says some other way.
pub fn describe(tool_call: &ToolCall, referred: &Referred) -> Option<Described> {
    let kind = Kind::of(tool_call)?;
    let failed = CallState::of_call(tool_call) == CallState::Failed;
    Some(match kind {
        Kind::Mcp(call) => Described {
            label: call.label(tool_call),
            icon: match super::uses_computer(tool_call) {
                true => IconName::Screen,
                false => IconName::Wrench,
            },
            is_quiet: false,
            tells_progress: true,
            blocks: if tool_call.is_running() {
                Vec::new()
            } else {
                blocks(&tool_call.text)
            },
            request: call.request(),
        },
        Kind::Web(call) => {
            let pages = match call {
                WebCall::Search(_) => web::pages(tool_call),
                _ => Vec::new(),
            };
            Described {
                label: call.label(tool_call, pages.len()),
                icon: IconName::ToolWeb,
                is_quiet: false,
                tells_progress: false,
                blocks: if tool_call.is_running() {
                    // What it has so far is only what was asked of the page.
                    Vec::new()
                } else if failed {
                    blocks(&tool_call.text)
                } else {
                    match call {
                        WebCall::Search(_) => search_blocks(tool_call, pages),
                        WebCall::Page(_) | WebCall::Find { .. } => web::page_blocks(tool_call),
                    }
                },
                request: Vec::new(),
            }
        }
        Kind::Small(call) => Described {
            label: call.label(tool_call, referred),
            icon: call.icon(),
            is_quiet: call.is_quiet(),
            tells_progress: !call.is_quiet(),
            blocks: call.blocks(tool_call, referred),
            request: Vec::new(),
        },
        Kind::Workflow(workflow) => Described {
            label: workflow.label(tool_call),
            icon: IconName::Network,
            is_quiet: false,
            tells_progress: false,
            // Its card shows its agents (`agent_view/workflow_card.rs`), and one that failed
            // before it had any opens to the error.
            blocks: if failed {
                blocks(&tool_call.text)
            } else {
                Vec::new()
            },
            request: Vec::new(),
        },
    })
}

/// Only the call's words, for a line that opens to nothing and knows no other entry.
pub fn described_label(tool_call: &ToolCall) -> Option<ActionLabel> {
    Some(match Kind::of(tool_call)? {
        Kind::Mcp(call) => call.label(tool_call),
        Kind::Web(call) => {
            let pages = match call {
                WebCall::Search(_) => web::pages(tool_call).len(),
                _ => 0,
            };
            call.label(tool_call, pages)
        }
        Kind::Small(call) => call.label(tool_call, &Referred::default()),
        Kind::Workflow(workflow) => workflow.label(tool_call),
    })
}

/// A search's pages, then what the agent's tool wrote of them. One that says only how many it
/// found has nothing to open to, since its row says that.
fn search_blocks(tool_call: &ToolCall, pages: Vec<super::answer::Page>) -> Vec<Block> {
    if pages.is_empty() {
        return tool_call
            .text
            .iter()
            .enumerate()
            .filter(|(_, text)| !text.trim().is_empty() && !text.trim().starts_with("Found "))
            .filter_map(|(part, text)| super::answer::text_block(part, text))
            .collect();
    }
    let notes = tool_call
        .text
        .iter()
        .enumerate()
        .filter_map(|(part, text)| {
            (super::json_in(text).is_none() && !web::search_notes(text).is_empty())
                .then_some(Block::Markdown(part))
        });
    std::iter::once(Block::Pages(Rc::new(pages)))
        .chain(notes)
        .collect()
}

/// The Markdown of a [`Block::Markdown`] the call shows from its text `part`.
pub fn markdown_source(tool_call: &ToolCall, part: usize) -> String {
    let Some(text) = tool_call.text.get(part) else {
        return String::new();
    };
    if CallState::of_call(tool_call) == CallState::Failed {
        return text.trim().to_string();
    }
    match Kind::of(tool_call) {
        Some(Kind::Web(WebCall::Search(_))) if !web::pages(tool_call).is_empty() => {
            web::search_notes(text)
        }
        Some(Kind::Web(_)) => web::page_text(text),
        _ => text.trim().to_string(),
    }
}
