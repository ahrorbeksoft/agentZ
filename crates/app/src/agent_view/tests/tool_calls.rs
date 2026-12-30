//! Tests of tool call rows: what they open to, their input and output, edits' diffs, and
//! agentZ's own tools.

use super::*;

/// A finished publish is the artifact's card, whose icon-only menu names itself under the
/// pointer.
#[gpui::test]
fn an_artifact_cards_menu_has_a_tooltip(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let now = crate::clock::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64);
    client.update(cx, |client, cx| {
        client.set_artifacts_for_test(
            agentz_protocol::artifacts::Artifacts {
                artifacts: vec![Artifact {
                    id: ArtifactId("art".into()),
                    title: "Checkout redesign".into(),
                    kind: ArtifactKind::Design,
                    versions: vec![agentz_protocol::artifacts::ArtifactVersion {
                        published_at: now,
                        bytes: 1,
                        files: Vec::new(),
                    }],
                    thread_id: Some(ThreadId(2)),
                    project_id: Some(ProjectId(1)),
                    agent_id: None,
                    preview: String::new(),
                    design: None,
                    frame_key: "key".into(),
                }],
                pages: None,
            },
            cx,
        )
    });
    let publish = mcp_call(
        "mcp__agentz__agentz_design_publish",
        "{}",
        r#"{"artifactId":"art","version":1}"#,
    );
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Design it".into()), publish], cx)
    });
    cx.run_until_parked();
    open_work(&view, cx);

    let card = cx
        .debug_bounds("artifact-card-1")
        .expect("the artifact's card");
    let menu = gpui::point(card.right() - px(12.), card.center().y);
    assert!(cx.debug_bounds("tooltip-Artifact Options").is_none());
    cx.simulate_mouse_move(menu, None, gpui::Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tooltip-Artifact Options").is_some());

    // On a phone the whole card is on the screen, its menu at the end of it too.
    let width = px(390.);
    cx.simulate_resize(gpui::size(width, px(844.)));
    cx.run_until_parked();
    let card = cx
        .debug_bounds("artifact-card-1")
        .expect("the artifact's card");
    assert!(card.left() >= px(0.) && card.right() <= width, "{card:?}");
}

/// An export that fails says so, where the save dialog closed as if the file were there; one
/// the user cancels says nothing.
#[gpui::test]
fn an_artifacts_export_says_when_it_fails(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.answer_for_test(|request| {
            matches!(request, Request::Artifact(_)).then_some(Response::Ok)
        })
    });
    let export = |picked: Option<&str>, cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            view.export_artifact(
                ArtifactId("art".into()),
                1,
                "Checkout benchmarks",
                ArtifactKind::Document,
                cx,
            )
        });
        let picked = picked.map(std::path::PathBuf::from);
        cx.simulate_new_path_selection(|_| picked);
        cx.run_until_parked();
        view.read_with(cx, |view, _| view.attachment_error.clone())
    };
    assert_eq!(export(None, cx), None);
    let error = export(Some("/tmp/demo/benchmarks.md"), cx).expect("the export's error");
    assert!(error.starts_with("Couldn't export the artifact"), "{error}");
}

/// t3code's compact row: closed until clicked, then its output shows under it.
#[gpui::test]
fn a_tool_call_is_a_row_that_opens_to_its_output(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Run the tests".into()),
                tool_call(acp::ToolCallStatus::Completed),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    open_work(&view, cx);
    let row = cx
        .debug_bounds("tool-call-row-1")
        .expect("the tool call's row");
    assert!(cx.debug_bounds("tool-call-output-1").is_none());
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
    assert!(cx.debug_bounds("tool-call-output-1").is_some());

    // A command over several lines still takes one.
    let mut multi_line = tool_call(acp::ToolCallStatus::Completed);
    if let Entry::ToolCall(tool_call) = &mut multi_line {
        tool_call.id = acp::ToolCallId::new("call-3");
        tool_call.title = "cd src &&\n  npm test \\\n    --watch".into();
    }
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![Entry::UserMessage("Run the tests".into()), multi_line],
            cx,
        )
    });
    cx.run_until_parked();
    let multi_line_row = cx
        .debug_bounds("tool-call-row-1")
        .expect("the multi-line command's row");
    assert_eq!(multi_line_row.size.height, row.size.height);

    // An edit's row counts its lines.
    let edit = Entry::ToolCall(ToolCall {
        diffs: vec![FileDiff {
            path: "/tmp/demo/total.ts".into(),
            old_text: Some("a\nb\n".into()),
            new_text: "a\nc\nd\n".into(),
            start_line: None,
        }],
        ..ToolCall::new(
            acp::ToolCallId::new("call-2"),
            "Edit total.ts".into(),
            acp::ToolKind::Edit,
            acp::ToolCallStatus::Completed,
        )
    });
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Edit it".into()), edit], cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool-call-row-1").is_some());
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.tool_diff_stats.get(&acp::ToolCallId::new("call-2")),
            Some(&(2, 1))
        );
    });
}

