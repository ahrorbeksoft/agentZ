use agent_client_protocol::v1::schema as acp;

use super::*;
use crate::thread::{FileDiff, ThreadState};
use crate::{Response, ServerMessage};

fn tool_call(id: &str, kind: acp::ToolKind) -> ToolCall {
    ToolCall::new(
        acp::ToolCallId::new(id),
        format!("Call {id}"),
        kind,
        acp::ToolCallStatus::Completed,
    )
}

/// A command as Claude Agent sends one: its input as fenced JSON, a long output that ends
/// with how it exited, and the messages it sent of it.
fn command(id: &str, output_bytes: usize) -> ToolCall {
    let mut call = tool_call(id, acp::ToolKind::Execute);
    call.raw_input = Some(format!(
        "```json\n{}\n```",
        serde_json::json!({
            "command": "cargo test -p agentz_server window",
            "description": "Run the window's tests",
        })
    ));
    let line = "test thread::window::tests::something ... ok\n";
    let output = line.repeat(output_bytes / line.len() + 1);
    call.text = vec![format!("```\n{output}Exit code 101\n```")];
    call.sent = vec![
        serde_json::json!({"sessionUpdate": "tool_call", "rawInput": {"command": "cargo test"}})
            .to_string(),
        serde_json::json!({"sessionUpdate": "tool_call_update", "content": output}).to_string(),
    ];
    call
}

/// An edit of a file of `lines` lines, changing one in the middle.
fn edit(id: &str, lines: usize) -> ToolCall {
    let mut call = tool_call(id, acp::ToolKind::Edit);
    let old: String = (0..lines).map(|line| format!("line {line}\n")).collect();
    let new = old.replace(&format!("line {}\n", lines / 2), "changed\nand added\n");
    call.raw_input = Some(format!(
        "```json\n{}\n```",
        serde_json::json!({"file_path": "/src/main.rs", "old_string": old, "new_string": new})
    ));
    call.diffs = vec![FileDiff {
        path: "/src/main.rs".into(),
        old_text: Some(old),
        new_text: new,
        start_line: None,
    }];
    call.sent = vec!["{}".repeat(2000)];
    call
}

/// `turns` turns, each a message, `calls` calls of `output_bytes` bytes of output, an edit,
/// and a reply.
fn long_thread(turns: usize, calls: usize, output_bytes: usize) -> ThreadView {
    let mut entries = Vec::new();
    for turn in 0..turns {
        entries.push(Entry::UserMessage(format!("Turn {turn}: fix the tests")));
        for call in 0..calls {
            entries.push(Entry::ToolCall(command(
                &format!("{turn}-{call}"),
                output_bytes,
            )));
        }
        entries.push(Entry::ToolCall(edit(&format!("{turn}-edit"), 300)));
        entries.push(Entry::AgentMessage(format!(
            "Turn {turn} is done: the tests pass."
        )));
    }
    ThreadView {
        state: ThreadState::default(),
        entries,
    }
}

fn json_in(text: &str) -> serde_json::Value {
    let body = text
        .trim()
        .strip_prefix("```json\n")
        .and_then(|body| body.strip_suffix("```"))
        .unwrap_or(text);
    serde_json::from_str(body).expect("JSON")
}

#[test]
fn a_window_holds_the_newest_whole_turns() {
    let view = long_thread(200, 3, 100);
    let window = view.window();
    assert_eq!(window.entry_count, view.entries.len());
    let start = window.page.start;
    assert!(start > 0, "a long thread isn't sent whole");
    assert!(matches!(view.entries[start], Entry::UserMessage(_)));
    assert!(view.entries.len() - start >= WINDOW_ENTRIES);
    assert!(view.entries.len() - start <= WINDOW_ENTRIES * 3 / 2 + 6);
    // Every turn before it is in the outline, with its reply.
    let turns_before = view.entries[..start]
        .iter()
        .filter(|entry| matches!(entry, Entry::UserMessage(_)))
        .count();
    assert_eq!(window.outline.len(), turns_before);
    assert_eq!(window.outline[0].entry, 0);
    assert_eq!(window.outline[0].message, "Turn 0: fix the tests");
    assert_eq!(
        window.outline[0].reply.as_deref(),
        Some("Turn 0 is done: the tests pass.")
    );

    let held = window.into_view();
    assert_eq!(held.entries.len(), view.entries.len());
    assert!(
        held.entries[..start]
            .iter()
            .all(|entry| *entry == Entry::Unloaded)
    );
    for (index, entry) in view.entries.iter().enumerate().skip(start) {
        assert_eq!(held.entries[index], preview_entry(index, entry).0);
    }
}

