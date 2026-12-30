//! Keeping the conversation's rows and their parsed markdown in step with the thread's
//! entries as they arrive and change, so the list only remeasures what changed.

use std::borrow::Cow;
use std::rc::Rc;
use std::time::Duration;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::terminal::TerminalKey;
use agentz_protocol::thread::{Entry, FileDiff, TurnOutcome, trim_message_text, without_handoff};
use collections::HashSet;
use gpui::{App, Context, WeakEntity};
use markdown::{Markdown, MarkdownOptions};
use ui::prelude::*;
use util::ResultExt as _;

use crate::attachment_image::{MessagePiece, message_pieces};
use crate::elicitation_card::asks_own_questions;
use crate::terminal_element::TerminalMode;
use crate::terminal_entity::Terminal;
use crate::terminal_view::TerminalView;
use crate::tool_calls::{Block, ToolCallKind};

use super::rendered_markdown::{as_code_block, as_streaming_code_block};
use super::tool_call::is_plan;
use super::workflow_card::ShownWorkflow;
use super::{AgentView, MarkdownKey, PendingMarkdownAppend, timeline};

/// The most lines of a command's terminal a tool call shows.
const TOOL_TERMINAL_MAX_LINES: usize = 16;
/// How long streaming chunks collect before markdown copies and reparses their growing text.
pub(super) const MARKDOWN_APPEND_DELAY: Duration = Duration::from_millis(80);