/// An opened row shows its output; what the agent sent is on the row's menu, and shows at
/// the block's foot without closing it (`design/tool-calls-4`, raw A).
#[gpui::test]
fn what_the_agent_sent_shows_under_an_opened_call(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("File it".into()),
                mcp_call(
                    "github___create_issue",
                    r#"{"title": "Flaky test"}"#,
                    "Created issue #12",
                ),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    open_work(&view, cx);
    let row = cx
        .debug_bounds("tool-call-row-1")
        .expect("the tool call's row");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
    assert!(cx.debug_bounds("tool-call-output-1").is_some());
    assert!(cx.debug_bounds("tool-call-sent-1").is_none());
    view.update(cx, |view, cx| {
        view.toggle_sent(1, acp::ToolCallId::new("github___create_issue"), cx)
    });
    cx.run_until_parked();
    settle_motion(cx);
    assert!(cx.debug_bounds("tool-call-sent-1").is_some());
    assert!(cx.debug_bounds("tool-call-output-1").is_some());
}

/// A subthread agentZ started ends in "Open".
#[gpui::test]
fn agentzs_tools_open_what_they_made(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Delegate it".into()),
                mcp_call(
                    "agentz___agentz_subthread_start",
                    r#"{"task": "Research the bug", "title": "Research"}"#,
                    r#"{"threadId": 7, "childThreadId": 7, "title": "Research"}"#,
                ),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    // This machine doesn't know the subthread, so its call has no card.
    assert!(cx.debug_bounds("tool-call-open-1").is_some());
}

/// agentZ's tools say what came of them after their sentence, and open to it in words
/// (`design/agentz-tools`, topics 2 and 4), with no JSON until it's asked for.
#[gpui::test]
fn agentzs_tools_say_what_came_back_in_words(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("What's going on?".into()),
                mcp_call(
                    "agentz___agentz_thread_list",
                    "{}",
                    r#"{"threads": [{"threadId": 412, "title": "Fix flaky login test",
                            "status": "running", "agentName": "Claude Agent",
                            "lastActivityAt": "2025-10-09T18:02:11Z"}]}"#,
                ),
                Entry::AgentMessage("One thread.".into()),
                mcp_call(
                    "agentz___agentz_command_run",
                    r#"{"command": "cargo test"}"#,
                    r#"{"exitCode": 0, "output": "running 2 tests\ntest result: ok\n"}"#,
                ),
                Entry::AgentMessage("They pass.".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    open_work(&view, cx);
    for selector in ["tool-call-result-1", "tool-call-result-3"] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector} is shown");
    }
    click("tool-call-row-1", cx);
    assert!(cx.debug_bounds("tool-call-words-1").is_some());
    assert!(cx.debug_bounds("tool-call-sent-1").is_none());
}

pub(super) fn completed_call(
    id: &str,
    title: &str,
    kind: acp::ToolKind,
    output: Option<&str>,
) -> ToolCall {
    ToolCall {
        text: output.into_iter().map(str::to_string).collect(),
        ..ToolCall::new(
            acp::ToolCallId::new(id.to_string()),
            title.into(),
            kind,
            acp::ToolCallStatus::Completed,
        )
    }
}