#[test]
fn a_short_thread_is_sent_whole() {
    let view = long_thread(3, 2, 100);
    let window = view.window();
    assert_eq!(window.page.start, 0);
    assert!(window.outline.is_empty());
    assert_eq!(window.into_view().entries.len(), view.entries.len());
}

#[test]
fn pages_go_back_from_where_the_client_is() {
    let view = long_thread(200, 3, 100);
    let window = view.window();
    let page = view.page_before(window.page.start, None);
    assert!(page.start < window.page.start);
    assert_eq!(page.start + page.entries.len(), window.page.start);
    assert!(matches!(view.entries[page.start], Entry::UserMessage(_)));

    let page = view.page_before(window.page.start, Some(10));
    assert_eq!(page.start, 10);
    assert_eq!(page.entries.len(), window.page.start - 10);

    // A client subscribing again keeps what it had.
    assert_eq!(view.window_from(Some(12)).page.start, 12);
}

#[test]
fn a_call_waiting_on_the_user_is_in_the_window() {
    let mut view = long_thread(200, 3, 100);
    view.state
        .permission_requests
        .push(crate::thread::PermissionRequest {
            tool_call_id: acp::ToolCallId::new("1-0"),
            title: "Run it?".into(),
            options: Vec::new(),
            subagent_card: None,
        });
    let window = view.window();
    assert_eq!(window.page.start, 7);
}

#[test]
fn a_long_command_keeps_what_its_row_reads() {
    let call = command("long", 64 * 1024);
    let (preview, elided) = preview_entry(7, &Entry::ToolCall(call.clone()));
    let Entry::ToolCall(preview) = preview else {
        panic!("a tool call")
    };
    let elided = elided.expect("its body was left out");
    assert_eq!(elided.entry, 7);
    assert!(!elided.complete);
    assert_eq!(elided.sent, 2);
    assert!(elided.bytes > 64 * 1024);
    assert!(preview.sent.is_empty());
    // Its output keeps its start and its end, where it says how it exited.
    let [text] = preview.text.as_slice() else {
        panic!("one part")
    };
    assert!(text.len() < 2 * 1024, "{}", text.len());
    assert!(text.starts_with("```\ntest thread::window"));
    assert!(text.ends_with("Exit code 101\n```"));
    // Its input is whole, being short.
    assert_eq!(preview.raw_input, call.raw_input);
    assert_eq!(preview.title, call.title);
}

#[test]
fn a_long_input_keeps_its_shape_and_lines() {
    let mut call = command("script", 10);
    let script: String = (0..40)
        .map(|line| format!("echo {line} {}\n", "x".repeat(40)))
        .collect();
    call.raw_input = Some(format!(
        "```json\n{}\n```",
        serde_json::json!({"command": script.trim_end(), "cwd": "/repo"})
    ));
    call.text = vec!["x".repeat(4 * 1024)];
    let (Entry::ToolCall(preview), Some(_)) = preview_entry(0, &Entry::ToolCall(call)) else {
        panic!("a preview");
    };
    let input = json_in(preview.raw_input.as_deref().expect("an input"));
    let command = input["command"].as_str().expect("a command");
    assert!(command.starts_with("echo 0 xxx"));
    assert_eq!(command.lines().count(), 40);
    assert!(command.len() < 1024);
    assert_eq!(input["cwd"], "/repo");
}

#[test]
fn a_long_json_answer_keeps_its_shape() {
    let mut call = tool_call("own", acp::ToolKind::Other);
    call.title = "agentz_thread_read".into();
    call.text = vec![
        serde_json::json!({
            "threadId": 42,
            "items": [{"text": "y".repeat(10_000)}, {"text": "short"}],
        })
        .to_string(),
    ];
    let (Entry::ToolCall(preview), Some(elided)) = preview_entry(0, &Entry::ToolCall(call)) else {
        panic!("a preview");
    };
    assert!(!elided.complete);
    let answer: serde_json::Value = serde_json::from_str(&preview.text[0]).expect("JSON");
    assert_eq!(answer["threadId"], 42);
    assert_eq!(answer["items"][1]["text"], "short");
    assert!(
        answer["items"][0]["text"]
            .as_str()
            .is_some_and(|text| text.len() < 300)
    );
}

