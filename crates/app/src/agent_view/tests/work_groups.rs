//! Tests of a turn's work: its summary, folding under one line, the live row and thoughts,
//! and runs opening to their steps.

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
/// the reply, and so are messages between its work; the line opens to all of it.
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
        "work-group-3",
        "thinking-row-4",
    ] {
        assert!(cx.debug_bounds(hidden).is_none(), "{hidden} is folded");
    }
    assert!(cx.debug_bounds("agent-message-5").is_some());
    let header = cx.debug_bounds("turn-head-1").expect("the turn's line");
    let reply = cx.debug_bounds("agent-message-5").expect("the reply");
    assert!(header.bottom() <= reply.top());

    // Opened, the turn's messages show, a lone call as its own row and a run as one line.
    click_on("turn-head-1", cx);
    for shown in ["tool-call-row-1", "agent-message-2", "work-group-3"] {
        assert!(
            cx.debug_bounds(shown).is_some(),
            "{shown} shows once opened"
        );
    }
    assert!(cx.debug_bounds("tool-call-row-3").is_none());
    click_on("work-group-3", cx);
    assert!(cx.debug_bounds("tool-call-row-3").is_some());
    assert!(cx.debug_bounds("thinking-row-4").is_some());
    click_on("turn-head-1", cx);
    assert!(cx.debug_bounds("tool-call-row-1").is_none());
}

/// While the turn runs, its head says it's working and its last run is a live line with
/// the call running now; a request for permission is never folded away, and once the agent
/// writes, the run is one line above its message.
#[gpui::test]
fn a_running_turn_keeps_its_live_row_and_requests_in_view(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut running = work("run-1", acp::ToolKind::Execute, None);
    if let Entry::ToolCall(tool_call) = &mut running {
        tool_call.status = acp::ToolCallStatus::InProgress;
    }
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Run the tests".into()),
                running,
                work("read-1", acp::ToolKind::Read, None),
            ],
            cx,
        );
        thread.set_working_for_test(true, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("turn-head-1").is_some());
    assert!(cx.debug_bounds("work-live-1").is_some());
    assert!(cx.debug_bounds("tool-call-row-1").is_none());
    assert!(cx.debug_bounds("tool-call-row-2").is_none());
    // The live line shows what it's doing, so nothing says it's thinking.
    assert!(cx.debug_bounds("thinking-live").is_none());
    click_on("work-live-1", cx);
    assert!(cx.debug_bounds("tool-call-row-1").is_some());
    assert!(cx.debug_bounds("tool-call-row-2").is_some());
    click_on("work-live-1", cx);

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
    assert!(cx.debug_bounds("tool-call-row-2").is_some());
    assert!(cx.debug_bounds("permission-buttons-2").is_some());

    // Once the agent writes, its message shows under the line, and the work folds.
    thread.update(cx, |thread, cx| {
        thread.set_permission_requests_for_test(Vec::new(), cx);
        thread.push_entry_for_test(Entry::AgentMessage("They pass.".into()), cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-message-3").is_some());
    assert!(cx.debug_bounds("work-group-1").is_some());
    assert!(cx.debug_bounds("tool-call-row-1").is_none());
    assert!(cx.debug_bounds("tool-call-row-2").is_none());
    thread.update(cx, |thread, cx| thread.set_working_for_test(false, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("turn-head-1").is_some());
    assert!(cx.debug_bounds("work-group-1").is_none());
    assert!(cx.debug_bounds("agent-message-3").is_some());
}

/// A live work group always draws a single line — never stacking a Thought line above a
/// running tool call, and never flashing a separate Thinking row between completed tool calls.
#[gpui::test]
fn a_live_work_group_stays_one_line_across_thoughts_and_tools(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    show_thinking(cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Check the files".into()),
                Entry::AgentThought("Planning".into()),
            ],
            cx,
        );
        thread.set_working_for_test(true, cx);
    });
    cx.run_until_parked();
    let thought_height = cx
        .debug_bounds("work-live-1")
        .expect("live work row while thinking")
        .size
        .height;
    assert!(cx.debug_bounds("thinking-live").is_none());

    let mut running = work("read-1", acp::ToolKind::Read, None);
    if let Entry::ToolCall(tool_call) = &mut running {
        tool_call.status = acp::ToolCallStatus::InProgress;
    }
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Check the files".into()),
                Entry::AgentThought("Planning".into()),
                running,
            ],
            cx,
        );
    });
    cx.run_until_parked();
    let running_height = cx
        .debug_bounds("work-live-1")
        .expect("live work row while tool runs")
        .size
        .height;
    assert_eq!(running_height, thought_height);
    assert!(cx.debug_bounds("thinking-live").is_none());

    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Check the files".into()),
                Entry::AgentThought("Planning".into()),
                work("read-1", acp::ToolKind::Read, None),
            ],
            cx,
        );
    });
    cx.run_until_parked();
    let between_tools_height = cx
        .debug_bounds("work-live-1")
        .expect("live work row stays live between tools")
        .size
        .height;
    assert_eq!(between_tools_height, thought_height);
    assert!(cx.debug_bounds("thinking-live").is_none());
    assert!(cx.debug_bounds("work-group-1").is_none());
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