/// An edit opens to its diffs (`design/tool-calls-2`): an edit of several files has a
/// header per file; one file's row says it already, with no header over its diff.
#[gpui::test]
fn an_edit_opens_to_its_diffs(cx: &mut TestAppContext) {
    use acp::ToolKind::Edit;
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut edit = completed_call("edit", "Edit", Edit, None);
    edit.diffs = vec![
        FileDiff {
            path: "/tmp/demo/total.ts".into(),
            old_text: Some("a\nb\nc\n".into()),
            new_text: "a\nB\nc\n".into(),
            start_line: Some(10),
        },
        FileDiff {
            path: "/tmp/demo/round.ts".into(),
            old_text: Some("x\n".into()),
            new_text: "y\n".into(),
            start_line: Some(1),
        },
    ];
    let mut one_file = completed_call("one-file", "Edit", Edit, None);
    one_file.diffs = vec![FileDiff {
        path: "/tmp/demo/only.ts".into(),
        old_text: Some("p\n".into()),
        new_text: "q\n".into(),
        start_line: Some(1),
    }];
    // Each between messages, so none folds into a run.
    let mut entries = vec![Entry::UserMessage("Go".into())];
    for tool_call in [edit, one_file] {
        entries.push(Entry::ToolCall(tool_call));
        entries.push(Entry::AgentMessage("Next.".into()));
    }
    thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
    cx.run_until_parked();
    open_work(&view, cx);
    click("tool-call-row-1", cx);
    assert!(cx.debug_bounds("tool-diff-header-1-0").is_some());
    click("tool-call-row-1", cx);

    // An edit of one file has one header: its row.
    click("tool-call-row-3", cx);
    assert!(cx.debug_bounds("tool-diff-3-0").is_some());
    assert!(cx.debug_bounds("tool-diff-header-3-0").is_none());
}

/// A diff's long lines scroll sideways inside the card (`design/mobile-view`, topic 7):
/// a horizontal scroll over the diff moves the lines, not the card.
#[gpui::test]
fn a_diffs_long_lines_scroll_sideways(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![Entry::UserMessage("Edit it".into()), long_line_edit()],
            cx,
        )
    });
    cx.run_until_parked();
    open_work(&view, cx);
    click("tool-call-row-1", cx);
    assert_diff_scrolls_sideways(cx);
}

/// A finished turn folds under one line; opened, its run of calls is one line, which opens
/// to its calls, a failed one marked.
#[gpui::test]
fn a_folded_turn_opens_to_its_runs_and_their_calls(cx: &mut TestAppContext) {
    use acp::ToolKind::{Edit, Execute};
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut failed = completed_call("test", "npm test", Execute, Some("FAIL\nExit code 1"));
    failed.status = acp::ToolCallStatus::Failed;
    let Entry::ToolCall(created) = work("create", Edit, Some("/tmp/demo/new.ts")) else {
        panic!("a tool call");
    };
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Go".into()),
                Entry::ToolCall(failed),
                Entry::ToolCall(created),
                Entry::AgentMessage("Done.".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("work-group-1").is_none());
    click("turn-head-1", cx);
    assert!(cx.debug_bounds("tool-call-row-1").is_none());
    click("work-group-1", cx);
    assert!(cx.debug_bounds("tool-call-status-1").is_some());
    assert!(cx.debug_bounds("tool-call-row-2").is_some());
    // The reply stays under the turn's line, folded or not.
    click("turn-head-1", cx);
    assert!(cx.debug_bounds("work-group-1").is_none());
    assert!(cx.debug_bounds("agent-message-3").is_some());
}

