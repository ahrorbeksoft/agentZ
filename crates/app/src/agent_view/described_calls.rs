//! What the conversation keeps of its tool calls beyond their entries: each call put in words
//! (`tool_calls::describe`) and its edits' lines, which cost too much to do every frame for a
//! long answer or a whole file, and what the user opened inside one.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{Entry, FileDiff, ToolCall};
use collections::{HashMap, HashSet};
use gpui::{App, Context, SharedString};

use crate::tool_calls::{self, Described, Reference, Referred, ToolCallKind, commands};

use super::AgentView;
use super::diff_lines::DiffLines;
use super::tool_call_live::LiveLines;

/// The most of a call's Markdown drawn until Show All: laying a whole book out on every frame
/// would slow the conversation's scrolling.
const MARKDOWN_SHOWN: usize = 40_000;
/// Unchanged lines shown around an edit, like a diff editor's context.
const DIFF_CONTEXT_LINES: usize = 3;

#[derive(Default)]
pub(super) struct DescribedCalls {
    /// Each call as last described, until it changes.
    described: RefCell<HashMap<acp::ToolCallId, Kept>>,
    /// The diffs drawn of each call, by their place in it, until it changes.
    diffs: RefCell<HashMap<acp::ToolCallId, HashMap<usize, Rc<ShownDiff>>>>,
    /// The MCP calls whose Request is unfolded.
    pub(super) opened_requests: HashSet<acp::ToolCallId>,
    /// The calls whose long Markdown is shown to its end.
    shown_whole: HashSet<acp::ToolCallId>,
    pub(super) live: LiveLines,
}

/// An edit's diff as it's drawn.
pub(super) struct ShownDiff {
    pub(super) lines: DiffLines,
    /// Its widest line is wider than its block, so it has a scrollbar, as of when it was last
    /// laid out: laid out another way, its row is drawn again.
    pub(super) scrolls: Cell<bool>,
    /// The sizes of the texts compared. A subthread's edit, asked about here, changes without
    /// an entry here changing.
    sizes: (Option<usize>, usize),
}

struct Kept {
    call: Option<Rc<Described>>,
    /// It says something of another entry, so any change may change it.
    refers: bool,
}

pub(super) fn request_motion_key(tool_call_id: &acp::ToolCallId) -> SharedString {
    format!("tool-call-request-{tool_call_id}").into()
}

impl AgentView {
    /// The call in words, or `None` for a command, a file or one of agentZ's own tools, which
    /// their rows say their own way.
    pub(super) fn described_call(&self, tool_call: &ToolCall, cx: &App) -> Option<Rc<Described>> {
        if let Some(kept) = self.described_calls.described.borrow().get(&tool_call.id) {
            return kept.call.clone();
        }
        let reference = tool_calls::reference(tool_call);
        let referred = match &reference {
            Some(reference) => self.referred(tool_call, reference, cx),
            None => Referred::default(),
        };
        let call = tool_calls::describe(tool_call, &referred).map(Rc::new);
        self.described_calls.described.borrow_mut().insert(
            tool_call.id.clone(),
            Kept {
                call: call.clone(),
                refers: reference.is_some(),
            },
        );
        call
    }

    /// Forgets what was made of a call that changed.
    pub(super) fn forget_described_call(&self, tool_call_id: &acp::ToolCallId) {
        self.described_calls
            .described
            .borrow_mut()
            .remove(tool_call_id);
        self.described_calls.diffs.borrow_mut().remove(tool_call_id);
    }

    /// Forgets what was made of the calls that say something of another entry, once for all
    /// the entries that changed: a long thread brings thousands at a time.
    pub(super) fn forget_referring_calls(&self) {
        self.described_calls
            .described
            .borrow_mut()
            .retain(|_, kept| !kept.refers);
    }

    /// A call's `part`th diff.
    pub(super) fn shown_diff(
        &self,
        tool_call_id: &acp::ToolCallId,
        part: usize,
        diff: &FileDiff,
    ) -> Rc<ShownDiff> {
        let sizes = (diff.old_text.as_ref().map(String::len), diff.new_text.len());
        let mut diffs = self.described_calls.diffs.borrow_mut();
        let parts = diffs.entry(tool_call_id.clone()).or_default();
        if let Some(kept) = parts.get(&part)
            && kept.sizes == sizes
        {
            return kept.clone();
        }
        let shown = Rc::new(ShownDiff {
            lines: DiffLines::new(diff.hunks(DIFF_CONTEXT_LINES)),
            scrolls: Cell::new(false),
            sizes,
        });
        parts.insert(part, shown.clone());
        shown
    }

    pub(super) fn keep_described_calls(&mut self, live_calls: &HashSet<acp::ToolCallId>) {
        let calls = &mut self.described_calls;
        calls
            .described
            .borrow_mut()
            .retain(|id, _| live_calls.contains(id));
        calls
            .diffs
            .borrow_mut()
            .retain(|id, _| live_calls.contains(id));
        calls.opened_requests.retain(|id| live_calls.contains(id));
        calls.shown_whole.retain(|id| live_calls.contains(id));
    }

