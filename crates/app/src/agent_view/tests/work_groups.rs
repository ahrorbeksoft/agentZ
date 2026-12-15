//! Tests of a turn's work: its summary, folding under one line, every call a row, and the
//! thinking row.

use super::*;

/// t3code's summary of a work group: two kinds, commands and edits first, then the rest.
#[test]
fn a_run_of_work_is_summarized_as_t3code_does() {
    use acp::ToolKind::{Edit, Execute, Other, Read, Search};
    let commands: Vec<Entry> = (0..5)
        .map(|index| work(&format!("run-{index}"), Execute, None))
        .collect();
    assert_eq!(summarize_work(&commands), "Ran 5 commands");
    assert_eq!(
        summarize_work(&[
            work("read-1", Read, None),
            work("read-2", Read, None),
            work("search", Search, None),
        ]),
        "Read 2 files and searched code 1 time"
    );
    // An edited file counts once.
    assert_eq!(
        summarize_work(&[
            work("read-1", Read, None),
            work("edit-1", Edit, Some("/a.ts")),
            work("edit-2", Edit, Some("/a.ts")),
            work("edit-3", Edit, Some("/b.ts")),
            work("read-2", Read, None),
            work("run", Execute, None),
            work("search", Search, None),
            work("other", Other, None),
        ]),
        "Changed 2 files, ran 1 command, and performed 4 other actions"
    );
    assert_eq!(
        summarize_work(&[
            Entry::AgentThought("Hmm".into()),
            work("read", Read, None),
            work("read-2", Read, None),
        ]),
        "Read 2 files"
    );
    assert_eq!(
        summarize_work(&[
            Entry::AgentThought("Hmm".into()),
            Entry::AgentThought("Ah".into())
        ]),
        "Thought (×2)"
    );
    // agentZ's own tools count what they made, first.
    let subthread = |index: usize| {
        let mut entry = mcp_call(
            "agentz___delegate_task",
            r#"{"task": "Research"}"#,
            r#"{"taskId": 7, "childThreadId": 7}"#,
        );
        if let Entry::ToolCall(tool_call) = &mut entry {
            tool_call.id = acp::ToolCallId::new(format!("delegate-{index}"));
        }
        entry
    };
    let mut entries: Vec<Entry> = (0..3).map(subthread).collect();
    entries.push(work("read", Read, None));
    assert_eq!(
        summarize_work(&entries),
        "Started 3 subthreads and read 1 file"
    );
}

