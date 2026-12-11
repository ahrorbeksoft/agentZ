//! Keeping the conversation's rows and their parsed markdown in step with the thread's
//! entries as they arrive and change, so the list only remeasures what changed.

use std::borrow::Cow;

use agentz_protocol::terminal::TerminalKey;
use agentz_protocol::thread::{Entry, TurnOutcome, trim_message_text, without_handoff};
use gpui::{App, Context};
use markdown::{Markdown, MarkdownOptions};
use ui::prelude::*;

use crate::attachment_image::{MessagePiece, message_pieces};
use crate::terminal_element::TerminalMode;
use crate::terminal_entity::Terminal;
use crate::terminal_view::TerminalView;
use crate::tool_calls::ToolCallKind;

use super::rendered_markdown::as_code_block;
use super::tool_call::is_plan;
use super::{AgentView, MarkdownKey, RAW_INPUT_PART, timeline};

/// The most lines of a command's terminal a tool call shows.
const TOOL_TERMINAL_MAX_LINES: usize = 16;

impl AgentView {
    /// Keeps a markdown entity per message so streamed text is appended instead of reparsed.
    /// Follows the thread's entries, redoing only those whose revision changed: their
    /// markdown, and the list's rows, which are measured again.
    pub(super) fn sync_entries(&mut self, cx: &mut Context<Self>) {
        let revisions = self.thread.read(cx).entry_revisions().to_vec();
        let entry_count = revisions.len();
        if entry_count < self.synced_revisions.len() {
            self.synced_revisions.truncate(entry_count);
            self.opened_turns.clear();
            self.opened_groups.clear();
            self.delegated_subthreads
                .retain(|index, _| *index < entry_count);
        }
        let mut changed = Vec::new();
        for (index, revision) in revisions.iter().enumerate() {
            if self.synced_revisions.get(index) == Some(revision) {
                continue;
            }
            let Some(entry) = self.thread.read(cx).entries().get(index).cloned() else {
                continue;
            };
            changed.push(index);
            self.sync_entry(index, &entry, cx);
        }
        self.synced_revisions = revisions;
        self.drop_stale_edit(cx);
        if !changed.is_empty() {
            self.sync_delegated_summaries(cx);
        }
        self.lay_out_rows(&changed, cx);
        self.sync_subagent_threads(cx);
    }

    /// Lays the conversation's rows out again, as the thread or what the user opened changed,
    /// and has the list redo only the rows that changed: those between the rows that stayed,
    /// and those drawing the `changed` entries.
    pub(super) fn lay_out_rows(&mut self, changed: &[usize], cx: &mut Context<Self>) {
        let app: &App = cx;
        let thread = self.thread.read(app);
        let turn_ends: Vec<(usize, usize)> = thread
            .state
            .finished_turns
            .iter()
            .enumerate()
            .filter(|(_, turn)| {
                matches!(
                    turn.outcome,
                    TurnOutcome::Refused | TurnOutcome::OutputLimit
                )
            })
            .map(|(record, turn)| (record, turn.entries_end))
            .collect();
        let agent_updates: Vec<usize> = thread
            .state
            .agent_updates
            .iter()
            .map(|update| update.entry)
            .collect();
        let steers = thread.steered_messages();
        let model_changes = thread.model_change_entries();
        let timeline = timeline::lay_out(&timeline::Inputs {
            entries: thread.entries(),
            is_working: thread.is_working(),
            thinks: self.thinks(app),
            shows_thoughts: self.shows_thoughts,
            keeps: &|index| self.awaits_confirmation(index, app),
            opened_turns: &self.opened_turns,
            opened_groups: &self.opened_groups,
            turn_ends: &turn_ends,
            agent_updates: &agent_updates,
            steers: &steers,
            model_changes: &model_changes,
        });
        self.laid_out_thinking = self.thinks(cx);
        let old = std::mem::replace(&mut self.rows, timeline.rows);
        self.entry_rows = timeline.entry_rows;
        let new = &self.rows;
        let kept_before = old
            .iter()
            .zip(new)
            .take_while(|(old, new)| old == new)
            .count();
        let most_after = old.len().min(new.len()) - kept_before;
        let kept_after = old
            .iter()
            .rev()
            .zip(new.iter().rev())
            .take(most_after)
            .take_while(|(old, new)| old == new)
            .count();
        if kept_before + kept_after < old.len().max(new.len()) {
            self.list_state.splice(
                kept_before..old.len() - kept_after,
                new.len() - kept_before - kept_after,
            );
        }
        for &entry in changed {
            self.remeasure_entry(entry);
        }
        // The head and tail follow the thread's state.
        self.list_state.remeasure_items(0..1);
        self.remeasure_tail();
        self.sync_subagent_threads(cx);
    }

    /// Whether something is at work with nothing to show for it, for t3code's thinking row. The
    /// compaction's divider says it's working meanwhile, as in Zed; subthreads still working
    /// after the turn keep it going.
    fn thinks(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        if thread.is_working() {
            thread.state.permission_requests.is_empty() && !thread.is_compacting()
        } else {
            self.subthreads_at_work(cx).is_some()
        }
    }

    /// Lays the rows out again when the thinking row comes or goes with the subthreads, which
    /// the thread doesn't hear of.
    pub(super) fn sync_thinking(&mut self, cx: &mut Context<Self>) {
        if self.thinks(cx) != self.laid_out_thinking {
            self.lay_out_rows(&[], cx);
        }
    }

