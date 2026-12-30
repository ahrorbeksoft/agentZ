//! Tests of a turn's work: its summary, folding under one line, the live row and thoughts,
//! and runs opening to their steps.

use agentz_protocol::thread::{BackgroundTask, BackgroundTaskKind};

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
            "agentz___agentz_subthread_start",
            r#"{"task": "Research"}"#,
            r#"{"threadId": 7, "childThreadId": 7}"#,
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
    // Its arrow follows its words, as a command's does, not at the row's end.
    let row = cx.debug_bounds("work-group-1").expect("the run's line");
    let arrow = cx.debug_bounds("work-group-arrow-1").expect("its arrow");
    assert_eq!(arrow.size.width, px(12.));
    assert!(arrow.left() > row.left() + px(30.), "{arrow:?} in {row:?}");
    assert!(arrow.right() < row.center().x, "{arrow:?} in {row:?}");
    click_on("work-group-1", cx);
    click_on("tool-call-row-1", cx);
    let row = cx.debug_bounds("thinking-row-2").expect("the thought");
    let arrow = cx.debug_bounds("thinking-arrow-2").expect("its arrow");
    assert!(arrow.right() < row.center().x, "{arrow:?} in {row:?}");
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

/// A running turn in a conversation longer than the view, its last run opened to its steps
/// and the conversation at its end, and how to stream more steps into it: a thought and then
/// a command running, the one before finished. Returns the run's first entry.
fn open_running_run(view: &Entity<AgentView>, steps: usize, cx: &mut VisualTestContext) -> usize {
    show_thinking(cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut entries = Vec::new();
    for _ in 0..10 {
        entries.push(Entry::UserMessage("Go on".into()));
        entries.push(Entry::AgentMessage("A long reply. ".repeat(40)));
    }
    entries.push(Entry::UserMessage("Run the tests".into()));
    entries.push(Entry::AgentMessage("Now the tests.".into()));
    let start = entries.len();
    for step in 0..steps {
        entries.push(Entry::AgentThought(format!("Thinking about step {step}.")));
        entries.push(work(&format!("run-{step}"), acp::ToolKind::Execute, None));
    }
    entries.push(running_command(steps));
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.set_working_for_test(true, cx);
    });
    cx.run_until_parked();
    click_on(leak(format!("work-live-{start}")), cx);
    view.update(cx, |view, cx| {
        view.list_state.set_follow_mode(gpui::FollowMode::Tail);
        cx.notify();
    });
    cx.run_until_parked();
    start
}

/// A running command shows in the live line in the words the agent described it with, and
/// opened, its row shows the command itself.
#[gpui::test]
fn the_live_line_describes_a_command_and_its_row_shows_it(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut running = running_command(1);
    if let Entry::ToolCall(tool_call) = &mut running {
        tool_call.title = "cargo test -p app".into();
        tool_call.raw_input = Some(
            serde_json::json!({
                "command": "cargo test -p app",
                "description": "Run the app's tests",
            })
            .to_string(),
        );
    }
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Test it".into()), running], cx);
        thread.set_working_for_test(true, cx);
    });
    cx.run_until_parked();
    let lines = view.read_with(cx, |view, cx| {
        let Some(Entry::ToolCall(tool_call)) = view.thread.read(cx).entries().get(1).cloned()
        else {
            panic!("the command's entry");
        };
        let (kind, sentence) = view.tool_call_kind(&tool_call, cx);
        (
            view.tool_call_live_line(&tool_call, &kind, sentence.as_ref(), cx)
                .plain_text(),
            view.tool_call_line(&tool_call, &kind, sentence.as_ref(), cx)
                .plain_text(),
        )
    });
    assert_eq!(lines.0, "Run the app's tests");
    assert_eq!(lines.1, "Running cargo test -p app");
}