/// t3code's per-turn fold: everything a finished turn did before its reply is one line over
/// the reply, and so are messages between its work; the line opens to all of it, every call
/// and shown thought a row of its own (`design/tool-calls-4`, topic 9 A).
#[gpui::test]
fn a_turns_work_folds_under_one_line_over_its_reply(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    show_thinking(cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Run the tests".into()),
                work("run-1", acp::ToolKind::Execute, None),
                Entry::AgentMessage("One fails; fixing it.".into()),
                work("edit-1", acp::ToolKind::Edit, Some("/tmp/demo/a.ts")),
                Entry::AgentThought("Now they pass.".into()),
                Entry::AgentMessage("Fixed and passing.".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("turn-head-1").is_some());
    for hidden in [
        "tool-call-row-1",
        "agent-message-2",
        "tool-call-row-3",
        "thinking-row-4",
    ] {
        assert!(cx.debug_bounds(hidden).is_none(), "{hidden} is folded");
    }
    assert!(cx.debug_bounds("agent-message-5").is_some());
    let header = cx.debug_bounds("turn-head-1").expect("the turn's line");
    let reply = cx.debug_bounds("agent-message-5").expect("the reply");
    assert!(header.bottom() <= reply.top());

    // Opened, everything shows, one under another.
    click_on("turn-head-1", cx);
    let mut above = header.bottom();
    for shown in [
        "tool-call-row-1",
        "agent-message-2",
        "tool-call-row-3",
        "thinking-row-4",
    ] {
        let bounds = cx
            .debug_bounds(shown)
            .unwrap_or_else(|| panic!("{shown} shows once opened"));
        assert!(above <= bounds.top(), "{shown} is under the row before it");
        above = bounds.bottom();
    }
    click_on("turn-head-1", cx);
    assert!(cx.debug_bounds("tool-call-row-1").is_none());
}

/// While the turn runs, its head says it's working and every call is a row, the running
/// one with its spinner, so nothing else says it's thinking; a request for permission is
/// never folded away, and the work folds under the head once the turn ends.
#[gpui::test]
fn a_running_turns_calls_are_rows(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Run the tests".into()),
                work("read-1", acp::ToolKind::Read, None),
                running_command(2),
            ],
            cx,
        );
        thread.set_working_for_test(true, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("turn-head-1").is_some());
    let first = cx.debug_bounds("tool-call-row-1").expect("the read");
    let running = cx.debug_bounds("tool-call-row-2").expect("the command");
    assert!(first.bottom() <= running.top());
    assert!(cx.debug_bounds("thinking-live").is_none());

    thread.update(cx, |thread, cx| {
        thread.set_permission_requests_for_test(
            vec![agentz_protocol::thread::PermissionRequest {
                tool_call_id: acp::ToolCallId::new("read-1"),
                title: "Read the file".into(),
                options: vec![agentz_protocol::thread::PermissionOption {
                    id: acp::PermissionOptionId::new("allow"),
                    name: "Allow".into(),
                    kind: acp::PermissionOptionKind::AllowOnce,
                }],
                subagent_card: None,
            }],
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("permission-buttons-1").is_some());

    // The agent writes while the turn runs: its message shows under the calls.
    thread.update(cx, |thread, cx| {
        thread.set_permission_requests_for_test(Vec::new(), cx);
        thread.replace_entry_for_test(2, work("run-2", acp::ToolKind::Execute, None), cx);
        thread.push_entry_for_test(Entry::AgentMessage("They pass.".into()), cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool-call-row-2").is_some());
    assert!(cx.debug_bounds("agent-message-3").is_some());
    thread.update(cx, |thread, cx| thread.set_working_for_test(false, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("turn-head-1").is_some());
    assert!(cx.debug_bounds("tool-call-row-1").is_none());
    assert!(cx.debug_bounds("agent-message-3").is_some());
}

/// While the agent thinks with no call running, the thinking row at the end says what
/// about, its thought's heading in place of "Thinking", even with Show thinking off; while a
/// call runs, its row's spinner says the turn is at work instead.
#[gpui::test]
fn the_thinking_row_says_what_the_agent_thinks(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    assert!(view.read_with(cx, |view, _| !view.shows_thoughts));
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let long_thought = format!("**Reading the config**\n\n{}", "Words. ".repeat(200));
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Check the config".into()),
                Entry::AgentThought(long_thought.clone()),
            ],
            cx,
        );
        thread.set_working_for_test(true, cx);
    });
    cx.run_until_parked();
    let row = cx.debug_bounds("thinking-live").expect("the thinking row");
    assert!(row.size.height <= px(24.), "{row:?}");
    assert!(cx.debug_bounds("thinking-live-label").is_some());
    assert!(cx.debug_bounds("thinking-row-1").is_none());
    let live_thought =
        |cx: &mut VisualTestContext| view.read_with(cx, |view, cx| view.live_thought(cx));
    assert_eq!(live_thought(cx).as_deref(), Some("Reading the config"));

    // A thought with no words yet still says "Thinking".
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Check the config".into()),
                Entry::AgentThought(String::new()),
            ],
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("thinking-live").is_some());
    assert_eq!(live_thought(cx), None);

    // Between steps, it reads the thought after the last step, which Show thinking hides.
    let finished = work("read-1", acp::ToolKind::Read, None);
    let entries = |last: Entry| {
        vec![
            Entry::UserMessage("Check the config".into()),
            Entry::AgentThought(long_thought.clone()),
            finished.clone(),
            last,
        ]
    };
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            entries(Entry::AgentThought(
                "Now the tests. They may be slow, so run them alone.".into(),
            )),
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool-call-row-2").is_some());
    assert!(cx.debug_bounds("thinking-live").is_some());
    assert_eq!(live_thought(cx).as_deref(), Some("Now the tests."));

    // A call running says so by its own row.
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries(running_command(3)), cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool-call-row-3").is_some());
    assert!(cx.debug_bounds("thinking-live").is_none());
}

