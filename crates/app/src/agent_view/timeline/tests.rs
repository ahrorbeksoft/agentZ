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
    Entry::ToolCall(ToolCall::new(
        acp::ToolCallId::new(id),
        format!("Read {id}"),
        acp::ToolKind::Read,
        acp::ToolCallStatus::Completed,
    ))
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
        first_loaded: 0,
        is_working,
        thinks: is_working,
        shows_thoughts: true,
        keeps: &|_| false,
        opened_turns: &opened_turns,
        opened_groups: &opened_groups,
        turn_ends: &[],
        failed_turns: &[],
        agent_updates: &[],
        made_skill_marks: &[],
        moves: &[],
        mcp_sign_ins: &[],
        steers: &[],
        model_changes: &[],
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
        kind: HeadKind::Turn,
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
fn a_finished_turn_without_a_reply_keeps_its_last_run_in_view() {
    let entries = vec![Entry::UserMessage("fix it".into()), call("a"), call("b")];
    let timeline = lay_out_entries(&entries, false, &[], &[]);
    assert_eq!(
        timeline.rows,
        [
            Row::Head,
            Row::Entry(0),
            head(1, 1..1, false, false),
            Row::Group(Group {
                entries: 1..3,
                is_open: false,
                is_live: false,
            }),
            Row::Tail
        ]
    );
    assert_eq!(timeline.entry_rows, [1, 3, 3]);
}

#[test]
fn a_finished_turn_without_a_reply_folds_only_the_work_before_its_last_run() {
    let entries = vec![
        Entry::UserMessage("fix it".into()),
        call("a"),
        call("b"),
        call("c"),
        call("d"),
    ];
    let opened = HashSet::default();
    let timeline = lay_out(&Inputs {
        entries: &entries,
        first_loaded: 0,
        is_working: false,
        thinks: false,
        shows_thoughts: true,
        keeps: &|_| false,
        opened_turns: &opened,
        opened_groups: &opened,
        turn_ends: &[],
        failed_turns: &[],
        agent_updates: &[],
        made_skill_marks: &[],
        moves: &[],
        mcp_sign_ins: &[],
        steers: &[],
        model_changes: &[3],
    });
    assert_eq!(
        timeline.rows,
        [
            Row::Head,
            Row::Entry(0),
            head(1, 1..3, false, false),
            Row::ModelChange(3),
            Row::Group(Group {
                entries: 3..5,
                is_open: false,
                is_live: false,
            }),
            Row::Tail
        ]
    );
}