/// Calls sent together all show as running, though Claude loads tools only once the command
/// before them ended: the live line names the command, and opened, the run says each call once,
/// in its own row, under what it did so far.
#[gpui::test]
fn a_call_waiting_behind_a_command_shows_once(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let command = running_command(1);
    let mut loading = work("load-1", acp::ToolKind::Other, None);
    if let Entry::ToolCall(tool_call) = &mut loading {
        tool_call.status = acp::ToolCallStatus::InProgress;
        tool_call.title = "ToolSearch".into();
        tool_call.tool_name = Some("ToolSearch".into());
        tool_call.raw_input = Some(
            serde_json::json!({"query": "select:agentz_secret_request,agentz_subthread_send"})
                .to_string(),
        );
    }
    let named = |view: &Entity<AgentView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let Some(Row::Group(group)) = view.rows.get(view.entry_row(1)) else {
                panic!("the turn's live run");
            };
            view.running_step(group, cx)
                .map(|tool_call| tool_call.id.0.to_string())
        })
    };
    let show = |entries: Vec<Entry>, cx: &mut VisualTestContext| {
        thread.update(cx, |thread, cx| {
            thread.set_entries_for_test(entries, cx);
            thread.set_working_for_test(true, cx);
        });
        cx.run_until_parked();
    };
    let message = || Entry::UserMessage("Test it".into());
    show(vec![message(), command.clone(), loading.clone()], cx);
    assert_eq!(named(&view, cx).as_deref(), Some("run-1"));
    assert!(cx.debug_bounds("work-live-step-1").is_some());
    // It waits for no command left running in the background: it's what runs now.
    let background = |tasks: Vec<BackgroundTask>, cx: &mut VisualTestContext| {
        thread.update(cx, |thread, cx| {
            thread.update_state_for_test(|state| state.background_tasks = tasks, cx)
        });
        cx.run_until_parked();
    };
    let left_running = BackgroundTask {
        id: "run-1".into(),
        name: "run-1".into(),
        kind: BackgroundTaskKind::Shell,
        tool_call_id: Some(acp::ToolCallId::new("run-1")),
        awaited: false,
        can_stop: true,
        stopping: false,
        started_at: crate::clock::now(),
    };
    background(vec![left_running], cx);
    assert_eq!(named(&view, cx).as_deref(), Some("load-1"));
    background(Vec::new(), cx);
    show(vec![message(), loading.clone()], cx);
    assert_eq!(named(&view, cx).as_deref(), Some("load-1"));

    show(vec![message(), command, loading], cx);
    click_on("work-live-1", cx);
    assert!(cx.debug_bounds("tool-call-row-1").is_some());
    assert!(cx.debug_bounds("tool-call-row-2").is_some());
    assert!(
        cx.debug_bounds("work-live-step-1").is_none(),
        "the line over the rows repeats neither"
    );
    assert!(cx.debug_bounds("work-live-label-1").is_some());
}

fn running_command(step: usize) -> Entry {
    let mut entry = work(&format!("run-{step}"), acp::ToolKind::Execute, None);
    if let Entry::ToolCall(tool_call) = &mut entry {
        tool_call.status = acp::ToolCallStatus::InProgress;
    }
    entry
}

/// The command running now finishes, and the agent thinks and runs the next. Returns the
/// next command's entry.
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
        thread.push_entry_for_test(Entry::AgentThought(format!("Thinking after {last}.")), cx);
        thread.push_entry_for_test(running_command(last + 2), cx);
    });
    cx.run_until_parked();
    last + 2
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

/// While a running turn's opened run shows its end, each step that comes shows in it, under
/// the rest, and the conversation stays at its end, as t3code's work group follows its end.
#[gpui::test]
fn an_opened_run_keeps_showing_its_end_as_steps_come(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    // Few enough steps that the box shows all of them.
    let start = open_running_run(&view, 2, cx);
    for _ in 0..12 {
        let running = stream_step(&view, cx);
        let steps = bounds(format!("work-group-steps-{start}"), cx);
        let row = bounds(format!("tool-call-row-{running}"), cx);
        assert!(
            steps.top() <= row.top() && row.bottom() <= steps.bottom() + px(1.),
            "step {running} shows in the run, {row:?} in {steps:?}"
        );
        let composer = bounds("composer".into(), cx);
        assert!(steps.bottom() <= composer.top(), "the run is in view");
        assert!(view.read_with(cx, |view, _| view.list_state.is_following_tail()));
    }
    // Past 18 rem, it scrolls.
    let steps = bounds(format!("work-group-steps-{start}"), cx);
    assert!(steps.size.height < px(24. * 26.));
}