/// A fold opens downward: clicked at the end of a conversation, which follows its end, its
/// line stays where it was instead of being pushed up by what it opens to.
#[gpui::test]
fn a_fold_at_the_end_opens_downward(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut entries = Vec::new();
    for _ in 0..20 {
        entries.push(Entry::UserMessage("Go on".into()));
        entries.push(Entry::AgentMessage("A long reply. ".repeat(40)));
    }
    // The turn's line and its work are at 41, after the turn's message.
    assert_eq!(entries.len(), 40);
    entries.push(Entry::UserMessage("Run the tests".into()));
    for index in 0..6 {
        entries.push(work(&format!("run-{index}"), acp::ToolKind::Execute, None));
    }
    entries.push(Entry::AgentMessage("They pass.".into()));
    thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
    cx.run_until_parked();
    let before = cx.debug_bounds("turn-head-41").expect("the turn's line");
    click_on("turn-head-41", cx);
    let after = cx
        .debug_bounds("turn-head-41")
        .expect("the turn's line, opened");
    assert_eq!(after.top(), before.top(), "the turn's line stays put");
    assert!(
        cx.debug_bounds("tool-call-row-41").is_some(),
        "its work shows below it"
    );
}

/// A running turn in a conversation longer than the view, following its end, with `steps`
/// finished calls and one running.
fn running_turn(view: &Entity<AgentView>, steps: usize, cx: &mut VisualTestContext) {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut entries = Vec::new();
    for _ in 0..10 {
        entries.push(Entry::UserMessage("Go on".into()));
        entries.push(Entry::AgentMessage("A long reply. ".repeat(40)));
    }
    entries.push(Entry::UserMessage("Run the tests".into()));
    for step in 0..steps {
        entries.push(work(&format!("run-{step}"), acp::ToolKind::Execute, None));
    }
    entries.push(running_command(steps));
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.set_working_for_test(true, cx);
    });
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        view.list_state.set_follow_mode(gpui::FollowMode::Tail);
        cx.notify();
    });
    cx.run_until_parked();
}

fn running_command(step: usize) -> Entry {
    let mut entry = work(&format!("run-{step}"), acp::ToolKind::Execute, None);
    if let Entry::ToolCall(tool_call) = &mut entry {
        tool_call.status = acp::ToolCallStatus::InProgress;
    }
    entry
}

/// The command running now finishes, and the agent runs the next. Returns the next
/// command's entry.
fn stream_step(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> usize {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let (last, mut finished) = thread.read_with(cx, |thread, _| {
        let entries = thread.entries();
        (entries.len() - 1, entries[entries.len() - 1].clone())
    });
    if let Entry::ToolCall(tool_call) = &mut finished {
        tool_call.status = acp::ToolCallStatus::Completed;
    }
    thread.update(cx, |thread, cx| {
        thread.replace_entry_for_test(last, finished, cx);
        thread.push_entry_for_test(running_command(last + 1), cx);
    });
    cx.run_until_parked();
    last + 1
}

fn leak(selector: String) -> &'static str {
    Box::leak(selector.into_boxed_str())
}

fn bounds(selector: String, cx: &mut VisualTestContext) -> gpui::Bounds<Pixels> {
    cx.debug_bounds(leak(selector.clone()))
        .unwrap_or_else(|| panic!("{selector} is shown"))
}

/// A wheel's scroll of `delta` over `selector`, after the last gesture ended.
fn scroll_over(selector: String, delta: f32, cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    let position = bounds(selector, cx).center();
    cx.simulate_event(gpui::ScrollEvent {
        position,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(delta))),
        ..Default::default()
    });
    cx.run_until_parked();
}