/// Work after a finished turn's reply puts the reply's footer after it, at the turn's end,
/// as Zed places a turn's controls; a running turn has none yet.
#[test]
fn a_reply_followed_by_work_has_its_footer_at_the_turns_end() {
    let entries = vec![
        Entry::UserMessage("fix it".into()),
        Entry::AgentMessage("Fixed.".into()),
        call("a"),
        Entry::UserMessage("thanks".into()),
        Entry::AgentMessage("Sure.".into()),
    ];
    let timeline = lay_out_entries(&entries, false, &[], &[]);
    assert_eq!(
        timeline.rows,
        [
            Row::Head,
            Row::Entry(0),
            Row::Entry(1),
            Row::Entry(2),
            Row::ReplyFooter(1),
            Row::Entry(3),
            // A reply that ends its turn draws its own footer.
            Row::Entry(4),
            Row::Tail
        ]
    );
    assert_eq!(timeline.entry_rows, [1, 2, 3, 5, 6]);

    let timeline = lay_out_entries(&entries[..3], true, &[], &[]);
    assert!(
        !timeline
            .rows
            .iter()
            .any(|row| matches!(row, Row::ReplyFooter(_))),
        "{:?}",
        timeline.rows
    );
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
        first_loaded: 0,
        is_working: true,
        thinks: true,
        shows_thoughts: false,
        keeps: &|_| false,
        opened_turns: &opened,
        opened_groups: &opened,
        turn_ends: &[],
        failed_turns: &[],
        agent_updates: &[],
        made_skill_marks: &[],
        moves: &[],
        mcp_sign_ins: &[],
        steers: &[],
        model_changes: &[],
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
        first_loaded: 0,
        is_working: false,
        thinks: false,
        shows_thoughts: true,
        keeps: &|index| index == 3,
        opened_turns: &opened,
        opened_groups: &opened,
        turn_ends: &[],
        failed_turns: &[],
        agent_updates: &[],
        made_skill_marks: &[],
        moves: &[],
        mcp_sign_ins: &[],
        steers: &[],
        model_changes: &[],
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
        first_loaded: 0,
        is_working: false,
        thinks: false,
        shows_thoughts: true,
        keeps: &|_| false,
        opened_turns: &opened,
        opened_groups: &opened,
        // The first turn was refused, and the second, with nothing to show, cut short.
        turn_ends: &[(0, 8), (1, 9)],
        failed_turns: &[],
        agent_updates: &[8, 9],
        made_skill_marks: &[],
        moves: &[],
        mcp_sign_ins: &[],
        steers: &[],
        model_changes: &[],
    });
    assert_eq!(
        timeline.rows,
        [
            Row::Head,
            Row::Entry(0),
            head(1, 1..7, false, false),
            Row::Entry(7),
            Row::TurnEnd(0),
            Row::ReplyFooter(7),
            Row::AgentUpdate(0),
            Row::Entry(8),
            Row::TurnEnd(1),
            Row::AgentUpdate(1),
            Row::Tail
        ]
    );
}

fn reply(text: &str) -> Entry {
    Entry::AgentMessage(text.into())
}

fn tool(title: &str) -> Entry {
    let Entry::ToolCall(mut tool_call) = call(title) else {
        unreachable!()
    };
    tool_call.title = title.to_string();
    Entry::ToolCall(tool_call)
}

fn answered_question() -> Entry {
    let Entry::ToolCall(mut tool_call) = tool("AskUserQuestion") else {
        unreachable!()
    };
    tool_call.answer = Some(agentz_protocol::thread::ToolAnswer::Answered {
        asked: Some("Target".into()),
        answers: vec!["Staging".into()],
    });
    Entry::ToolCall(tool_call)
}

/// A real answer: long, plain prose that isn't a progress note.
fn answer() -> String {
    "The build fails because the cache key changed when the lockfile moved. ".repeat(4)
}

fn lay_out_steered(
    entries: &[Entry],
    steers: &[usize],
    is_working: bool,
    opened_turns: &[usize],
) -> Timeline {
    let opened_turns = opened_turns.iter().copied().collect();
    let opened_groups = HashSet::default();
    lay_out(&Inputs {
        entries,
        first_loaded: 0,
        is_working,
        thinks: is_working,
        shows_thoughts: true,
        keeps: &|_| false,
        opened_turns: &opened_turns,
        opened_groups: &opened_groups,
        turn_ends: &[],
        failed_turns: &[],
        agent_updates: &[],
        made_skill_marks: &[],
        moves: &[],
        mcp_sign_ins: &[],
        steers,
        model_changes: &[],
    })
}

fn continued(start: usize, folds: Range<usize>, is_open: bool, next_steer: Option<usize>) -> Row {
    Row::TurnHead(TurnHead {
        start,
        folds,
        is_running: false,
        is_open,
        kind: HeadKind::Continued { next_steer },
    })
}

/// The rows a turn shows its agent's messages in, folded.
fn shown_replies(entries: &[Entry], steers: &[usize]) -> Vec<usize> {
    lay_out_steered(entries, steers, false, &[])
        .rows
        .into_iter()
        .filter_map(|row| match row {
            Row::Entry(index) if matches!(entries[index], Entry::AgentMessage(_)) => Some(index),
            _ => None,
        })
        .collect()
}