/// Scrolled up in an opened run, or in the conversation, steps coming move nothing in view.
#[gpui::test]
fn steps_coming_move_nothing_scrolled_up(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let start = open_running_run(&view, 15, cx);
    let live = format!("work-live-{start}");
    // Down to the run's end, then up from it.
    scroll_over(format!("work-group-steps-{start}"), -2000., cx);
    scroll_over(format!("work-group-steps-{start}"), 48., cx);
    // One in the box: those out of it aren't drawn.
    let shown = format!("tool-call-row-{}", start + 25);
    let row = bounds(shown.clone(), cx);
    let line = bounds(live.clone(), cx);
    for _ in 0..3 {
        stream_step(&view, cx);
        assert_eq!(bounds(shown.clone(), cx), row);
        assert_eq!(bounds(live.clone(), cx), line);
    }

    // The conversation scrolled up from its end.
    scroll_over("conversation-row-21".into(), 100., cx);
    let line = bounds(live.clone(), cx);
    for _ in 0..3 {
        stream_step(&view, cx);
        assert_eq!(bounds(live.clone(), cx), line);
    }
}

/// A step opened in an opened run that's scrolled stays where it was, opening under its row,
/// and the run grows by it, as t3code's does, instead of the run showing every step from its
/// first and pushing the step out of view.
#[gpui::test]
fn a_step_opens_where_it_is_in_a_scrolled_run(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let start = open_running_run(&view, 15, cx);
    scroll_over(format!("work-group-steps-{start}"), -2000., cx);
    let steps = bounds(format!("work-group-steps-{start}"), cx);
    // The last thought but one, near the run's end.
    let entry = start + 26;
    let row = bounds(format!("thinking-row-{entry}"), cx);
    assert!(steps.contains(&row.center()));
    click_on(leak(format!("thinking-row-{entry}")), cx);
    assert_eq!(
        bounds(format!("thinking-row-{entry}"), cx),
        row,
        "it stays put"
    );
    assert!(
        cx.debug_bounds(leak(format!("thinking-content-{entry}")))
            .is_some()
    );
    let opened = bounds(format!("work-group-steps-{start}"), cx);
    assert!(opened.size.height > steps.size.height, "the run grew by it");
    assert_eq!(opened.top(), steps.top());
    // The rows after it still show, under it.
    let next = bounds(format!("tool-call-row-{}", entry + 1), cx);
    assert!(next.top() >= row.bottom() && next.bottom() <= opened.bottom() + px(1.));

    click_on(leak(format!("thinking-row-{entry}")), cx);
    assert_eq!(bounds(format!("thinking-row-{entry}"), cx), row);
    assert_eq!(bounds(format!("work-group-steps-{start}"), cx), steps);
}

/// Closing an animated tool call in a scrolled run must not record its still-shrinking height as
/// its closed height (which would inflate the overflow spacer and clip/jump the rows below).
#[gpui::test]
fn closing_a_tool_call_in_a_scrolled_run_does_not_jump_or_clip(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let start = open_running_run(&view, 15, cx);
    // Give the penultimate tool call multi-line output so opening and closing animates cleanly.
    let entry = start + 27;
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        let mut updated = thread.entries()[entry].clone();
        if let Entry::ToolCall(call) = &mut updated {
            call.text = vec!["line 1\nline 2\nline 3\nline 4\nline 5\nline 6".into()];
        }
        thread.replace_entry_for_test(entry, updated, cx);
    });
    cx.run_until_parked();

    scroll_over(format!("work-group-steps-{start}"), -2000., cx);
    let closed_steps = bounds(format!("work-group-steps-{start}"), cx);
    let row = bounds(format!("tool-call-row-{entry}"), cx);
    assert!(closed_steps.contains(&row.center()));

    // Open the tool call and let its open animation settle.
    click_on(leak(format!("tool-call-row-{entry}")), cx);
    cx.executor().advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    let opened_steps = bounds(format!("work-group-steps-{start}"), cx);
    assert!(opened_steps.size.height > closed_steps.size.height);

    // Click to close and inspect mid-animation: the box must shrink smoothly between its open
    // and closed heights — never shrinking below `closed_steps` and clipping the rows below.
    let toggle_bounds = bounds(format!("tool-call-row-{entry}"), cx);
    cx.simulate_click(toggle_bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    for _ in 0..3 {
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        let mid_steps = bounds(format!("work-group-steps-{start}"), cx);
        assert!(
            mid_steps.size.height >= closed_steps.size.height - px(1.),
            "closing shrank the steps box below its closed height: {mid_steps:?} < {closed_steps:?}"
        );
        let last_row = bounds(format!("tool-call-row-{}", start + 29), cx);
        assert!(
            last_row.bottom() <= mid_steps.bottom() + px(1.),
            "closing clipped the row below out of the steps box: {last_row:?} vs {mid_steps:?}"
        );
    }

    // Once the close animation completes, the box settles back to its closed height.
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
    let final_steps = bounds(format!("work-group-steps-{start}"), cx);
    assert!(
        (final_steps.size.height - closed_steps.size.height).abs() <= px(1.),
        "box did not settle back to its closed height: {final_steps:?} vs {closed_steps:?}"
    );
}