/// Following its end, each call that comes shows over the composer.
#[gpui::test]
fn the_conversation_keeps_showing_its_end_as_calls_come(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    running_turn(&view, 15, cx);
    for _ in 0..12 {
        let running = stream_step(&view, cx);
        let row = bounds(format!("tool-call-row-{running}"), cx);
        let composer = bounds("composer".into(), cx);
        assert!(row.bottom() <= composer.top(), "call {running} is in view");
        assert!(view.read_with(cx, |view, _| view.list_state.is_following_tail()));
    }
}

/// Scrolled up in the conversation, calls coming move nothing in view.
#[gpui::test]
fn calls_coming_move_nothing_scrolled_up(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    running_turn(&view, 15, cx);
    scroll_over("conversation-row-21".into(), 100., cx);
    let row = bounds("tool-call-row-25".into(), cx);
    for _ in 0..3 {
        stream_step(&view, cx);
        assert_eq!(bounds("tool-call-row-25".into(), cx), row);
    }
}

/// Scroll to end's pill over a row: a click on it goes to the end, and doesn't open the row
/// under it too.
#[gpui::test]
fn the_scroll_to_end_pill_takes_its_click(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    running_turn(&view, 30, cx);
    scroll_over("conversation-row-21".into(), 300., cx);
    let pill = bounds("scroll-to-end".into(), cx);
    let under = (21..52)
        .map(|entry| format!("tool-call-row-{entry}"))
        .find(|row| {
            cx.debug_bounds(leak(row.clone()))
                .is_some_and(|row| row.contains(&pill.center()))
        });
    assert!(under.is_some(), "a row is under the pill");
    let opened = |view: &Entity<AgentView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| view.toggled_tool_calls.clone())
    };
    let before = opened(&view, cx);
    click_on("scroll-to-end", cx);
    assert_eq!(opened(&view, cx), before);
    assert!(view.read_with(cx, |view, _| view.list_state.is_following_tail()));
}

/// t3code's `liveThoughtLine`: a thought's bold heading, or its first sentence, as plain
/// words on one line.
#[test]
fn a_thought_reads_as_its_heading_or_first_sentence() {
    // Otherwise every thought would read as its whole text.
    assert!(thought_patterns().is_ok());
    assert_eq!(
        live_thought_line("**Reading the config**\n\nI'll open `main.rs` first."),
        "Reading the config"
    );
    assert_eq!(live_thought_line("  **Done**"), "Done");
    // Bold that isn't a line of its own is part of the sentence.
    assert_eq!(
        live_thought_line("**Note** this first. Then that."),
        "Note this first."
    );
    assert_eq!(
        live_thought_line("I'll check [the docs](https://example.com) first. Then more."),
        "I'll check the docs first."
    );
    assert_eq!(
        live_thought_line("![A dot](dot.png) is red!\nNext"),
        "A dot is red!"
    );
    assert_eq!(
        live_thought_line("## Plan\n- Read `main.rs` and **fix** it?\n- Then test"),
        "Plan Read main.rs and fix it?"
    );
    assert_eq!(
        live_thought_line("1. Use *care* and _focus_, ~~now~~ later."),
        "Use care and focus, now later."
    );
    assert_eq!(
        live_thought_line("Version 1.2 is out"),
        "Version 1.2 is out"
    );
    assert_eq!(
        live_thought_line("Rename snake_case_name and 2*3*4"),
        "Rename snake_case_name and 2*3*4"
    );
    // A thought still streaming, its bold not closed yet.
    assert_eq!(live_thought_line("**Reading the"), "Reading the");
    assert_eq!(
        live_thought_line("He said \"go.\" Then left."),
        "He said \"go.\""
    );
    assert_eq!(live_thought_line("设置文件。然后测试"), "设置文件。");
    assert_eq!(live_thought_line("  \n "), "");
    assert_eq!(live_thought_line("**  **"), "");
}

#[test]
fn live_thought_line_bounds_oversized_traces() {
    let mut huge = String::from("**Heading**\n\n");
    huge.push_str(&"word ".repeat(5_000));
    assert_eq!(live_thought_line(&huge), "Heading");

    let huge_prose = "a".repeat(20_000);
    assert!(live_thought_line(&huge_prose).len() <= 8_192);
}