#[test]
fn the_answer_to_a_steer_stays_past_a_thin_sign_off() {
    let entries = [
        Entry::UserMessage("fix the build".into()),
        reply("I'll look."),
        call("a"),
        Entry::UserMessage("why did it break?".into()),
        reply("The lockfile moved."),
        call("b"),
        reply("Waiting for the build…"),
    ];
    let timeline = lay_out_steered(&entries, &[3], false, &[]);
    // The turn's head keeps the whole turn; what it did after the steer folds below it.
    assert_eq!(
        timeline.rows,
        [
            Row::Head,
            Row::Entry(0),
            head(1, 1..3, false, false),
            Row::Entry(3),
            continued(4, 4..6, false, None),
            Row::Entry(4),
            Row::Entry(6),
            Row::Tail
        ]
    );
    assert_eq!(timeline.entry_rows, [1, 2, 2, 3, 5, 4, 6]);
    // Each part opens on its own.
    let timeline = lay_out_steered(&entries, &[3], false, &[4]);
    assert_eq!(
        timeline.rows,
        [
            Row::Head,
            Row::Entry(0),
            head(1, 1..3, false, false),
            Row::Entry(3),
            continued(4, 4..6, true, None),
            Row::Entry(4),
            Row::Entry(5),
            Row::Entry(6),
            Row::Tail
        ]
    );
}

#[test]
fn a_steer_into_a_running_turn_starts_no_turn() {
    let entries = [
        Entry::UserMessage("fix the build".into()),
        reply("I'll look."),
        call("a"),
        Entry::UserMessage("why did it break?".into()),
        running("b"),
    ];
    let timeline = lay_out_steered(&entries, &[3], true, &[]);
    assert_eq!(
        timeline.rows,
        [
            Row::Head,
            Row::Entry(0),
            head(1, 1..1, true, true),
            Row::Entry(1),
            Row::Entry(2),
            Row::Entry(3),
            Row::Group(Group {
                entries: 4..5,
                is_open: false,
                is_live: true,
            }),
            Row::Tail
        ]
    );
}

#[test]
fn steers_split_a_turn_only_after_it_did_something() {
    let entries = [
        Entry::UserMessage("fix the build".into()),
        // Sent before the agent did anything.
        Entry::UserMessage("on main".into()),
        call("a"),
        // Sent one after another.
        Entry::UserMessage("and the tests".into()),
        Entry::UserMessage("and lint".into()),
        call("b"),
        reply("Done."),
    ];
    let timeline = lay_out_steered(&entries, &[1, 3, 4], false, &[]);
    assert_eq!(
        timeline.rows,
        [
            Row::Head,
            Row::Entry(0),
            head(1, 1..3, false, false),
            Row::Entry(1),
            Row::Entry(3),
            Row::Entry(4),
            continued(5, 5..6, false, None),
            Row::Entry(6),
            Row::Tail
        ]
    );
}

#[test]
fn the_reply_a_steer_responded_to_stays_when_it_answered() {
    let entries = |before_steer: &str| {
        vec![
            Entry::UserMessage("fix the build".into()),
            call("a"),
            reply(before_steer),
            Entry::UserMessage("then fix it".into()),
            call("b"),
            reply("Done."),
        ]
    };
    assert_eq!(shown_replies(&entries(&answer()), &[3]), [2, 5]);
    // A short note or a progress note isn't one.
    assert_eq!(shown_replies(&entries("It's the cache."), &[3]), [5]);
    let narration = format!("Let me check the cache settings first. {}", "x".repeat(100));
    assert_eq!(shown_replies(&entries(&narration), &[3]), [5]);
    // Steered after a question the user answered, the reply before it stays however short.
    let mut asked = entries("Which one?");
    asked.insert(3, answered_question());
    assert_eq!(shown_replies(&asked, &[4]), [2, 6]);
}

#[test]
fn the_reply_before_an_answered_question_stays() {
    let entries = [
        Entry::UserMessage("deploy it".into()),
        call("a"),
        reply("Where to?"),
        answered_question(),
        call("b"),
        reply("Deployed."),
    ];
    assert_eq!(shown_replies(&entries, &[]), [2, 5]);
}

