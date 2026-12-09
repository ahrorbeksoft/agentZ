//! The conversation's rows, derived from a thread's entries as t3code's `MessagesTimeline`
//! derives its rows (`design/thread-timeline/decisions.md`): each turn with work is headed by
//! its working row and, once it ends, folds under "Worked for …" over its reply; each run of
//! work between two messages is one row that opens to its steps. A folded turn or a run is a
//! single row of the list, so the list never lays out the entries it hides.

use std::ops::Range;

use agentz_protocol::thread::Entry;
use collections::HashSet;

use super::is_work;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Row {
    /// The space above the first entry.
    Head,
    /// An entry with a row of its own: a message, a lone tool call or thought, a card.
    Entry(usize),
    /// The line heading a turn: t3code's working row while it runs, then its turn fold.
    TurnHead(TurnHead),
    /// A run of work between two messages: t3code's work group.
    Group(Group),
    /// How a turn ended when the agent refused or stopped at its output limit, by its record
    /// in `finished_turns`: a row at the end of the turn.
    TurnEnd(usize),
    /// Where the agent was updated, by its mark in `agent_updates`: a divider.
    AgentUpdate(usize),
    /// "Thinking" at the end of a running turn that has nothing else to show for now.
    Thinking,
    /// What follows the entries: requests waiting on the user and where the thread went on.
    Tail,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TurnHead {
    /// The turn's first entry, after its message: the turn opens and folds by it.
    pub start: usize,
    /// The entries the fold hides, folded: those before the reply.
    pub folds: Range<usize>,
    pub is_running: bool,
    pub is_open: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// The entries before which the agent was updated, in order.
    pub agent_updates: &'a [usize],
}

pub(super) fn lay_out(inputs: &Inputs) -> Timeline {
    let mut layout = Layout {
        inputs,
        rows: vec![Row::Head],
        entry_rows: vec![0; inputs.entries.len()],
    };
    let entries = inputs.entries;
    let mut turn_start = 0;
    loop {
        let turn_end = entries[turn_start..]
            .iter()
            .position(|entry| matches!(entry, Entry::UserMessage(_)))
            .map_or(entries.len(), |offset| turn_start + offset);
        layout.turn(turn_start, turn_end);
        layout.marks(turn_start, turn_end);
        if turn_end == entries.len() {
            break;
        }
        layout.own_row(turn_end);
        turn_start = turn_end + 1;
    }
    let last_row = layout.rows.last();
    let is_live = matches!(last_row, Some(Row::Group(group)) if group.is_live);
    let is_writing = matches!(entries.last(), Some(Entry::AgentMessage(_)));
    if inputs.thinks && !is_live && !(inputs.is_working && is_writing) {
        layout.rows.push(Row::Thinking);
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
}

impl Layout<'_> {
    fn turn(&mut self, start: usize, end: usize) {
        let entries = self.inputs.entries;
        let is_running = self.inputs.is_working && end == entries.len();
        if is_running {
            self.rows.push(Row::TurnHead(TurnHead {
                start,
                folds: start..start,
                is_running: true,
                is_open: true,
            }));
            self.itemize(start, end, true);
            return;
        }
        let reply = entries[start..end]
            .iter()
            .rposition(|entry| matches!(entry, Entry::AgentMessage(_)))
            .map(|offset| start + offset);
        let folds_end = reply.unwrap_or(end);
        if !(start..folds_end).any(|index| self.is_step(index)) {
            self.itemize(start, end, false);
            return;
        }
        let is_open = self.inputs.opened_turns.contains(&start);
        let head = self.rows.len();
        self.rows.push(Row::TurnHead(TurnHead {
            start,
            folds: start..folds_end,
            is_running: false,
            is_open,
        }));
        if is_open {
            self.itemize(start, folds_end, false);
        } else {
            for index in start..folds_end {
                if self.folds(index) {
                    self.entry_rows[index] = head;
                } else {
                    self.own_row(index);
                }
            }
        }
        self.itemize(folds_end, end, false);
    }

    /// Lays out `start..end` as t3code lists a turn: messages and cards as rows of their own,
    /// and each run of work between them as a group, or as its step's own row when it's one.
    fn itemize(&mut self, start: usize, end: usize, is_running: bool) {
        let mut index = start;
        while index < end {
            if !self.is_step(index) {
                if self.is_marker(index) {
                    self.entry_rows[index] = self.rows.len() - 1;
                } else {
                    self.own_row(index);
                }
                index += 1;
                continue;
            }
            let mut last_step = index;
            let mut steps = 0;
            let mut run_end = index;
            while run_end < end && (self.is_step(run_end) || self.is_marker(run_end)) {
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
            let is_live = is_running
                && run_end == end
                && ((self.inputs.thinks && !single_answered)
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
        }
    }

    /// After a turn, before the next message: how the turn ended, then where the agent was
    /// updated. Each turn's span, from its first entry to the next message, takes those that
    /// fall in it.
    fn marks(&mut self, start: usize, end: usize) {
        let span = start..=end;
        for &(record, _) in self
            .inputs
            .turn_ends
            .iter()
            .filter(|(_, entries_end)| span.contains(entries_end))
        {
            self.rows.push(Row::TurnEnd(record));
        }
        for (mark, _) in self
            .inputs
            .agent_updates
            .iter()
            .enumerate()
            .filter(|(_, entry)| span.contains(entry))
        {
            self.rows.push(Row::AgentUpdate(mark));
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
mod tests {
    use agent_client_protocol::v1::schema as acp;
    use agentz_protocol::thread::ToolCall;

    use super::*;

    fn running(id: &str) -> Entry {
        let Entry::ToolCall(mut tool_call) = call(id) else {
            unreachable!()
        };
        tool_call.status = acp::ToolCallStatus::InProgress;
        Entry::ToolCall(tool_call)
    }

    fn call(id: &str) -> Entry {
        Entry::ToolCall(ToolCall {
            id: acp::ToolCallId::new(id),
            title: format!("Read {id}"),
            kind: acp::ToolKind::Read,
            status: acp::ToolCallStatus::Completed,
            text: Vec::new(),
            diffs: Vec::new(),
            locations: Vec::new(),
            location_lines: Vec::new(),
            raw_input: None,
            terminals: Vec::new(),
            images: Vec::new(),
            image_sizes: Vec::new(),
            started_at: None,
            duration: None,
            subthread: None,
            answer: None,
            stopped: false,
            can_cancel: false,
            mode_switch: None,
        })
    }

    fn lay_out_entries(
        entries: &[Entry],
        is_working: bool,
        opened_turns: &[usize],
        opened_groups: &[usize],
    ) -> Timeline {
        let opened_turns = opened_turns.iter().copied().collect();
        let opened_groups = opened_groups.iter().copied().collect();
        lay_out(&Inputs {
            entries,
            is_working,
            thinks: is_working,
            shows_thoughts: true,
            keeps: &|_| false,
            opened_turns: &opened_turns,
            opened_groups: &opened_groups,
            turn_ends: &[],
            agent_updates: &[],
        })
    }

    fn turn() -> Vec<Entry> {
        vec![
            Entry::UserMessage("fix it".into()),
            Entry::AgentMessage("I'll look.".into()),
            call("a"),
            Entry::AgentThought("hm".into()),
            call("b"),
            Entry::AgentMessage("Found it.".into()),
            call("c"),
            Entry::AgentMessage("Fixed.".into()),
        ]
    }

    fn head(start: usize, folds: Range<usize>, is_running: bool, is_open: bool) -> Row {
        Row::TurnHead(TurnHead {
            start,
            folds,
            is_running,
            is_open,
        })
    }

    #[test]
    fn a_finished_turn_folds_to_one_row_over_its_reply() {
        let timeline = lay_out_entries(&turn(), false, &[], &[]);
        assert_eq!(
            timeline.rows,
            [
                Row::Head,
                Row::Entry(0),
                head(1, 1..7, false, false),
                Row::Entry(7),
                Row::Tail
            ]
        );
        // What it hides is under its line, so find opens it there.
        assert_eq!(timeline.entry_rows, [1, 2, 2, 2, 2, 2, 2, 3]);
    }

    #[test]
    fn an_opened_turn_groups_each_run_between_its_messages() {
        let timeline = lay_out_entries(&turn(), false, &[1], &[2]);
        let group = Row::Group(Group {
            entries: 2..5,
            is_open: true,
            is_live: false,
        });
        assert_eq!(
            timeline.rows,
            [
                Row::Head,
                Row::Entry(0),
                head(1, 1..7, false, true),
                Row::Entry(1),
                group,
                Row::Entry(5),
                // A lone call is its own row.
                Row::Entry(6),
                Row::Entry(7),
                Row::Tail
            ]
        );
    }

    #[test]
    fn a_running_turn_shows_everything_and_its_last_run_live() {
        let mut entries = turn();
        entries.truncate(4);
        entries.push(running("b"));
        let timeline = lay_out_entries(&entries, true, &[], &[]);
        assert_eq!(
            timeline.rows,
            [
                Row::Head,
                Row::Entry(0),
                head(1, 1..1, true, true),
                Row::Entry(1),
                Row::Group(Group {
                    entries: 2..5,
                    is_open: false,
                    is_live: true,
                }),
                Row::Tail
            ]
        );
        // Between calls, the run stays live so `Row::Thinking` doesn't flash in and out.
        entries[4] = call("b");
        let timeline = lay_out_entries(&entries, true, &[], &[]);
        assert_eq!(
            &timeline.rows[4..],
            [
                Row::Group(Group {
                    entries: 2..5,
                    is_open: false,
                    is_live: true,
                }),
                Row::Tail
            ]
        );
        // A thought at its end stays live too.
        entries.push(Entry::AgentThought("so".into()));
        let timeline = lay_out_entries(&entries, true, &[], &[]);
        assert!(timeline.rows.contains(&Row::Group(Group {
            entries: 2..6,
            is_open: false,
            is_live: true,
        })));
        assert!(!timeline.rows.contains(&Row::Thinking));
        // Once it writes, the run is done, and nothing thinks while it writes.
        entries.push(Entry::AgentMessage("Found".into()));
        let timeline = lay_out_entries(&entries, true, &[], &[]);
        assert!(timeline.rows.contains(&Row::Group(Group {
            entries: 2..6,
            is_open: false,
            is_live: false,
        })));
        assert!(!timeline.rows.contains(&Row::Thinking));
        entries.truncate(1);
        let timeline = lay_out_entries(&entries, true, &[], &[]);
        assert_eq!(
            timeline.rows,
            [
                Row::Head,
                Row::Entry(0),
                head(1, 1..1, true, true),
                Row::Thinking,
                Row::Tail
            ]
        );
    }

    #[test]
    fn hidden_thoughts_draw_no_row() {
        let mut entries = turn();
        entries.truncate(5);
        entries.push(Entry::AgentThought("so".into()));
        let opened = HashSet::default();
        let timeline = lay_out(&Inputs {
            entries: &entries,
            is_working: true,
            thinks: true,
            shows_thoughts: false,
            keeps: &|_| false,
            opened_turns: &opened,
            opened_groups: &opened,
            turn_ends: &[],
            agent_updates: &[],
        });
        // The hidden thought doesn't widen the group's steps, and the run stays live while
        // working instead of flashing a separate `Row::Thinking` underneath.
        assert_eq!(
            &timeline.rows[3..],
            [
                Row::Entry(1),
                Row::Group(Group {
                    entries: 2..5,
                    is_open: false,
                    is_live: true,
                }),
                Row::Tail
            ]
        );
        assert_eq!(timeline.entry_rows[5], 4);
    }

    #[test]
    fn a_turn_without_work_has_no_fold() {
        let entries = [
            Entry::UserMessage("hi".into()),
            Entry::AgentMessage("Hello.".into()),
        ];
        let timeline = lay_out_entries(&entries, false, &[], &[]);
        assert_eq!(
            timeline.rows,
            [Row::Head, Row::Entry(0), Row::Entry(1), Row::Tail]
        );
    }

    #[test]
    fn steps_waiting_on_the_user_stay_in_view() {
        let entries = turn();
        let opened = HashSet::default();
        let timeline = lay_out(&Inputs {
            entries: &entries,
            is_working: false,
            thinks: false,
            shows_thoughts: true,
            keeps: &|index| index == 3,
            opened_turns: &opened,
            opened_groups: &opened,
            turn_ends: &[],
            agent_updates: &[],
        });
        assert_eq!(
            timeline.rows,
            [
                Row::Head,
                Row::Entry(0),
                head(1, 1..7, false, false),
                Row::Entry(3),
                Row::Entry(7),
                Row::Tail
            ]
        );
    }

    #[test]
    fn turn_ends_and_updates_follow_their_turns() {
        let mut entries = turn();
        entries.push(Entry::UserMessage("again".into()));
        let opened = HashSet::default();
        let timeline = lay_out(&Inputs {
            entries: &entries,
            is_working: false,
            thinks: false,
            shows_thoughts: true,
            keeps: &|_| false,
            opened_turns: &opened,
            opened_groups: &opened,
            // The first turn was refused, and the second, with nothing to show, cut short.
            turn_ends: &[(0, 8), (1, 9)],
            agent_updates: &[8, 9],
        });
        assert_eq!(
            timeline.rows,
            [
                Row::Head,
                Row::Entry(0),
                head(1, 1..7, false, false),
                Row::Entry(7),
                Row::TurnEnd(0),
                Row::AgentUpdate(0),
                Row::Entry(8),
                Row::TurnEnd(1),
                Row::AgentUpdate(1),
                Row::Tail
            ]
        );
    }
}