/// Scroll to End's pill over a row: a click on it goes to the end, and doesn't fold or open
/// the row under it too.
#[gpui::test]
fn the_scroll_to_end_pill_takes_its_click(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let start = open_running_run(&view, 15, cx);
    scroll_over("conversation-row-21".into(), 300., cx);
    let pill = bounds("scroll-to-end".into(), cx);
    let under = (start..start + 31)
        .flat_map(|entry| {
            [
                format!("tool-call-row-{entry}"),
                format!("thinking-row-{entry}"),
            ]
        })
        .chain([format!("work-live-{start}")])
        .find(|row| {
            cx.debug_bounds(leak(row.clone()))
                .is_some_and(|row| row.contains(&pill.center()))
        });
    assert!(under.is_some(), "a row is under the pill");
    let opened = |view: &Entity<AgentView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            (
                view.opened_groups.clone(),
                view.toggled_tool_calls.clone(),
                view.toggled_thoughts.clone(),
            )
        })
    };
    let before = opened(&view, cx);
    click_on("scroll-to-end", cx);
    assert_eq!(opened(&view, cx), before);
    assert!(view.read_with(cx, |view, _| view.list_state.is_following_tail()));
}

/// Two opened runs in the same thread keep independent scroll positions and don't share a
/// scrollbar state, and their steps sit cleanly below their header lines.
#[gpui::test]
fn two_opened_runs_scroll_independently(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut entries = vec![Entry::UserMessage("Do two phases".into())];
    let first_start = entries.len();
    for index in 0..16 {
        entries.push(work(&format!("a-{index}"), acp::ToolKind::Execute, None));
    }
    entries.push(Entry::AgentMessage("Phase one done.".into()));
    let second_start = entries.len();
    for index in 0..16 {
        entries.push(work(&format!("b-{index}"), acp::ToolKind::Execute, None));
    }
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.set_working_for_test(true, cx);
    });
    cx.run_until_parked();

    click_on(leak(format!("work-group-{first_start}")), cx);
    click_on(leak(format!("work-live-{second_start}")), cx);

    let first_header = bounds(format!("work-group-{first_start}"), cx);
    let first_steps = bounds(format!("work-group-steps-{first_start}"), cx);
    assert!(
        first_steps.top() > first_header.bottom(),
        "steps start below the group header"
    );

    scroll_over(format!("work-group-steps-{first_start}"), -200., cx);
    let (first_offset, second_offset) = view.read_with(cx, |view, _| {
        let scrolls = view.group_scrolls.borrow();
        (
            scrolls[&first_start].offset().y,
            scrolls[&second_start].offset().y,
        )
    });
    assert!(first_offset < px(-10.), "first run scrolled down");
    assert_eq!(second_offset, px(0.), "second run stayed at its top");
}

#[test]
fn live_thought_line_bounds_oversized_traces() {
    let mut huge = String::from("**Heading**\n\n");
    huge.push_str(&"word ".repeat(5_000));
    assert_eq!(live_thought_line(&huge), "Heading");

    let huge_prose = "a".repeat(20_000);
    assert!(live_thought_line(&huge_prose).len() <= 8_192);
}