#[test]
fn a_thin_sign_off_keeps_the_answer_before_it() {
    let entries = |between: Vec<Entry>, sign_off: &str| {
        let mut entries = vec![
            Entry::UserMessage("why does the build fail?".into()),
            call("a"),
            reply(&answer()),
        ];
        entries.extend(between);
        entries.push(reply(sign_off));
        entries
    };
    let waiting = "Waiting for the build to finish.";
    assert_eq!(shown_replies(&entries(Vec::new(), waiting), &[]), [2, 3]);
    // A turn waiting on background work, past the calls that wait or tidy up.
    let housekeeping = vec![
        tool("mcp__agentz__agentz_background_wait"),
        tool("TaskStop"),
    ];
    assert_eq!(shown_replies(&entries(housekeeping, waiting), &[]), [2, 5]);
    // Not past other work, nor past more than four such calls.
    assert_eq!(shown_replies(&entries(vec![call("b")], waiting), &[]), [4]);
    let many = (0..5).map(|_| tool("TaskStop")).collect();
    assert_eq!(shown_replies(&entries(many, waiting), &[]), [8]);
    // A sign-off with a real list isn't thin.
    let listed = "Next:\n- rerun CI\n- bump the cache key";
    assert_eq!(
        shown_replies(&entries(vec![tool("TaskStop")], listed), &[]),
        [4]
    );
}

#[test]
fn interim_narration_is_a_progress_note() {
    assert!(fold_replies::looks_like_interim_narration(
        "Let me check the logs."
    ));
    assert!(fold_replies::looks_like_interim_narration(
        "I’m running the tests now."
    ));
    assert!(!fold_replies::looks_like_interim_narration(
        "Let me be clear: it's the cache."
    ));
    assert!(!fold_replies::looks_like_interim_narration(
        "The cache is stale."
    ));
}

#[test]
fn a_mid_turn_model_change_splits_work_and_shows_at_the_running_end() {
    let entries = [
        Entry::UserMessage("speed up checkout".into()),
        call("build"),
        call("read"),
    ];
    let opened = HashSet::default();
    let timeline = lay_out(&Inputs {
        entries: &entries,
        first_loaded: 0,
        is_working: true,
        thinks: true,
        shows_thoughts: true,
        keeps: &|_| false,
        opened_turns: &opened,
        opened_groups: &opened,
        turn_ends: &[],
        failed_turns: &[],
        agent_updates: &[],
        made_skill_marks: &[],
        moves: &[],
        mcp_sign_ins: &[],
        steers: &[],
        model_changes: &[2],
    });
    assert_eq!(
        timeline.rows,
        [
            Row::Head,
            Row::Entry(0),
            head(1, 1..1, true, true),
            Row::Entry(1),
            Row::ModelChange(2),
            Row::Group(Group {
                entries: 2..3,
                is_open: false,
                is_live: true,
            }),
            Row::Tail,
        ]
    );
    // Before entry 2 arrives, the divider sits at the end of the running turn above Thinking.
    let timeline = lay_out(&Inputs {
        entries: &entries[..2],
        first_loaded: 0,
        is_working: true,
        thinks: true,
        shows_thoughts: true,
        keeps: &|_| false,
        opened_turns: &opened,
        opened_groups: &opened,
        turn_ends: &[],
        failed_turns: &[],
        agent_updates: &[],
        made_skill_marks: &[],
        moves: &[],
        mcp_sign_ins: &[],
        steers: &[],
        model_changes: &[2],
    });
    assert_eq!(
        timeline.rows,
        [
            Row::Head,
            Row::Entry(0),
            head(1, 1..1, true, true),
            Row::Entry(1),
            Row::ModelChange(2),
            Row::Thinking,
            Row::Tail,
        ]
    );
}