    /// Keeps the conversation where it is while something in it opens or closes. Following
    /// the end would hold the bottom still, so an opening fold pushed what's above it up, the
    /// fold's head with it, where it should open downward. Following picks up again once the
    /// conversation is back at its end.
    pub(super) fn hold_scroll_for_toggle(&self) {
        self.list_state.pause_following_tail();
    }

    /// Has the list measure the row drawing `entry` again.
    pub(super) fn remeasure_entry(&self, entry: usize) {
        if let Some(&row) = self.entry_rows.get(entry) {
            self.list_state.remeasure_items(row..row + 1);
        }
    }

    pub(super) fn remeasure_tail(&self) {
        if let Some(tail) = self.rows.len().checked_sub(1) {
            self.list_state.remeasure_items(tail..tail + 1);
        }
    }

    /// The row drawing `entry`, or the one it's folded under.
    pub(super) fn entry_row(&self, entry: usize) -> usize {
        self.entry_rows.get(entry).copied().unwrap_or(0)
    }

    fn sync_entry(&mut self, index: usize, entry: &Entry, cx: &mut Context<Self>) {
        {
            self.delegated_subthreads.remove(&index);
            match entry {
                // An agent may replay a continued thread's first message with what it brought.
                // Its images show where they are in it, as the composer's chips.
                Entry::UserMessage(text) => {
                    self.sync_markdown((index, 0), trim_message_text(without_handoff(text)), cx);
                }
                Entry::AgentMessage(text) => {
                    for (part, piece) in message_pieces(text).into_iter().enumerate() {
                        if let MessagePiece::Text(text) = piece {
                            self.sync_markdown((index, part), text, cx);
                        }
                    }
                }
                Entry::AgentThought(text) => {
                    self.sync_markdown((index, 0), text, cx);
                }
                Entry::ToolCall(tool_call) => {
                    // A subagent's text is its report and a plan to approve is the plan, both
                    // written in markdown.
                    let kind = ToolCallKind::of(tool_call);
                    let subthreads = kind.delegated_subthreads();
                    if !subthreads.is_empty() {
                        self.delegated_subthreads.insert(index, subthreads);
                        // A call right after another's joins its card, drawn at the first.
                        if let Some(batch) = self.delegation_batch(index) {
                            for entry in batch {
                                self.remeasure_entry(entry);
                            }
                        }
                    }
                    let is_markdown =
                        is_plan(tool_call) || matches!(kind, ToolCallKind::Subagent(_));
                    for (part, text) in tool_call.text.iter().enumerate() {
                        let text = if is_markdown {
                            Cow::Borrowed(text.as_str())
                        } else {
                            as_code_block(text)
                        };
                        self.sync_markdown((index, part + 1), &text, cx);
                    }
                    if let Some(raw_input) = &tool_call.raw_input {
                        self.sync_markdown((index, RAW_INPUT_PART), raw_input, cx);
                    }
                    for terminal_id in &tool_call.terminals {
                        if !self.tool_terminals.contains_key(terminal_id) {
                            let terminal = Terminal::shared(
                                &self.client,
                                TerminalKey::Agent {
                                    thread_id: self.thread_id,
                                    terminal_id: terminal_id.clone(),
                                },
                                cx,
                            );
                            let view = cx.new(|cx| {
                                TerminalView::new(
                                    terminal,
                                    TerminalMode::Inline {
                                        max_lines: TOOL_TERMINAL_MAX_LINES,
                                    },
                                    cx,
                                )
                            });
                            self.tool_terminals.insert(terminal_id.clone(), view);
                        }
                    }
                }
                Entry::Compaction(compaction) => {
                    self.sync_markdown((index, 1), &compaction.summary, cx);
                    if let Some(error) = &compaction.error {
                        self.sync_markdown((index, 2), error, cx);
                    }
                }
                Entry::Plan => {}
            }
        }
    }

    pub(super) fn sync_markdown(&mut self, key: MarkdownKey, text: &str, cx: &mut Context<Self>) {
        match self.markdowns.get(&key) {
            Some(markdown) => {
                // Streamed text only grows, so most changes are an append.
                let appended = {
                    let source = markdown.read(cx).source();
                    if source == text {
                        return;
                    }
                    text.strip_prefix(source.as_ref()).map(str::to_string)
                };
                markdown.update(cx, |markdown, cx| match appended {
                    Some(appended) => markdown.append(&appended, cx),
                    None => markdown.replace(text.to_string(), cx),
                });
            }
            None => {
                let markdown = cx.new(|cx| {
                    Markdown::new_with_options(
                        text.to_string().into(),
                        None,
                        None,
                        MarkdownOptions {
                            render_mermaid_diagrams: true,
                            ..Default::default()
                        },
                        cx,
                    )
                });
                // Markdown parses in the background, so the list may measure the row before
                // there's any text to show. A row measured above the view keeps that height
                // until it's drawn, and the conversation jumps as it scrolls into view.
                let entry = key.0;
                self._markdown_subscriptions.push(cx.observe(
                    &markdown,
                    move |this, markdown, cx| {
                        this.remeasure_entry(entry);
                        if this
                            .find
                            .as_ref()
                            .is_some_and(|find| find.unparsed.contains(&key))
                            && !markdown.read(cx).is_parsing()
                        {
                            this.schedule_find_rescan(cx);
                        }
                    },
                ));
                self.markdowns.insert(key, markdown);
            }
        }
    }
}