/// A failed command's row ends in its mark, and opens to `$ command`, its output and the
/// exit code at the foot (`design/tool-calls-4`, command-output B).
#[gpui::test]
fn an_opened_command_is_a_terminal_card(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut command = completed_call(
        "test",
        "npm test",
        acp::ToolKind::Execute,
        Some("FAIL src/cart\nExit code 1"),
    );
    command.status = acp::ToolCallStatus::Failed;
    command.raw_input =
        Some("```json\n{\"command\": \"npm test\", \"cwd\": \"/tmp/demo\"}\n```".into());
    command.duration = Some(Duration::from_millis(400));
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![Entry::UserMessage("Go".into()), Entry::ToolCall(command)],
            cx,
        )
    });
    cx.run_until_parked();
    open_work(&view, cx);
    assert!(cx.debug_bounds("tool-call-status-1").is_some());
    click("tool-call-row-1", cx);
    assert!(cx.debug_bounds("tool-call-card-1").is_some());
    let command = cx.debug_bounds("tool-call-command-1").expect("the command");
    let exit = cx.debug_bounds("tool-call-exit-1").expect("the exit code");
    assert!(command.bottom() <= exit.top());
    assert!(cx.debug_bounds("tool-call-status-1").is_some());
}

/// A script's line numbers take one row each, two digits too, and stay on the first row of
/// a line that wraps.
#[gpui::test]
fn a_scripts_line_numbers_stay_whole(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let long = "word ".repeat(80);
    let script: Vec<String> = (1..=12)
        .map(|line| match line {
            1 => format!("echo {long}"),
            _ => format!("echo {line}"),
        })
        .collect();
    let mut command = completed_call("script", "bash", acp::ToolKind::Execute, Some("done"));
    command.raw_input = Some(serde_json::json!({ "command": script.join("\n") }).to_string());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![Entry::UserMessage("Go".into()), Entry::ToolCall(command)],
            cx,
        )
    });
    cx.run_until_parked();
    open_work(&view, cx);
    click("tool-call-row-1", cx);
    let one = cx
        .debug_bounds("tool-call-line-number-1-1")
        .expect("line 1's number");
    let ten = cx
        .debug_bounds("tool-call-line-number-1-10")
        .expect("line 10's number");
    let two = cx
        .debug_bounds("tool-call-line-number-1-2")
        .expect("line 2's number");
    assert_eq!(ten.size.height, two.size.height, "10 takes one row");
    assert_eq!(one.size.height, two.size.height, "1 takes one row");
    // Line 1 wraps, so line 2 starts rows below where 1's number sits.
    assert!(two.top() - one.top() > one.size.height * 2.);
}

#[test]
fn a_read_file_is_one_code_block() {
    assert_eq!(
        as_code_block("<!doctype html>\n<html lang=\"en\">\n"),
        "```\n<!doctype html>\n<html lang=\"en\">\n```"
    );
    // A fence inside the file doesn't end the block.
    assert_eq!(
        as_code_block("# Notes\n```rust\nfn main() {}\n```"),
        "````\n# Notes\n```rust\nfn main() {}\n```\n````"
    );
    // Claude's read is fenced already.
    let fenced = "```\n1\tfn main() {}\n```";
    assert_eq!(as_code_block(fenced), fenced);
    // A markdown file that opens and ends with code isn't one block.
    assert_eq!(
        as_code_block("```\na\n```\nText\n```\nb\n```"),
        "````\n```\na\n```\nText\n```\nb\n```\n````"
    );
    assert_eq!(as_code_block(""), "");
    // The fence outgrows the longest run, wherever it is, and a run ending the text.
    assert_eq!(
        as_code_block("a ` b ```` c ``"),
        "`````\na ` b ```` c ``\n`````"
    );
    assert_eq!(as_code_block("x ``````"), "```````\nx ``````\n```````");
}

/// While output streams, its fence stays open at the end, so the next chunk is a suffix of the
/// markdown source rather than text inserted before a moving closing fence.
#[test]
fn streaming_output_appends_inside_its_open_fence() {
    let first = as_streaming_code_block("PASS one");
    let next = as_streaming_code_block(
        "PASS one
PASS two",
    );
    assert!(next.starts_with(first.as_ref()));
    assert_eq!(as_code_block("PASS one"), format!("{first}\n```"));
}