    /// Looks up what a call refers to: the command it stopped, the subagent it messaged, the
    /// skill it loaded.
    fn referred(&self, tool_call: &ToolCall, reference: &Reference, cx: &App) -> Referred {
        let thread = self.thread.read(cx);
        let calls = || {
            thread
                .entries()
                .iter()
                .rev()
                .filter_map(|entry| match entry {
                    Entry::ToolCall(other) if other.id != tool_call.id => Some(other),
                    _ => None,
                })
        };
        // An agent names what it left running at its answer's start; a long output is no such.
        let names = |other: &ToolCall, id: &str| {
            other.task_id.as_deref() == Some(id)
                || other
                    .text
                    .iter()
                    .any(|text| text.len() < 4_096 && text.contains(id))
        };
        match reference {
            Reference::Task { id, command } => {
                let folder = self.store.read(cx).thread_folder(self.thread_id);
                let started = calls().find(|other| {
                    // The call that left it running, not another that asked after it.
                    names(other, id)
                        && (matches!(other.kind, acp::ToolKind::Execute)
                            || tool_calls::is_subagent(other)
                            || tool_calls::command_from_input(other).is_some())
                });
                let Some(started) = started else {
                    return Referred {
                        command: command.clone(),
                        ..Default::default()
                    };
                };
                let ran_for = tool_call
                    .started_at
                    .zip(started.started_at)
                    .and_then(|(stopped, started)| stopped.duration_since(started).ok())
                    .filter(|ran| ran.as_secs() > 0);
                if let ToolCallKind::Subagent(subagent) = ToolCallKind::of(started) {
                    return Referred {
                        agent: Some(subagent.description),
                        ran_for,
                        ..Default::default()
                    };
                }
                Referred {
                    command: commands::command(started, folder.as_deref())
                        .map(|command| command.first_line().to_string())
                        .or_else(|| tool_calls::command_from_input(started))
                        .or_else(|| command.clone()),
                    ran_for,
                    last_line: self
                        .terminal_last_line(started, cx)
                        .map(|line| line.to_string()),
                    ..Default::default()
                }
            }
            Reference::Agent(to) => Referred {
                agent: calls().find_map(|other| match ToolCallKind::of(other) {
                    ToolCallKind::Subagent(subagent)
                        if names(other, to) || subagent.description == *to =>
                    {
                        Some(subagent.description)
                    }
                    _ => None,
                }),
                ..Default::default()
            },
            Reference::Skill(name) => Referred {
                skill: thread
                    .state
                    .available_commands
                    .iter()
                    .find(|command| command.name.trim_start_matches(['/', '$']) == name)
                    .map(|command| command.description.trim().to_string())
                    .filter(|description| !description.is_empty()),
                ..Default::default()
            },
        }
    }

    /// The Markdown a call's text `part` is drawn from, up to where Show All goes on.
    pub(super) fn described_markdown(&self, tool_call: &ToolCall, part: usize) -> String {
        let mut text = tool_calls::markdown_source(tool_call, part);
        if !self.described_calls.shown_whole.contains(&tool_call.id)
            && let Some(end) = cut_at(&text, MARKDOWN_SHOWN)
        {
            text.truncate(end);
        }
        text
    }

    /// Whether a call's Markdown is cut, so its card ends in Show All.
    pub(super) fn is_markdown_cut(&self, tool_call: &ToolCall, part: usize) -> bool {
        !self.described_calls.shown_whole.contains(&tool_call.id)
            // A shorter text was never cut, which saves reading it again on each frame.
            && tool_call
                .text
                .get(part)
                .is_some_and(|text| text.len() > MARKDOWN_SHOWN)
            && cut_at(&tool_calls::markdown_source(tool_call, part), MARKDOWN_SHOWN).is_some()
    }

    pub(super) fn show_whole_answer(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(Entry::ToolCall(tool_call)) = self.thread.read(cx).entries().get(index).cloned()
        else {
            return;
        };
        self.hold_scroll_for_toggle();
        self.described_calls
            .shown_whole
            .insert(tool_call.id.clone());
        self.sync_described_markdown(index, &tool_call, cx);
        self.remeasure_entry(index);
        cx.notify();
    }

    /// Unfolds or folds what an MCP call asked for, at the foot of its card.
    pub(super) fn toggle_request(
        &mut self,
        index: usize,
        tool_call_id: acp::ToolCallId,
        cx: &mut Context<Self>,
    ) {
        self.hold_scroll_for_toggle();
        let closing = self.described_calls.opened_requests.remove(&tool_call_id);
        if !closing {
            self.described_calls
                .opened_requests
                .insert(tool_call_id.clone());
        }
        self.note_toggle(request_motion_key(&tool_call_id), closing, Some(index), cx);
        self.remeasure_entry(index);
        cx.notify();
    }
}

/// Where to cut a text longer than `most`: after a paragraph, so no block is torn, or else
/// after a line. `None` for one that fits.
fn cut_at(text: &str, most: usize) -> Option<usize> {
    if text.len() <= most {
        return None;
    }
    let mut end = most;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let shown = &text[..end];
    Some(
        shown
            .rfind("\n\n")
            .or_else(|| shown.rfind('\n'))
            .filter(|end| *end > most / 2)
            .unwrap_or(end),
    )
}

#[cfg(test)]
mod tests {
    use super::cut_at;

    #[test]
    fn a_long_text_is_cut_between_paragraphs() {
        assert_eq!(cut_at("short", 10), None);
        assert_eq!(cut_at("one two\n\nthree four", 12), Some(7));
        assert_eq!(cut_at("one two\nthree four", 12), Some(7));
        assert_eq!(cut_at("ééééééé", 5), Some(4));
    }
}
