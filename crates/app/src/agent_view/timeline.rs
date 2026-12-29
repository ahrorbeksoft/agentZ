//! The conversation's rows, derived from a thread's entries as t3code's `MessagesTimeline`
//! derives its rows (`design/thread-timeline/decisions.md`): each turn with work is headed by
//! its working row and, once it ends, folds under "Worked for …" over its reply, and what it
//! did after each message sent into it folds under "Continued for …" below that message; each
//! run of work between two messages is one row that opens to its steps. A folded turn or a run
//! is a single row of the list, so the list never lays out the entries it hides.

mod fold_replies;

use std::ops::Range;

use agentz_protocol::thread::Entry;
use collections::{HashMap, HashSet};

use self::fold_replies::Reply;
use super::is_work;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Row {
    /// The space above the first entry.
    Head,
    /// The entries not fetched yet, above those that are: shown, it fetches them
    /// (`thread_entity::window`).
    Older,
    /// An entry with a row of its own: a message, a lone tool call or thought, a card.
    Entry(usize),
    /// The line heading a turn: t3code's working row while it runs, then its turn fold.
    TurnHead(TurnHead),
    /// A run of work between two messages: t3code's work group.
    Group(Group),
    /// A finished turn's footer under its last entry, by the turn's reply, when work or the line
    /// saying how the turn ended came after the reply: Zed puts a turn's controls after its last
    /// entry, and under the reply they sat above that work. Otherwise the reply's own row draws
    /// it.
    ReplyFooter(usize),
    /// How a turn ended when the agent refused, stopped at its output limit or failed, by its
    /// record in `finished_turns`: a row right where the reply stopped, over its footer.
    TurnEnd(usize),
    /// Where the agent was updated, by its mark in `agent_updates`: a divider.
    AgentUpdate(usize),
    /// A skill the agent left in its account's folder during the turn, by its notice in
    /// `made_skills` (design/skills-sharing topic 2 B): a card offering Add to agentZ.
    MadeSkill(usize),
    /// Where the thread came from another machine, by its index in the thread's moves.
    Moved(usize),
    /// A server's sign-in card, by its index in `mcp_sign_in_cards`, after the row its
    /// entry draws in.
    McpSignIn(usize),
    /// Where the user changed the model or effort mid-turn, before this entry: a divider.
    ModelChange(usize),
    /// "Thinking" at the end of a running turn that has nothing else to show for now.
    Thinking,
    /// What follows the entries: requests waiting on the user and where the thread went on.
    Tail,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct TurnHead {
    /// The turn's first entry, after its message: the turn opens and folds by it.
    pub start: usize,
    /// The entries the fold hides, folded: those before the reply.
    pub folds: Range<usize>,
    pub is_running: bool,
    pub is_open: bool,
    pub kind: HeadKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum HeadKind {
    /// The turn's own head: "Working for …", then "Worked for …" for the whole turn.
    Turn,
    /// What the turn did after a message sent into it, which `start` follows (t3code's steer
    /// segment, "Continued for …"): until the next such message, by its entry, or the turn's
    /// end.
    Continued { next_steer: Option<usize> },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Group {
    /// From the run's first step to its last; a plan's marker between them draws nothing.
    pub entries: Range<usize>,
    pub is_open: bool,
    /// The running turn's last run while a call in it runs or it thinks: it shows its latest
    /// step as a live line.
    pub is_live: bool,
}

pub(super) struct Timeline {
    pub rows: Vec<Row>,
    /// The row each entry is drawn in, or folded under.
    pub entry_rows: Vec<usize>,
}

pub(super) struct Inputs<'a> {
    pub entries: &'a [Entry],
    /// The first entry fetched: those before it are drawn by [`Row::Older`].
    pub first_loaded: usize,
    pub is_working: bool,
    /// Something is at work with nothing to show for it yet, unless the turn's last run or
    /// the message being written shows it: t3code's thinking row.
    pub thinks: bool,
    /// Settings › Threads' "Show thinking": off, thoughts draw no row, as the plan's marker.
    pub shows_thoughts: bool,
    /// Which work entries stay in view on their own, never folded or grouped: those waiting
    /// on the user.
    pub keeps: &'a dyn Fn(usize) -> bool,
    pub opened_turns: &'a HashSet<usize>,
    pub opened_groups: &'a HashSet<usize>,
    /// The turns that end with a row of their own (refused, or at the output limit): each
    /// one's record, and the entries it ended at.
    pub turn_ends: &'a [(usize, usize)],
    /// The turns whose failure shows where their reply stopped, as `turn_ends`, in order. One
    /// retried stands before the entries its Retry brought.
    pub failed_turns: &'a [(usize, usize)],
    /// The entries before which the agent was updated, in order.
    pub agent_updates: &'a [usize],
    /// The entries each made-skill notice anchors after, by its index in `made_skills`.
    pub made_skill_marks: &'a [usize],
    /// How many entries the thread had at each of its moves.
    pub moves: &'a [usize],
    /// The entry each sign-in card in `mcp_sign_in_cards` follows, in card order.
    pub mcp_sign_ins: &'a [usize],
    /// The user messages sent into a turn while it ran, in order: they don't start a turn.
    pub steers: &'a [usize],
    /// Where the user changed the model or effort while a turn ran, by entry, in order.
    pub model_changes: &'a [usize],
}

pub(super) fn lay_out(inputs: &Inputs) -> Timeline {
    let mut layout = Layout {
        inputs,
        rows: vec![Row::Head],
        entry_rows: vec![0; inputs.entries.len()],
        turn_start: 0,
        last_footer: None,
    };
    let entries = inputs.entries;
    // A turn cut by what's fetched lays out from the first entry fetched.
    let mut turn_start = inputs.first_loaded.min(entries.len());
    if turn_start > 0 {
        layout.rows.push(Row::Older);
        for entry_row in &mut layout.entry_rows[..turn_start] {
            *entry_row = 1;
        }
    }
    loop {
        let turn_end = entries[turn_start..]
            .iter()
            .enumerate()
            .position(|(offset, entry)| {
                matches!(entry, Entry::UserMessage(_)) && !layout.is_steer(turn_start + offset)
            })
            .map_or(entries.len(), |offset| turn_start + offset);
        layout.turn_start = turn_start;
        layout.turn(turn_start, turn_end);
        layout.turn_ends(turn_start, turn_end);
        layout.reply_footer(turn_start, turn_end);
        layout.marks(turn_start, turn_end);
        if turn_end == entries.len() {
            break;
        }
        layout.own_row(turn_end);
        turn_start = turn_end + 1;
    }
    let last_row = layout
        .rows
        .iter()
        .rev()
        .find(|row| !matches!(row, Row::ModelChange(_)));
    let is_live = matches!(last_row, Some(Row::Group(group)) if group.is_live);
    let is_writing = matches!(entries.last(), Some(Entry::AgentMessage(_)))
        && layout.failure_at(entries.len()).is_none();
    if inputs.thinks && !is_live && !(inputs.is_working && is_writing) {
        layout.rows.push(Row::Thinking);
    }
    // A sign-in card's row follows the one its entry draws in — grouped or folded, the
    // card stays a row of its own in view; anchored at the end it sits before the tail.
    let mut placed: HashMap<usize, usize> = HashMap::default();
    for (card, entry) in inputs.mcp_sign_ins.iter().enumerate() {
        let at = if *entry < layout.entry_rows.len() {
            let anchor = layout.entry_rows[*entry];
            let placed = placed.entry(anchor).or_insert(0);
            *placed += 1;
            anchor + *placed
        } else {
            layout.rows.len()
        };
        layout.rows.insert(at, Row::McpSignIn(card));
        for entry_row in &mut layout.entry_rows {
            if *entry_row >= at {
                *entry_row += 1;
            }
        }
    }
    layout.rows.push(Row::Tail);
    Timeline {
        rows: layout.rows,
        entry_rows: layout.entry_rows,
    }
}

struct Layout<'a> {
    inputs: &'a Inputs<'a>,
    rows: Vec<Row>,
    entry_rows: Vec<usize>,
    /// The first entry of the turn being laid out.
    turn_start: usize,
    /// The last reply given a footer row.
    last_footer: Option<usize>,
}

impl Layout<'_> {
    fn turn(&mut self, start: usize, end: usize) {
        let entries = self.inputs.entries;
        let is_running = self.inputs.is_working && end == entries.len();
        self.failure(start);
        if is_running {
            self.rows.push(Row::TurnHead(TurnHead {
                start,
                folds: start..start,
                is_running: true,
                is_open: true,
                kind: HeadKind::Turn,
            }));
            self.itemize(start, end, true);
            return;
        }
        let reply = entries[start..end]
            .iter()
            .rposition(|entry| matches!(entry, Entry::AgentMessage(_)))
            .map(|offset| start + offset);
        let folds_end = reply.unwrap_or_else(|| self.last_run_start(start, end));
        if !(start..reply.unwrap_or(end)).any(|index| self.is_step(index)) {
            self.itemize(start, end, false);
            return;
        }
        // A message sent into the turn before it did anything doesn't split it, and messages
        // sent one after another split it once, after the last of them (t3code's
        // `steerSegments`).
        let first_output = (start..end)
            .find(|index| !self.is_steer(*index))
            .unwrap_or(end);
        let steers: Vec<usize> = (first_output..end)
            .filter(|index| self.is_steer(*index))
            .collect();
        let retained = fold_replies::retained_replies(&self.replies(start, end, &steers));
        let mut segment_start = start;
        for (segment, next_steer) in steers.iter().copied().map(Some).chain([None]).enumerate() {
            let segment_end = next_steer.unwrap_or(end);
            let hidden_end = segment_end.min(folds_end).max(segment_start);
            // The turn's head stays for the whole turn; each part after a message sent into it
            // folds on its own when it has work to fold.
            if segment == 0 || (segment_start..hidden_end).any(|index| self.is_step(index)) {
                let kind = if segment == 0 {
                    HeadKind::Turn
                } else {
                    HeadKind::Continued { next_steer }
                };
                self.fold(segment_start, hidden_end, kind, &retained);
                self.itemize(hidden_end, segment_end, false);
            } else {
                self.itemize(segment_start, segment_end, false);
            }
            if let Some(steer) = next_steer {
                if self.has_model_change(steer) {
                    self.rows.push(Row::ModelChange(steer));
                }
                self.own_row(steer);
                segment_start = steer + 1;
                self.failure(segment_start);
            }
        }
    }

    /// A fold's head over `start..end`, which hides the work and messages there but the
    /// replies it keeps in view, or shows them all once opened. A failure in it goes with the
    /// reply it stopped.
    fn fold(&mut self, start: usize, end: usize, kind: HeadKind, retained: &HashSet<usize>) {
        let is_open = self.inputs.opened_turns.contains(&start);
        let head = self.rows.len();
        self.rows.push(Row::TurnHead(TurnHead {
            start,
            folds: start..end,
            is_running: false,
            is_open,
            kind,
        }));
        if is_open {
            self.itemize(start, end, false);
            return;
        }
        for index in start..end {
            if self.folds(index) && !retained.contains(&index) {
                self.entry_rows[index] = head;
            } else {
                self.own_row(index);
                self.failure(index + 1);
            }
        }
    }

    /// The finished turn `start..end` as the fold's rules for replies read it, with the
    /// messages sent into it that split it (`steers`).
    fn replies(&self, start: usize, end: usize, steers: &[usize]) -> Vec<Reply<'_>> {
        let mut replies = Vec::new();
        for (index, entry) in self.inputs.entries[start..end].iter().enumerate() {
            let index = start + index;
            let reply = match entry {
                Entry::UserMessage(_) if steers.contains(&index) => Reply::Steer,
                Entry::UserMessage(_) => continue,
                // An empty reply says nothing.
                Entry::AgentMessage(text) if text.trim().is_empty() => continue,
                Entry::AgentMessage(text) => Reply::Agent { index, text },
                Entry::AgentThought(_) => Reply::Reasoning,
                Entry::ToolCall(tool_call) => Reply::of_tool_call(tool_call),
                Entry::Plan | Entry::Compaction(_) | Entry::Unloaded => Reply::OtherWork,
            };
            if matches!(reply, Reply::Steer) && matches!(replies.last(), Some(Reply::Steer)) {
                continue;
            }
            replies.push(reply);
        }
        replies
    }

    fn is_steer(&self, index: usize) -> bool {
        self.inputs.steers.binary_search(&index).is_ok()
    }

    fn has_model_change(&self, index: usize) -> bool {
        self.inputs.model_changes.binary_search(&index).is_ok()
    }

    /// The record of the turn that failed just before `entry`, if its failure shows.
    fn failure_at(&self, entry: usize) -> Option<usize> {
        // What stopped the last of the entries not fetched comes with them.
        let first_loaded = self.inputs.first_loaded;
        if entry > 0 && entry == first_loaded && entry < self.inputs.entries.len() {
            return None;
        }
        let failed = self.inputs.failed_turns;
        failed
            .binary_search_by_key(&entry, |(_, entries_end)| *entries_end)
            .ok()
            .map(|index| failed[index].0)
    }

    /// The failure that stopped the reply before `entry`, if one did, then that reply's
    /// footer: it stays there once a retry goes on below.
    fn failure(&mut self, entry: usize) {
        let Some(record) = self.failure_at(entry) else {
            return;
        };
        self.rows.push(Row::TurnEnd(record));
        self.footer_row(self.turn_start, entry);
    }

    /// Where a replyless turn's last run of work starts, which stays in view under its head.
    fn last_run_start(&self, start: usize, end: usize) -> usize {
        let mut index = end;
        while index > start
            && (self.is_step(index - 1) || self.is_marker(index - 1))
            && !self.has_model_change(index)
            // The turn's own end isn't a break in its work.
            && (index == end || self.failure_at(index).is_none())
        {
            index -= 1;
        }
        index
    }

    /// Lays out `start..end` as t3code lists a turn: messages and cards as rows of their own,
    /// and each run of work between them as a group, or as its step's own row when it's one.
    /// A failure after `start`, up to `end`, stands where it stopped them.
    fn itemize(&mut self, start: usize, end: usize, is_running: bool) {
        let mut index = start;
        while index < end {
            if self.has_model_change(index) {
                self.rows.push(Row::ModelChange(index));
            }
            if !self.is_step(index) {
                if self.is_marker(index) {
                    self.entry_rows[index] = self.rows.len() - 1;
                } else {
                    self.own_row(index);
                }
                index += 1;
                self.failure(index);
                continue;
            }
            let mut last_step = index;
            let mut steps = 0;
            let mut run_end = index;
            while run_end < end
                && (self.is_step(run_end) || self.is_marker(run_end))
                && (run_end == index
                    || !(self.has_model_change(run_end) || self.failure_at(run_end).is_some()))
            {
                if self.is_step(run_end) {
                    last_step = run_end;
                    steps += 1;
                }
                run_end += 1;
            }
            // Keep the running turn's last work run live while the turn works so `Row::Thinking`
            // doesn't flash in and out between tool calls, while letting a single answered
            // permission or question keep showing its answer line.
            let entries = self.inputs.entries;
            let single_answered = steps == 1
                && matches!(
                    &entries[last_step],
                    Entry::ToolCall(tool_call) if tool_call.answer.is_some()
                );
            let change_at_end = self.has_model_change(end);
            let is_live = is_running
                && run_end == end
                // A retry's work comes after what failed.
                && self.failure_at(end).is_none()
                && ((self.inputs.thinks && !single_answered && !change_at_end)
                    || matches!(entries[last_step], Entry::AgentThought(_))
                    || entries[index..run_end].iter().any(|entry| {
                        matches!(entry, Entry::ToolCall(tool_call) if tool_call.is_running())
                    }));
            let row = self.rows.len();
            if steps == 1 && !is_live {
                self.rows.push(Row::Entry(index));
            } else {
                self.rows.push(Row::Group(Group {
                    entries: index..last_step + 1,
                    is_open: self.inputs.opened_groups.contains(&index),
                    is_live,
                }));
            }
            for entry_row in &mut self.entry_rows[index..run_end] {
                *entry_row = row;
            }
            index = run_end;
            self.failure(index);
        }
        if is_running && self.has_model_change(end) {
            self.rows.push(Row::ModelChange(end));
        }
    }

    /// The finished turn's footer after its last row, when that isn't its reply's.
    fn reply_footer(&mut self, start: usize, end: usize) {
        if self.inputs.is_working && end == self.inputs.entries.len() {
            return;
        }
        self.footer_row(start, end);
    }

    /// The footer of the last reply in `start..end`, unless its own row draws it or it has one.
    fn footer_row(&mut self, start: usize, end: usize) {
        let entries = self.inputs.entries;
        let Some(reply) = (start..end)
            .rev()
            .find(|index| matches!(entries[*index], Entry::AgentMessage(_)))
        else {
            return;
        };
        if self.rows.last() != Some(&Row::Entry(reply)) && self.last_footer != Some(reply) {
            self.last_footer = Some(reply);
            self.rows.push(Row::ReplyFooter(reply));
        }
    }

    /// How a turn the agent refused or cut short ended, right under what it wrote and over its
    /// footer, as a failure is.
    fn turn_ends(&mut self, start: usize, end: usize) {
        let span = start..=end;
        for &(record, _) in self
            .inputs
            .turn_ends
            .iter()
            .filter(|(_, entries_end)| span.contains(entries_end))
        {
            self.rows.push(Row::TurnEnd(record));
        }
    }

    /// After a turn, before the next message: where the agent was updated, then the skills it
    /// made. Each turn's span, from its first entry to the next message, takes those that fall
    /// in it.
    fn marks(&mut self, start: usize, end: usize) {
        let span = start..=end;
        for (mark, _) in self
            .inputs
            .agent_updates
            .iter()
            .enumerate()
            .filter(|(_, entry)| span.contains(entry))
        {
            self.rows.push(Row::AgentUpdate(mark));
        }
        for (mark, _) in self
            .inputs
            .made_skill_marks
            .iter()
            .enumerate()
            .filter(|(_, entry)| span.contains(entry))
        {
            self.rows.push(Row::MadeSkill(mark));
        }
        for (index, _) in self
            .inputs
            .moves
            .iter()
            .enumerate()
            .filter(|(_, entries)| span.contains(entries))
        {
            self.rows.push(Row::Moved(index));
        }
    }

    fn own_row(&mut self, index: usize) {
        self.entry_rows[index] = self.rows.len();
        self.rows.push(Row::Entry(index));
    }

    /// A step of work a group holds: a tool call or a shown thought, not one waiting on the
    /// user.
    fn is_step(&self, index: usize) -> bool {
        is_work(&self.inputs.entries[index])
            && !self.is_marker(index)
            && !(self.inputs.keeps)(index)
    }

    /// The plan's marker, which the plan bar shows, or a hidden thought: it draws no row and
    /// doesn't end a run.
    fn is_marker(&self, index: usize) -> bool {
        match self.inputs.entries[index] {
            Entry::Plan => true,
            Entry::AgentThought(_) => !self.inputs.shows_thoughts,
            _ => false,
        }
    }

    /// What a folded turn hides: its work and the messages between it. Delegations,
    /// subagents, compactions and tool calls waiting on the user stay in view.
    fn folds(&self, index: usize) -> bool {
        let entry = &self.inputs.entries[index];
        (is_work(entry) || matches!(entry, Entry::AgentMessage(_))) && !(self.inputs.keeps)(index)
    }
}

#[cfg(test)]
mod tests;