/// Every tool's output shows as it was printed, not as markdown: a read's file, and a
/// command's output with lines markdown would turn into a dash and bullets.
#[gpui::test]
fn tool_output_shows_as_printed(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut read = tool_call(acp::ToolCallStatus::Completed);
    if let Entry::ToolCall(tool_call) = &mut read {
        tool_call.kind = acp::ToolKind::Read;
        tool_call.title = "Read /tmp/demo/index.html".into();
        tool_call.text = vec!["<!doctype html>\n<html lang=\"en\">".into()];
    }
    let mut command = tool_call(acp::ToolCallStatus::Completed);
    if let Entry::ToolCall(tool_call) = &mut command {
        tool_call.id = acp::ToolCallId::new("diff");
        tool_call.kind = acp::ToolKind::Execute;
        tool_call.title = "git diff".into();
        tool_call.text = vec!["--- a/docs/backlog.md\n+++ b/docs/backlog.md\n- **old**".into()];
    }
    let mut progress = tool_call(acp::ToolCallStatus::Completed);
    if let Entry::ToolCall(tool_call) = &mut progress {
        tool_call.id = acp::ToolCallId::new("progress");
        tool_call.kind = acp::ToolKind::Execute;
        tool_call.title = "npm ci".into();
        tool_call.text = vec!["Fetching 1/2\rFetching 2/2\n\u{1b}[32mok\u{1b}[0m".into()];
    }
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Read it".into()),
                read,
                command,
                progress,
            ],
            cx,
        )
    });
    cx.run_until_parked();
    let source = |entry: usize, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.markdowns
                .get(&(entry, 1))
                .map(|markdown| markdown.read(cx).source().to_string())
        })
    };
    assert_eq!(
        source(1, cx).as_deref(),
        Some("```\n<!doctype html>\n<html lang=\"en\">\n```")
    );
    assert_eq!(
        source(2, cx).as_deref(),
        Some("```\n--- a/docs/backlog.md\n+++ b/docs/backlog.md\n- **old**\n```")
    );
    // As a terminal would show it: a progress line as last drawn, and no color codes.
    assert_eq!(source(3, cx).as_deref(), Some("```\nFetching 2/2\nok\n```"));
}

/// A row says what came of its file, and its path is in the code font, also in a title the
/// agent wrote; what else that title says stays as given.
#[gpui::test]
fn a_file_row_says_what_came_of_it(cx: &mut TestAppContext) {
    use crate::tool_calls::LabelPart::{Code, Name, Words};
    use acp::ToolKind::{Delete, Edit, Move, Read};
    let (view, cx) = open(2, false, cx);
    let folder = view
        .read_with(cx, |view, cx| {
            view.store.read(cx).thread_folder(view.thread_id)
        })
        .expect("the thread's folder");
    let parts = |call: ToolCall, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let (kind, sentence) = view.tool_call_kind(&call, cx);
            view.tool_call_line(&call, &kind, sentence.as_ref(), cx)
                .parts
        })
    };
    let words = |text: &str| Words(text.to_string());
    let code = |text: &str| Code(text.to_string());
    let at = |title: &str, kind: acp::ToolKind, paths: &[&str]| {
        let mut call = completed_call("file", title, kind, None);
        call.locations = paths.iter().map(|path| folder.join(path)).collect();
        call
    };

    let edit = |old_text: Option<&str>| ToolCall {
        diffs: vec![FileDiff {
            path: folder.join("src/round.ts"),
            old_text: old_text.map(str::to_string),
            new_text: "a\n".into(),
            start_line: None,
        }],
        ..at("Write", Edit, &[])
    };
    assert_eq!(
        parts(edit(None), cx),
        [words("Created"), code("src/round.ts")]
    );
    assert_eq!(
        parts(edit(Some("b\n")), cx),
        [words("Edited"), code("src/round.ts")]
    );

    let moved = format!("Move {}/src/cart.ts (a copy)", folder.display());
    assert_eq!(
        parts(at(&moved, Move, &["src/cart.ts"]), cx),
        [words("Moved"), code("src/cart.ts"), words("(a copy)")]
    );
    assert_eq!(
        parts(at("Delete src/old.ts", Delete, &["src/old.ts"]), cx),
        [words("Deleted"), code("src/old.ts")]
    );
    assert_eq!(
        parts(
            at("Move src/a.ts to src/b.ts", Move, &["src/b.ts", "src/a.ts"]),
            cx
        ),
        [
            words("Moved"),
            code("src/a.ts"),
            words("to"),
            code("src/b.ts")
        ]
    );
    // One still running hasn't deleted it, a longer path isn't the call's, and without a path
    // the title is the agent's.
    let running = ToolCall {
        status: acp::ToolCallStatus::InProgress,
        ..at("Delete src/old.ts", Delete, &["src/old.ts"])
    };
    assert_eq!(parts(running, cx), [words("Delete"), code("src/old.ts")]);
    assert_eq!(
        parts(at("Read src/cart.tsx", Read, &["src/cart.ts"]), cx),
        [Name("Read src/cart.tsx".into())]
    );
    assert_eq!(
        parts(at("Clean up src/old.ts", Delete, &[]), cx),
        [Name("Clean up src/old.ts".into())]
    );
}