/// A search's row counts the pages it found, so they stay when its answer is cut.
#[test]
fn a_long_web_search_keeps_the_pages_it_found() {
    let mut search = tool_call("search", acp::ToolKind::Fetch);
    let notes = "What the pages say of it.\n".repeat(200);
    search.text = vec![format!(
        "Links: [{{\"title\":\"GPUI\",\"url\":\"https://gpui.rs/\"}}]\n{notes}"
    )];
    let (Entry::ToolCall(preview), Some(_)) = preview_entry(0, &Entry::ToolCall(search)) else {
        panic!("a preview");
    };
    assert_eq!(preview.text, ["GPUI (https://gpui.rs/)"]);
}

#[test]
fn long_diffs_keep_their_paths_and_counts() {
    let call = edit("edit", 2000);
    let counts = call.diffs[0].line_counts();
    let (Entry::ToolCall(preview), Some(elided)) = preview_entry(3, &Entry::ToolCall(call)) else {
        panic!("a preview");
    };
    assert_eq!(elided.diff_lines, vec![counts]);
    assert_eq!(counts, (2, 1));
    let [diff] = preview.diffs.as_slice() else {
        panic!("one diff")
    };
    assert_eq!(diff.path, std::path::PathBuf::from("/src/main.rs"));
    assert!(diff.new_text.is_empty());
    let input = json_in(preview.raw_input.as_deref().expect("an input"));
    assert_eq!(input["file_path"], "/src/main.rs");
}

#[test]
fn short_bodies_stay_whole_without_what_was_sent() {
    let call = command("short", 200);
    let (Entry::ToolCall(preview), Some(elided)) = preview_entry(0, &Entry::ToolCall(call.clone()))
    else {
        panic!("a preview");
    };
    assert!(elided.complete);
    assert_eq!(elided.sent, 2);
    assert_eq!(preview.text, call.text);
    assert_eq!(preview.raw_input, call.raw_input);
    assert!(preview.sent.is_empty());

    let mut quiet = call;
    quiet.sent.clear();
    assert_eq!(preview_entry(0, &Entry::ToolCall(quiet.clone())).1, None);
}

#[test]
fn subagents_and_plans_are_sent_whole() {
    let mut subagent = command("subagent", 64 * 1024);
    subagent.subthread = Some(projects::ThreadId(9));
    let mut plan = tool_call("plan", acp::ToolKind::SwitchMode);
    plan.text = vec!["# Plan\n".repeat(2000)];
    for call in [subagent, plan] {
        let entry = Entry::ToolCall(call);
        assert_eq!(preview_entry(0, &entry), (entry.clone(), None));
    }
    // A running build is cut short like any other, its end sliding as it streams.
    let mut running = command("running", 64 * 1024);
    running.status = acp::ToolCallStatus::InProgress;
    assert!(preview_entry(0, &Entry::ToolCall(running)).1.is_some());
}

/// What subscribing to a long thread sends, before (the whole `ThreadView`) and after (its
/// window), as the frames' JSON: printed for the record with `--nocapture`.
#[test]
fn a_long_thread_sends_a_fraction() {
    for (name, view) in [
        (
            "median-like (40 turns × 4 commands of 2 KB)",
            long_thread(40, 4, 2 * 1024),
        ),
        (
            "long (300 turns × 12 commands of 8 KB)",
            long_thread(300, 12, 8 * 1024),
        ),
    ] {
        // The frame `Response::Thread(ThreadView)` was.
        let before = serde_json::to_vec(&serde_json::json!({
            "Response": {"id": 1, "result": {"Ok": {"Thread": view}}}
        }))
        .map(|json| json.len())
        .unwrap_or_default();
        let window = view.window();
        let shown = window.entry_count - window.page.start;
        let after = frame_bytes(Response::Thread(window));
        eprintln!(
            "{name}: {} entries, whole {before} bytes, window {after} bytes ({shown} entries)",
            view.entries.len()
        );
        assert!(after * 10 < before, "{after} of {before}");
    }
}

fn frame_bytes(response: Response) -> usize {
    serde_json::to_vec(&ServerMessage::Response {
        id: 1,
        result: Ok(response),
    })
    .map(|json| json.len())
    .unwrap_or_default()
}

mod held;