/// Who wrote a conversation's text, which decides how it's read: what the user typed keeps its
/// punctuation, and only an agent writes formulas.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum WrittenBy {
    User,
    Agent,
    Tool,
}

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
            self.workflows.retain(|index, _| *index < entry_count);
            self.workflow_phases
                .retain(|(index, _), _| *index < entry_count);
            self.markdown_keys_by_entry
                .retain(|index, _| *index < entry_count);
            // A message that takes a removed one's place starts as any does.
            self.expanded_messages.retain(|index| *index < entry_count);
            self.expanded_compactions
                .retain(|index| *index < entry_count);
            self.found_message_scrolls
                .retain(|index, _| *index < entry_count);
            let live_calls: HashSet<_> = self
                .thread
                .read(cx)
                .entries()
                .iter()
                .filter_map(|entry| match entry {
                    Entry::ToolCall(tool_call) => Some(tool_call.id.clone()),
                    _ => None,
                })
                .collect();
            self.tool_diff_stats.retain(|id, _| live_calls.contains(id));
            self.keep_described_calls(&live_calls);
        }
        if self.synced_revisions != revisions {
            self.forget_referring_calls();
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
            self.forget_step_height(index);
            self.sync_entry(index, &entry, cx);
        }
        let setup_message = self.sync_setup_message(cx);
        let live_markdowns: HashSet<MarkdownKey> = self
            .markdown_keys_by_entry
            .values()
            .flatten()
            .copied()
            .chain(setup_message)
            .collect();
        self.markdowns.retain(|key, _| live_markdowns.contains(key));
        self.markdown_subscriptions
            .retain(|key, _| live_markdowns.contains(key));
        self.pending_markdown_appends
            .retain(|key, _| live_markdowns.contains(key));
        self.synced_revisions = revisions;
        self.drop_stale_edit(cx);
        if !changed.is_empty() {
            self.forget_referring_calls();
            self.sync_live_lines(cx);
        }
        self.lay_out_rows(&changed, cx);
    }

    /// Lays the conversation's rows out again, as the thread or what the user opened changed,
    /// and has the list redo only the rows that changed: those between the rows that stayed,
    /// and those drawing the `changed` entries.
    pub(super) fn lay_out_rows(&mut self, changed: &[usize], cx: &mut Context<Self>) {
        self.synced_moves = self.moved_marks(cx);
        let timeline = self.timeline(&self.opened_turns, cx);
        self.laid_out_thinking = self.thinks(cx);
        self.note_shown_failure(cx);
        // Older entries fetched while the top is in view come in above it: what was the
        // first entry stays where it was rather than the oldest fetched taking its place.
        let first_loaded = self.thread.read(cx).first_loaded();
        let was_first = self.laid_out_first_loaded;
        let keep_in_view = (first_loaded < was_first
            && !self.list_state.is_following_tail()
            && self.list_state.logical_scroll_top().item_ix <= self.entry_row(was_first))
        .then_some(was_first);
        self.laid_out_first_loaded = first_loaded;
        self.rows_revision += 1;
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
        if let Some(entry) = keep_in_view {
            self.list_state.scroll_to(gpui::ListOffset {
                item_ix: self.entry_row(entry),
                offset_in_item: px(0.),
            });
        }
        if let Some(turn) = self.turn_to_reveal
            && turn >= first_loaded
        {
            self.turn_to_reveal = None;
            self.scroll_to_turn(turn, cx);
        }
        for &entry in changed {
            self.remeasure_entry(entry);
        }
        // A reply whose footer moved to the end of its turn, or came back, draws without it,
        // or with it.
        let moved_footers = |rows: &[timeline::Row]| -> HashSet<usize> {
            rows.iter()
                .filter_map(|row| match row {
                    timeline::Row::ReplyFooter(reply) => Some(*reply),
                    _ => None,
                })
                .collect()
        };
        for reply in moved_footers(&old).symmetric_difference(&moved_footers(&self.rows)) {
            self.remeasure_entry(*reply);
        }
        // The head and tail follow the thread's state.
        self.list_state.remeasure_items(0..1);
        self.remeasure_tail();
        self.sync_subagent_threads(cx);
    }

    /// The conversation's rows with `opened_turns` open.
    pub(super) fn timeline(&self, opened_turns: &HashSet<usize>, app: &App) -> timeline::Timeline {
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
        let made_skill_marks: Vec<usize> = thread
            .state
            .made_skills
            .iter()
            .map(|made| made.entry)
            .collect();
        let mcp_sign_ins: Vec<usize> = thread
            .state
            .mcp_sign_in_cards
            .iter()
            .map(|card| card.entry)
            .collect();
        // A call a sign-in, secret or question card waits on keeps its own row, as an answered
        // question's does.
        let waiting_calls: HashSet<&str> = thread
            .state
            .mcp_sign_in_cards
            .iter()
            .filter(|card| card.waiting)
            .filter_map(|card| card.requested_by.as_deref())
            .chain(
                thread
                    .secret_requests()
                    .iter()
                    .filter(|request| request.is_pending())
                    .filter_map(|request| request.tool_call_id.as_ref().map(|id| id.0.as_ref())),
            )
            // The agent's own questions: their call has no row of its words while the card asks,
            // the running turn's live line included.
            .chain(
                thread
                    .state
                    .elicitations
                    .iter()
                    .filter(|elicitation| asks_own_questions(elicitation))
                    .filter_map(|elicitation| elicitation.tool_call_id().map(|id| id.0.as_ref())),
            )
            .collect();
        let entries = thread.entries();
        let steers = thread.steered_messages();
        let model_changes = thread.model_change_entries();
        timeline::lay_out(&timeline::Inputs {
            entries,
            first_loaded: thread.first_loaded(),
            is_working: thread.is_working(),
            thinks: self.thinks(app),
            shows_thoughts: self.shows_thoughts,
            keeps: &|index| {
                self.awaits_confirmation(index, app)
                    || matches!(&entries[index], Entry::ToolCall(call) if waiting_calls.contains(call.id.0.as_ref()))
            },
            opened_turns,
            opened_groups: &self.opened_groups,
            turn_ends: &turn_ends,
            failed_turns: &self.shown_failures(app),
            agent_updates: &agent_updates,
            made_skill_marks: &made_skill_marks,
            moves: &self.synced_moves,
            mcp_sign_ins: &mcp_sign_ins,
            steers: &steers,
            model_changes: &model_changes,
        })
    }

    /// Whether something is at work with nothing to show for it, for t3code's thinking row. The
    /// compaction's divider says it's working meanwhile, as in Zed; subthreads still working
    /// after the turn keep it going.
    fn thinks(&self, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        if thread.is_working() {
            thread.state.permission_requests.is_empty()
                && !thread.is_compacting()
                // A waiting sign-in or secret card stands in for it.
                && !thread
                    .state
                    .mcp_sign_in_cards
                    .iter()
                    .any(|card| card.waiting)
                && !thread
                    .secret_requests()
                    .iter()
                    .any(|request| request.is_pending())
                // So does a form or a page to open, and a change to allow: the agent waits for
                // the user.
                && !thread.state.elicitations.iter().any(|elicitation| {
                    !elicitation.opened
                        && matches!(
                            elicitation.request.scope(),
                            acp::ElicitationScope::Session(_)
                        )
                })
                && !thread
                    .state
                    .setup_cards
                    .iter()
                    .any(|card| card.outcome.is_none())
        } else {
            self.subthreads_at_work(cx).is_some()
        }
    }

    /// Lays the rows out again when the thinking row comes or goes with the subthreads, or a
    /// failed turn's box with the limit notice, which the thread doesn't hear of.
    pub(super) fn sync_thinking(&mut self, cx: &mut Context<Self>) {
        if self.failure_changed(cx) || self.thinks(cx) != self.laid_out_thinking {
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
        } else {
            // A message whose workspace is still being made has no entry yet, and shows in
            // the tail.
            self.remeasure_tail();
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
            let mut keys = Vec::new();
            macro_rules! sync_markdown {
                ($key:expr, $text:expr) => {{
                    keys.push($key);
                    self.sync_markdown($key, $text, cx);
                }};
            }
            macro_rules! sync_written {
                ($key:expr, $text:expr) => {{
                    keys.push($key);
                    self.sync_markdown_as($key, $text, WrittenBy::Agent, cx);
                }};
            }
            self.delegated_subthreads.remove(&index);
            self.workflows.remove(&index);
            match entry {
                // An agent may replay a continued thread's first message with what it brought.
                // Its images show where they are in it, as the composer's chips.
                Entry::UserMessage(text) => {
                    keys.push((index, 0));
                    self.sync_markdown_as(
                        (index, 0),
                        trim_message_text(without_handoff(text)),
                        WrittenBy::User,
                        cx,
                    );
                }
                Entry::AgentMessage(text) => {
                    self.note_named_files(text, cx);
                    for (part, piece) in message_pieces(text).into_iter().enumerate() {
                        if let MessagePiece::Text(text) = piece {
                            sync_written!((index, part), text);
                        }
                    }
                }
                Entry::AgentThought(text) => {
                    sync_written!((index, 0), text);
                }
                Entry::ToolCall(tool_call) => {
                    self.forget_described_call(&tool_call.id);
                    // A diff whose text a window left out has its counts with it.
                    let elided_lines = self
                        .thread
                        .read(cx)
                        .elided(index)
                        .map(|elided| elided.diff_lines.clone())
                        .filter(|lines| !lines.is_empty());
                    let lines = match elided_lines {
                        Some(lines) => lines,
                        None => tool_call.diffs.iter().map(FileDiff::line_counts).collect(),
                    };
                    self.tool_diff_stats.insert(
                        tool_call.id.clone(),
                        lines.into_iter().fold(
                            (0, 0),
                            |(added, removed), (more_added, more_removed)| {
                                (added + more_added, removed + more_removed)
                            },
                        ),
                    );
                    if self.shown_sent.contains(&tool_call.id) {
                        let json = format!(
                            "```json\n{}\n```",
                            super::tool_call_block::sent_json(tool_call)
                        );
                        sync_markdown!((index, super::SENT_PART), &json);
                    }
                    // A subagent's text is its report and a plan to approve is the plan, both
                    // written in markdown.
                    let kind = ToolCallKind::of(tool_call);
                    if let Some(workflow) = crate::tool_calls::Workflow::of(tool_call) {
                        let shown = ShownWorkflow {
                            subthreads: self.workflow_subthreads(&tool_call.id, cx),
                            call: tool_call.id.clone(),
                            workflow: Rc::new(workflow),
                        };
                        self.workflows.insert(index, shown);
                    }
                    let subthreads = kind.delegated_subthreads();
                    if !subthreads.is_empty() {
                        self.delegated_subthreads.insert(index, subthreads);
                        // A call right after another's joins its card, drawn at the first.
                        if let Some(batch) = self.delegation_batch(index, cx) {
                            for entry in batch {
                                self.remeasure_entry(entry);
                            }
                        }
                    }
                    let is_markdown =
                        is_plan(tool_call) || matches!(kind, ToolCallKind::Subagent(_));
                    // A command's output as printed, without each agent's wrapping.
                    let is_command = matches!(tool_call.kind, acp::ToolKind::Execute)
                        && !is_markdown
                        && !crate::tool_calls::is_mcp_command(tool_call)
                        && crate::tool_calls::commands::read_lines(tool_call).is_none();
                    let described = self.described_call(tool_call, cx);
                    let is_drawn = |part: usize| {
                        described.as_ref().is_some_and(|call| {
                            call.blocks.iter().any(
                                |block| matches!(block, Block::Markdown(drawn) if *drawn == part),
                            )
                        })
                    };
                    for (part, text) in tool_call.text.iter().enumerate() {
                        if is_drawn(part) {
                            keys.push((index, part + 1));
                            continue;
                        }
                        let cleaned;
                        let text = if is_command {
                            cleaned = crate::tool_calls::commands::shown_output(text);
                            &cleaned
                        } else {
                            text
                        };
                        let text = if is_markdown {
                            Cow::Borrowed(text.as_str())
                        } else if tool_call.is_running() {
                            as_streaming_code_block(text)
                        } else {
                            as_code_block(text)
                        };
                        if is_plan(tool_call) {
                            sync_written!((index, part + 1), &text);
                        } else {
                            sync_markdown!((index, part + 1), &text);
                        }
                    }
                    self.sync_described_markdown(index, tool_call, cx);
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
                            let is_kept = self.is_kept;
                            let view = cx.new(|cx| {
                                let mut view = TerminalView::new(
                                    terminal,
                                    TerminalMode::Inline {
                                        max_lines: TOOL_TERMINAL_MAX_LINES,
                                    },
                                    cx,
                                );
                                // A kept view's terminals don't stream until it's shown.
                                view.set_hidden(is_kept, cx);
                                view
                            });
                            self.tool_terminals.insert(terminal_id.clone(), view);
                        }
                    }
                }
                Entry::Compaction(compaction) => {
                    sync_written!((index, 1), &compaction.summary);
                    if let Some(error) = &compaction.error {
                        sync_markdown!((index, 2), error);
                    }
                }
                Entry::Plan | Entry::Unloaded => {}
            }
            self.markdown_keys_by_entry.insert(index, keys);
        }
    }

    /// Coalesces streaming chunks into one append. `appended` is the whole suffix after the
    /// markdown's flushed source, so a chunk that arrives while another waits replaces it.
    fn defer_markdown_append(
        &mut self,
        key: MarkdownKey,
        appended: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(pending) = self.pending_markdown_appends.get_mut(&key) {
            pending.text = appended;
            return;
        }
        let flush = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MARKDOWN_APPEND_DELAY).await;
            this.update(cx, |this, cx| this.flush_markdown_append(key, cx))
                .log_err();
        });
        self.pending_markdown_appends.insert(
            key,
            PendingMarkdownAppend {
                text: appended,
                _flush: flush,
            },
        );
    }

    fn flush_markdown_append(&mut self, key: MarkdownKey, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_markdown_appends.remove(&key) else {
            return;
        };
        if let Some(markdown) = self.markdowns.get(&key) {
            markdown.update(cx, |markdown, cx| markdown.append(&pending.text, cx));
        }
    }

    pub(super) fn sync_markdown(&mut self, key: MarkdownKey, text: &str, cx: &mut Context<Self>) {
        self.sync_markdown_as(key, text, WrittenBy::Tool, cx);
    }

    pub(super) fn sync_markdown_as(
        &mut self,
        key: MarkdownKey,
        text: &str,
        written_by: WrittenBy,
        cx: &mut Context<Self>,
    ) {
        let plain_punctuation = written_by == WrittenBy::User;
        let formulas = written_by == WrittenBy::Agent;
        if self.markdowns.get(&key).is_some_and(|markdown| {
            let options = markdown.read(cx).options();
            options.plain_punctuation != plain_punctuation || options.formulas != formulas
        }) {
            self.markdowns.remove(&key);
            self.markdown_subscriptions.remove(&key);
            self.pending_markdown_appends.remove(&key);
        }
        match self.markdowns.get(&key) {
            Some(markdown) => {
                // Streamed text only grows, so most changes are an append.
                let appended = {
                    let source = markdown.read(cx).source();
                    if source == text {
                        self.pending_markdown_appends.remove(&key);
                        return;
                    }
                    text.strip_prefix(source.as_ref()).map(str::to_string)
                };
                match appended {
                    Some(appended) => self.defer_markdown_append(key, appended, cx),
                    None => {
                        self.pending_markdown_appends.remove(&key);
                        markdown.update(cx, |markdown, cx| markdown.replace(text.to_string(), cx));
                    }
                }
            }
            None => {
                let markdown = cx.new(|cx| {
                    Markdown::new_with_options(
                        text.to_string().into(),
                        None,
                        None,
                        MarkdownOptions {
                            plain_punctuation,
                            formulas,
                            render_mermaid_diagrams: true,
                            // Folded turns, collapsed tool output and rows outside the
                            // virtual list don't lay this out, so they don't parse.
                            defer_parsing: true,
                            ..Default::default()
                        },
                        cx,
                    )
                });
                // Markdown parses in the background, so the list may measure the row before
                // there's any text to show. A row measured above the view keeps that height
                // until it's drawn, and the conversation jumps as it scrolls into view.
                let entry = key.0;
                let subscription = cx.observe(&markdown, move |this, markdown, cx| {
                    this.remeasure_entry(entry);
                    if this
                        .find
                        .as_ref()
                        .is_some_and(|find| find.unparsed.contains(&key))
                        && !markdown.read(cx).is_parsing()
                    {
                        this.schedule_find_rescan(cx);
                    }
                });
                self.markdown_subscriptions.insert(key, subscription);
                self.markdowns.insert(key, markdown);
            }
        }
    }
}

/// Measures and draws an entry's row again. The list is laying its rows out, so it's after that.
pub(super) fn remeasure_after_layout(view: WeakEntity<AgentView>, entry: usize, cx: &mut App) {
    cx.defer(move |cx| {
        view.update(cx, |view, cx| {
            view.remeasure_entry(entry);
            cx.notify();
        })
        .log_err();
    });
}