/// A command's row says "Ran" or "Running" and the command, from Claude Agent's title in
/// backticks and Codex's bare one, and a title that has its verb already, as Devin's do,
/// shows as given instead of under a second one.
#[gpui::test]
fn a_command_says_what_it_did_once(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let line = |title: &str, status: acp::ToolCallStatus, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let tool_call = ToolCall::new(
                acp::ToolCallId::new("run"),
                title.into(),
                acp::ToolKind::Execute,
                status,
            );
            let (kind, sentence) = view.tool_call_kind(&tool_call, cx);
            view.tool_call_line(&tool_call, &kind, sentence.as_ref(), cx)
                .plain_text()
        })
    };
    use acp::ToolCallStatus::{Completed, InProgress};
    assert_eq!(line("`npm test`", Completed, cx), "Ran npm test");
    assert_eq!(line("`npm test`", InProgress, cx), "Running npm test");
    assert_eq!(
        line("cargo test --all", Completed, cx),
        "Ran cargo test --all"
    );
    assert_eq!(
        line("cargo test --all", InProgress, cx),
        "Running cargo test --all"
    );
    assert_eq!(line("Ran grep", Completed, cx), "Ran grep");
    assert_eq!(
        line("Ran python3, grep, heavy", InProgress, cx),
        "Ran python3, grep, heavy"
    );
    assert_eq!(
        line("Running cargo build", InProgress, cx),
        "Running cargo build"
    );
    // A command that only starts with the letters runs as any other.
    assert_eq!(line("Rancher status", Completed, cx), "Ran Rancher status");
    // Already-phrased execute titles (as Devin emits) never get a second "Ran " verb.
    assert_eq!(
        line("Searched for mod in ./crates/app", Completed, cx),
        "Searched for mod in crates/app"
    );
    assert_eq!(
        line("Read lines 110-240 in ./crates/app/lib.rs", Completed, cx),
        "Read crates/app/lib.rs lines 110–240"
    );
    // An abbreviated binary title ("Ran git") expands to its full `raw_input.command`.
    let expanded = view.read_with(cx, |view, cx| {
        let mut call = ToolCall::new(
            acp::ToolCallId::new("git"),
            "Ran git".into(),
            acp::ToolKind::Execute,
            Completed,
        );
        call.raw_input = Some("```json\n{\"command\": \"git status && git log -n 5\"}\n```".into());
        let (kind, sentence) = view.tool_call_kind(&call, cx);
        view.tool_call_line(&call, &kind, sentence.as_ref(), cx)
            .plain_text()
    });
    assert_eq!(expanded, "Ran git status && git log -n 5");
}

/// One of agentZ's own tools that was cut off by a stopped turn, or that the user denied,
/// didn't happen: its row reads as what was asked, not as going on.
#[gpui::test]
fn an_agentz_tool_that_was_cut_off_doesnt_go_on(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let line = |change: fn(&mut ToolCall), cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let mut wait = ToolCall::new(
                acp::ToolCallId::new("wait"),
                "mcp__agentz__agentz_background_wait".into(),
                acp::ToolKind::Other,
                acp::ToolCallStatus::InProgress,
            );
            change(&mut wait);
            let (kind, sentence) = view.tool_call_kind(&wait, cx);
            view.tool_call_line(&wait, &kind, sentence.as_ref(), cx)
                .plain_text()
        })
    };
    assert_eq!(line(|_| {}, cx), "Marking background work to wait on…");
    assert_eq!(
        line(|wait| wait.stopped = true, cx),
        "Wait on background work"
    );
    let denied = |wait: &mut ToolCall| {
        wait.status = acp::ToolCallStatus::Completed;
        wait.answer = Some(ToolAnswer::Chose(
            agentz_protocol::thread::PermissionOption {
                id: acp::PermissionOptionId::new("no"),
                name: "No".into(),
                kind: acp::PermissionOptionKind::RejectOnce,
            },
        ));
    };
    assert_eq!(line(denied, cx), "Wait on background work");
}