fn lay_out_failed(
    entries: &[Entry],
    failed_turns: &[(usize, usize)],
    is_working: bool,
    opened_turns: &[usize],
) -> Vec<Row> {
    let opened_turns = opened_turns.iter().copied().collect();
    let opened_groups = HashSet::default();
    lay_out(&Inputs {
        entries,
        first_loaded: 0,
        is_working,
        thinks: is_working,
        shows_thoughts: true,
        keeps: &|_| false,
        opened_turns: &opened_turns,
        opened_groups: &opened_groups,
        turn_ends: &[],
        failed_turns,
        agent_updates: &[],
        made_skill_marks: &[],
        moves: &[],
        mcp_sign_ins: &[],
        steers: &[],
        model_changes: &[],
    })
    .rows
}

/// A failure stands right under what it stopped, over the reply's footer. A Retry goes on
/// below it, neither moving, and its turn's fold takes the failure with the reply it stopped.
#[test]
fn a_failure_ends_the_reply_it_stopped() {
    let mut entries = vec![Entry::UserMessage("fix it".into()), call("a"), reply("I ")];
    let failed = [(0, 3)];
    let stopped = [
        Row::Entry(2),
        Row::TurnEnd(0),
        Row::ReplyFooter(2),
        Row::Tail,
    ];
    let rows = lay_out_failed(&entries, &failed, false, &[]);
    assert_eq!(rows[..2], [Row::Head, Row::Entry(0)]);
    assert_eq!(rows[3..], stopped);

    let rows = lay_out_failed(&entries, &failed, true, &[]);
    assert_eq!(
        rows[4..],
        [
            Row::Entry(2),
            Row::TurnEnd(0),
            Row::ReplyFooter(2),
            Row::Thinking,
            Row::Tail,
        ][..],
        "the retry thinks below it"
    );

    entries.push(call("b"));
    entries.push(reply("Fixed."));
    let rows = lay_out_failed(&entries, &failed, false, &[]);
    assert_eq!(
        rows,
        [
            Row::Head,
            Row::Entry(0),
            head(1, 1..4, false, false),
            Row::Entry(4),
            Row::Tail,
        ]
    );
    let rows = lay_out_failed(&entries, &failed, false, &[1]);
    assert_eq!(
        rows,
        [
            Row::Head,
            Row::Entry(0),
            head(1, 1..4, false, true),
            Row::Entry(1),
            Row::Entry(2),
            Row::TurnEnd(0),
            Row::ReplyFooter(2),
            Row::Entry(3),
            Row::Entry(4),
            Row::Tail,
        ]
    );
}

/// A failure in the middle of work ends its run: what a Retry did isn't one with it.
#[test]
fn a_failure_breaks_a_run_of_work() {
    let entries = vec![
        Entry::UserMessage("fix it".into()),
        call("a"),
        call("b"),
        call("c"),
        call("d"),
    ];
    let group = |entries: Range<usize>, is_live| {
        Row::Group(Group {
            entries,
            is_open: false,
            is_live,
        })
    };
    let rows = lay_out_failed(&entries, &[(0, 3)], true, &[]);
    assert_eq!(
        rows[3..],
        [
            group(1..3, false),
            Row::TurnEnd(0),
            group(3..5, true),
            Row::Tail,
        ]
    );
    // The retry hasn't done anything yet.
    let rows = lay_out_failed(&entries[..3], &[(0, 3)], true, &[]);
    assert_eq!(
        rows[3..],
        [
            group(1..3, false),
            Row::TurnEnd(0),
            Row::Thinking,
            Row::Tail
        ]
    );
    // It stopped with no reply: the work it stopped stays in view.
    let rows = lay_out_failed(&entries[..3], &[(0, 3)], false, &[]);
    assert_eq!(rows[3..], [group(1..3, false), Row::TurnEnd(0), Row::Tail]);
}

/// A message with no reply has the failure right under it.
#[test]
fn a_failure_with_no_reply_is_under_the_message() {
    let entries = [Entry::UserMessage("fix it".into())];
    assert_eq!(
        lay_out_failed(&entries, &[(0, 1)], false, &[]),
        [Row::Head, Row::Entry(0), Row::TurnEnd(0), Row::Tail]
    );
}