/// While the agent thinks, the live row says what about, its thought's heading in place of
/// "Thinking", even with Show thinking off; the live line stays one line, showing only the
/// call running while one runs.
#[gpui::test]
fn the_live_row_says_what_the_agent_thinks(cx: &mut TestAppContext) {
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

    // Between steps, the live line reads the thought after its last step, which Show
    // thinking hides, and stays one line.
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
    assert!(cx.debug_bounds("thinking-live").is_none());
    let thinking_height = cx
        .debug_bounds("work-live-2")
        .expect("the live line")
        .size
        .height;
    assert!(thinking_height <= px(24.), "{thinking_height:?}");
    assert!(cx.debug_bounds("work-live-label-2").is_some());
    assert_eq!(live_thought(cx).as_deref(), Some("Now the tests."));

    // A call running shows alone, never under a thought.
    let mut running = work("run-1", acp::ToolKind::Execute, None);
    if let Entry::ToolCall(tool_call) = &mut running {
        tool_call.status = acp::ToolCallStatus::InProgress;
    }
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries(running), cx);
    });
    cx.run_until_parked();
    let running_height = cx
        .debug_bounds("work-live-2")
        .expect("the live line")
        .size
        .height;
    assert_eq!(running_height, thinking_height);
    assert!(cx.debug_bounds("work-live-label-2").is_none());
    assert!(cx.debug_bounds("thinking-live").is_none());

    // Once it ends, the line goes back to the latest thought, with no Thinking row between.
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries(work("run-1", acp::ToolKind::Execute, None)), cx);
    });
    cx.run_until_parked();
    assert_eq!(
        cx.debug_bounds("work-live-2")
            .expect("the live line")
            .size
            .height,
        thinking_height
    );
    assert!(cx.debug_bounds("work-live-label-2").is_some());
    assert!(cx.debug_bounds("thinking-live").is_none());
    assert_eq!(live_thought(cx).as_deref(), Some("Reading the config"));
}

/// A run opens to its steps, closed until clicked; folded and opened again, they're as the
/// user left them, as t3code keeps a group's opened entries.
#[gpui::test]
fn a_run_opens_to_its_steps(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    show_thinking(cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Run the tests".into()),
                tool_call(acp::ToolCallStatus::Completed),
                Entry::AgentThought("Both pass.".into()),
                Entry::AgentMessage("They pass.".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    click_on("turn-head-1", cx);
    assert!(cx.debug_bounds("tool-call-row-1").is_none());
    click_on("work-group-1", cx);
    click_on("tool-call-row-1", cx);
    click_on("thinking-row-2", cx);
    assert!(cx.debug_bounds("tool-call-output-1").is_some());
    assert!(cx.debug_bounds("thinking-content-2").is_some());
    click_on("work-group-1", cx);
    assert!(cx.debug_bounds("tool-call-row-1").is_none());
    click_on("work-group-1", cx);
    assert!(cx.debug_bounds("tool-call-output-1").is_some());
    assert!(cx.debug_bounds("thinking-content-2").is_some());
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
        cx.debug_bounds("work-group-41").is_some(),
        "its work shows below it"
    );
}