/// A search that sent no results doesn't open to a blank card: it has no chevron, says so
/// on its row, and clicking it opens nothing (`design/tool-calls-4`, empty A).
#[gpui::test]
fn a_tool_call_without_output_doesnt_open(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut search = ToolCall::new(
        acp::ToolCallId::new("search-empty"),
        "Search for 'foo'".into(),
        acp::ToolKind::Search,
        acp::ToolCallStatus::Completed,
    );
    search.raw_input = Some("```json\n{\"query\": \"foo\", \"path\": \"crates/app\"}\n```".into());
    let outcome = |search: &ToolCall, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let (kind, sentence) = view.tool_call_kind(search, cx);
            view.tool_call_line(search, &kind, sentence.as_ref(), cx)
                .outcome
        })
    };
    assert_eq!(outcome(&search, cx).as_deref(), Some("results not sent"));
    // Cut off with its turn, it has none to send.
    let mut stopped = search.clone();
    stopped.status = acp::ToolCallStatus::InProgress;
    stopped.stopped = true;
    assert_eq!(outcome(&stopped, cx), None);
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Search it".into()),
                Entry::ToolCall(search),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    open_work(&view, cx);
    assert!(cx.debug_bounds("tool-call-chevron-1").is_none());
    let row = cx.debug_bounds("tool-call-row-1").expect("the search row");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
    assert!(cx.debug_bounds("tool-call-card-1").is_none());
}

/// A written file of thousands of lines makes only the lines in view: all of them were compared
/// and laid out on every frame its card was near the view.
#[gpui::test]
fn an_opened_edit_makes_only_the_lines_in_view(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut edit = completed_call("write", "Write", acp::ToolKind::Edit, None);
    edit.diffs = vec![FileDiff {
        path: "/tmp/demo/long.ts".into(),
        old_text: None,
        new_text: "const line = 1;\n".repeat(3_000),
        start_line: Some(1),
    }];
    let entries = |edit: &ToolCall| {
        vec![
            Entry::UserMessage("Write it".into()),
            Entry::ToolCall(edit.clone()),
            Entry::AgentMessage("Done.".into()),
        ]
    };
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries(&edit), cx)
    });
    cx.run_until_parked();
    open_work(&view, cx);
    click("tool-call-row-1", cx);

    let lines = |cx: &mut VisualTestContext| {
        cx.debug_bounds("tool-diff-lines-1-0")
            .expect("the diff's lines")
            .size
            .height
    };
    // Every line made, wherever it is, with the longest, which is made unseen for its width.
    let made = |cx: &mut VisualTestContext| {
        let frame = cx.update(|window, _| window.painted_frame());
        let is_line = |(shown, _): &&(String, String)| shown.starts_with("text \"const line");
        frame.iter().filter(is_line).count()
    };
    assert_eq!(lines(cx), px(3_000. * 18.));
    assert!((15..40).contains(&made(cx)), "{} lines", made(cx));
    // The card shows the edit as it is now.
    edit.diffs[0].new_text = "const line = 2;\n".repeat(4);
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries(&edit), cx)
    });
    cx.run_until_parked();
    assert_eq!(lines(cx), px(4. * 18.));
    assert_eq!(made(cx), 4 + 1);

    // Two changes far apart, each with three lines beside it, and a row for those between.
    let written = |line: &str| format!("{line}\n{}{line}\n", "const line = 3;\n".repeat(20));
    edit.diffs[0].old_text = Some(written("before"));
    edit.diffs[0].new_text = written("after");
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries(&edit), cx)
    });
    cx.run_until_parked();
    assert_eq!(lines(cx), px(11. * 18.));
    let between = cx.debug_bounds("tool-diff-gap-1-0-0").expect("the row");
    assert_eq!(between.size.height, px(18.));
    let first = cx.debug_bounds("tool-diff-line-1-0").expect("a line");
    assert_eq!(between.top() - first.top(), px(5. * 18.));
}

/// The widest line sets how far an edit's lines scroll sideways, whatever it's written in: a
/// Cyrillic comment has more bytes than a line of code twice as wide, whose end was out of
/// reach.
#[gpui::test]
fn an_edits_widest_line_is_scrolled_to_its_end(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let code = "n".repeat(220);
    let width = |comment: &str, cx: &mut VisualTestContext| {
        let mut edit = completed_call("edit", "Edit", acp::ToolKind::Edit, None);
        edit.diffs = vec![FileDiff {
            path: "/tmp/demo/long.ts".into(),
            old_text: None,
            new_text: format!("// {comment}\nlet new = \"{code}\";\n"),
            start_line: Some(1),
        }];
        let entries = vec![
            Entry::UserMessage("Edit it".into()),
            Entry::ToolCall(edit),
            Entry::AgentMessage("Done.".into()),
        ];
        thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
        cx.run_until_parked();
        if cx.debug_bounds("tool-diff-lines-1-0").is_none() {
            open_work(&view, cx);
            click("tool-call-row-1", cx);
        }
        let lines = cx.debug_bounds("tool-diff-lines-1-0");
        lines.expect("the diff's lines").size.width
    };
    let latin = width("the total", cx);
    assert_eq!(width(&"итог".repeat(40), cx), latin);
}

/// A long diff line is wider than its card and scrolls sideways inside it, while a vertical
/// wheel keeps scrolling the conversation (`design/mobile-view`, topic 7 A).
#[gpui::test]
fn a_long_diff_line_scrolls_sideways(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(480.), px(800.)));
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let long_old = "o".repeat(220);
    let long_new = "n".repeat(220);
    let mut edit = completed_call("long-edit", "Edit", acp::ToolKind::Edit, None);
    edit.diffs = vec![FileDiff {
        path: "/tmp/demo/long.ts".into(),
        old_text: Some(format!("fn demo() {{\n    let old = \"{long_old}\";\n}}\n")),
        new_text: format!("fn demo() {{\n    let new = \"{long_new}\";\n}}\n"),
        start_line: Some(1),
    }];
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Edit it".into()),
                Entry::ToolCall(edit),
                Entry::AgentMessage("Done.".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    open_work(&view, cx);
    click("tool-call-row-1", cx);

    let scroller = cx.debug_bounds("tool-diff-1-0").expect("the diff scroller");
    let lines = cx
        .debug_bounds("tool-diff-lines-1-0")
        .expect("the diff lines");
    assert!(
        lines.size.width > scroller.size.width,
        "lines {lines:?} should overflow scroller {scroller:?}"
    );
    assert!(scroller.right() <= px(480.));
    // The scrollbar lies under the last line, not over it.
    assert!(scroller.bottom() - lines.bottom() >= px(10.));
    let initial_left = lines.left();
    cx.simulate_mouse_move(scroller.center(), None, gpui::Modifiers::none());
    cx.simulate_event(gpui::ScrollEvent {
        position: scroller.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(-160.), px(0.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let scrolled = cx
        .debug_bounds("tool-diff-lines-1-0")
        .expect("the scrolled diff lines");
    assert!(
        scrolled.left() < initial_left,
        "horizontal wheel left lines at {:?}, started at {initial_left:?}",
        scrolled.left()
    );
    let scroller_after = cx.debug_bounds("tool-diff-1-0").expect("the diff scroller");
    assert_eq!(scroller_after.origin, scroller.origin);
    assert!(scroller_after.right() <= px(480.));

    let before_vertical = scrolled.left();
    cx.simulate_event(gpui::ScrollEvent {
        position: scroller_after.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(120.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let after_vertical = cx
        .debug_bounds("tool-diff-lines-1-0")
        .expect("the diff lines after a vertical wheel");
    assert_eq!(after_vertical.left(), before_vertical);
}
