//! Tests of how what the agent streams shows in the conversation: messages, mentions, diffs,
//! notices and compactions.

use super::*;

#[test]
fn mentions_of_paths_with_spaces_stay_one_link() {
    #[cfg(not(windows))]
    let path = PathBuf::from("/Users/me/Desktop/Screen Recording 1.mov");
    #[cfg(windows)]
    let path = PathBuf::from(r"C:\Users\me\Desktop\Screen Recording 1.mov");
    assert_eq!(
        message_markdown(&[
            MessagePart::Text("look at ".into()),
            MessagePart::File {
                path,
                contents: None,
            },
        ]),
        if cfg!(windows) {
            "look at [@Screen Recording 1.mov](file:///C:/Users/me/Desktop/Screen%20Recording%201.mov)"
        } else {
            "look at [@Screen Recording 1.mov](file:///Users/me/Desktop/Screen%20Recording%201.mov)"
        }
    );
    assert_eq!(
        mention_link("a b.md", "file:///tmp/a b.md"),
        "[@a b.md](file:///tmp/a%20b.md)"
    );
    assert_eq!(
        mention_link("hello there", "agentz://thread/7"),
        "[@hello there](agentz://thread/7)"
    );
}

/// A message of more than one line goes keeping its first line's indentation (t3code's
/// `trimMessageText`); one of one line goes trimmed.
#[test]
fn a_sent_message_keeps_its_first_lines_indentation() {
    let text =
        |parts: Vec<MessagePart>| message_markdown(&crate::message_parts::trim_message(parts));
    assert_eq!(
        text(vec![MessagePart::Text(
            "\n    if ready:\n        go()\n\n".into()
        )]),
        "    if ready:\n        go()"
    );
    assert_eq!(text(vec![MessagePart::Text("   hello  ".into())]), "hello");
    assert_eq!(
        text(vec![
            MessagePart::Text("  look at ".into()),
            MessagePart::Folder(PathBuf::from("/tmp/a")),
            MessagePart::Text("\n  and this".into()),
        ]),
        "  look at [@a](file:///tmp/a/)\n  and this"
    );
}

#[test]
fn diffs_are_numbered_from_their_locations() {
    let diff = |path: &str, old_text: Option<&str>| FileDiff {
        path: PathBuf::from(path),
        old_text: old_text.map(str::to_string),
        new_text: "x\n".into(),
        start_line: None,
    };
    let mut edit = ToolCall {
        diffs: vec![diff("/a.rs", Some("y\n")), diff("/a.rs", Some("z\n"))],
        ..ToolCall::new(
            acp::ToolCallId::new("edit"),
            "Edit".into(),
            acp::ToolKind::Edit,
            acp::ToolCallStatus::Completed,
        )
    };
    set_locations(
        &mut edit,
        vec![
            acp::ToolCallLocation::new("/a.rs").line(12),
            acp::ToolCallLocation::new("/a.rs").line(40),
        ],
    );
    number_diffs(&mut edit);
    let starts = |tool_call: &ToolCall| -> Vec<Option<u32>> {
        tool_call.diffs.iter().map(|diff| diff.start_line).collect()
    };
    assert_eq!(starts(&edit), [Some(12), Some(40)]);

    // Unpaired, only a created file's lines are known.
    edit.diffs.push(diff("/b.rs", None));
    number_diffs(&mut edit);
    assert_eq!(starts(&edit), [None, None, Some(1)]);
}

#[test]
fn stderr_loses_terminal_escapes() {
    assert_eq!(
        without_terminal_escapes("\x1b[91m\x1b[1mError: \x1b[0mUnexpected error"),
        "Error: Unexpected error"
    );
    assert_eq!(
        without_terminal_escapes(
            "Open \x1b]8;;https://example.com/login\x1b\\the page\x1b]8;;\x07 \x1b(Bnow"
        ),
        "Open the page now"
    );
    assert_eq!(without_terminal_escapes("plain ✓"), "plain ✓");
}

#[test]
fn streams_updates_into_entries() {
    let mut thread = AgentThread::failed("Test".into(), "not started");
    let chunk =
        |text: &str| acp::ContentChunk::new(acp::ContentBlock::Text(acp::TextContent::new(text)));
    thread.apply_update(acp::SessionUpdate::AgentMessageChunk(chunk("Hel")));
    thread.apply_update(acp::SessionUpdate::AgentMessageChunk(chunk("lo")));
    thread.apply_update(acp::SessionUpdate::ToolCall(
        acp::ToolCall::new("call-1", "Read src/main.rs").kind(acp::ToolKind::Read),
    ));
    thread.apply_update(acp::SessionUpdate::ToolCallUpdate(
        acp::ToolCallUpdate::new(
            "call-1",
            acp::ToolCallUpdateFields::new().status(acp::ToolCallStatus::Completed),
        ),
    ));
    thread.apply_update(acp::SessionUpdate::AgentMessageChunk(chunk("Done")));

    assert_eq!(thread.entries().len(), 3);
    assert_eq!(thread.entries()[0], Entry::AgentMessage("Hello".into()));
    match &thread.entries()[1] {
        Entry::ToolCall(tool_call) => {
            assert_eq!(tool_call.title, "Read src/main.rs");
            assert_eq!(tool_call.status, acp::ToolCallStatus::Completed);
        }
        other => panic!("expected a tool call, got {other:?}"),
    }
    assert_eq!(thread.entries()[2], Entry::AgentMessage("Done".into()));
}

/// The agent's notices stay, repeats included, until each is dismissed.
#[test]
fn keeps_notices_until_dismissed() {
    let mut thread = AgentThread::failed("Test".into(), "not started");
    let notice = |title: &str| {
        acp::SessionUpdate::Notice(acp::Notice::new(acp::NoticeSeverity::Warning, title))
    };
    thread.apply_update(notice("MCP server unavailable"));
    thread.apply_update(notice("MCP server unavailable"));
    assert_eq!(thread.notices().len(), 2);
    let first = thread.notices()[0].id;
    thread.dismiss_notice(first);
    assert_eq!(thread.notices().len(), 1);
    assert_ne!(thread.notices()[0].id, first);
    assert!(thread.entries().is_empty());
}

/// A compaction stays where its first update came; later updates and summary pieces patch
/// it, and a stop cancels it.
#[test]
fn compaction_updates_patch_their_entry() {
    let mut thread = AgentThread::failed("Test".into(), "not started");
    let text = |text: &str| acp::ContentBlock::Text(acp::TextContent::new(text));
    thread.apply_update(acp::SessionUpdate::CompactionUpdate(
        acp::CompactionUpdate::new("compaction-1", acp::CompactionStatus::InProgress),
    ));
    assert!(thread.is_compacting());
    thread.apply_update(acp::SessionUpdate::AgentMessageChunk(
        acp::ContentChunk::new(text("Done")),
    ));
    for piece in ["Kept ", "the plan."] {
        thread.apply_update(acp::SessionUpdate::CompactionSummaryChunk(
            acp::CompactionSummaryChunk::new("compaction-1", text(piece)),
        ));
    }
    thread.apply_update(acp::SessionUpdate::CompactionUpdate(
        acp::CompactionUpdate::new("compaction-1", acp::CompactionStatus::Completed),
    ));
    assert!(!thread.is_compacting());
    assert_eq!(thread.entries().len(), 2);
    match &thread.entries()[0] {
        Entry::Compaction(compaction) => {
            assert_eq!(compaction.status, acp::CompactionStatus::Completed);
            assert_eq!(compaction.summary, "Kept the plan.");
            assert_eq!(compaction.error, None);
        }
        other => panic!("expected a compaction, got {other:?}"),
    }

    thread.apply_update(acp::SessionUpdate::CompactionUpdate(
        acp::CompactionUpdate::new("compaction-2", acp::CompactionStatus::InProgress),
    ));
    thread.cancel_compactions();
    assert!(matches!(
        &thread.entries()[2],
        Entry::Compaction(compaction) if compaction.status == acp::CompactionStatus::Cancelled
    ));
}

/// An agent that's told agentZ takes notices and compaction updates sends them.
#[tokio::test(flavor = "multi_thread")]
async fn shows_the_agents_notices_and_compactions() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("notice".into()));
    thread
        .wait_until(|thread| !thread.is_working() && thread.notices().len() == 2)
        .await;
    let notices = thread.thread.notices();
    assert_eq!(notices[0].title, "MCP server unavailable");
    assert_eq!(
        notices[1].severity,
        acp::NoticeSeverity::Other("maintenance".into())
    );

    thread.update(|thread| thread.send("/compact".into()));
    thread
        .wait_until(|thread| {
            !thread.is_working()
                && thread.entries().iter().any(|entry| {
                    matches!(entry, Entry::Compaction(compaction)
                        if compaction.status == acp::CompactionStatus::Completed)
                })
        })
        .await;
    let compaction = thread
        .thread
        .entries()
        .iter()
        .find_map(|entry| match entry {
            Entry::Compaction(compaction) => Some(compaction.clone()),
            _ => None,
        })
        .expect("a compaction");
    assert_eq!(
        compaction.summary,
        "The user wants a checkout page. The cart summary is done."
    );
}

/// Antigravity's `update_steps` tool calls become the thread's plan and never show up as raw
/// tool call rows, including across updates, completion events, and streaming `ToolCallUpdate`s.
#[test]
fn update_steps_tool_calls_feed_the_plan_and_are_suppressed() {
    let mut thread = AgentThread::failed("Antigravity".into(), "not started");
    let chunk =
        |text: &str| acp::ContentChunk::new(acp::ContentBlock::Text(acp::TextContent::new(text)));

    thread.apply_update(acp::SessionUpdate::AgentMessageChunk(chunk("Starting.")));
    // Initial `tool_call` with steps, followed by a `tool_call_update` carrying only completion.
    thread.apply_update(acp::SessionUpdate::ToolCall(
        acp::ToolCall::new("steps-1", "Run update_steps")
            .kind(acp::ToolKind::Other)
            .status(acp::ToolCallStatus::InProgress)
            .raw_input(serde_json::json!({
                "steps": [
                    { "title": "Fix Stats layout", "status": "in_progress" },
                    { "title": "Move context ring", "status": "pending" },
                ]
            })),
    ));
    thread.apply_update(acp::SessionUpdate::ToolCallUpdate(
        acp::ToolCallUpdate::new(
            "steps-1",
            acp::ToolCallUpdateFields::new().status(acp::ToolCallStatus::Completed),
        ),
    ));
    // Even a trailing update after completion stays suppressed.
    thread.apply_update(acp::SessionUpdate::ToolCallUpdate(
        acp::ToolCallUpdate::new(
            "steps-1",
            acp::ToolCallUpdateFields::new().content(vec![acp::ToolCallContent::from("Updated")]),
        ),
    ));

    assert_eq!(
        thread.entries(),
        [Entry::AgentMessage("Starting.".into()), Entry::Plan]
    );
    assert_eq!(
        thread.plan(),
        [
            PlanItem {
                content: "Fix Stats layout".into(),
                status: acp::PlanEntryStatus::InProgress,
            },
            PlanItem {
                content: "Move context ring".into(),
                status: acp::PlanEntryStatus::Pending,
            },
        ]
    );

    // A second call replaces the plan in place without duplicating `Entry::Plan`, and maps
    // every Antigravity status variant cleanly.
    thread.apply_update(acp::SessionUpdate::ToolCall(
        acp::ToolCall::new("steps-2", "Running update_steps")
            .kind(acp::ToolKind::Other)
            .status(acp::ToolCallStatus::InProgress)
            .raw_input(serde_json::json!({
                "steps": [
                    { "title": "Step done", "status": "done" },
                    { "title": "Step completed", "status": "COMPLETED" },
                    { "title": "Step skipped", "status": " skipped " },
                    { "title": "Step running", "status": "IN_PROGRESS" },
                    { "title": "Step failed", "status": "failed" },
                    { "title": "Step pending", "status": "pending" },
                    { "title": "Step missing status" },
                ]
            })),
    ));
    thread.apply_update(acp::SessionUpdate::ToolCallUpdate(
        acp::ToolCallUpdate::new(
            "steps-2",
            acp::ToolCallUpdateFields::new().status(acp::ToolCallStatus::Completed),
        ),
    ));

    assert_eq!(
        thread.entries(),
        [Entry::AgentMessage("Starting.".into()), Entry::Plan]
    );
    assert_eq!(
        thread.plan(),
        [
            PlanItem {
                content: "Step done".into(),
                status: acp::PlanEntryStatus::Completed,
            },
            PlanItem {
                content: "Step completed".into(),
                status: acp::PlanEntryStatus::Completed,
            },
            PlanItem {
                content: "Step skipped".into(),
                status: acp::PlanEntryStatus::Completed,
            },
            PlanItem {
                content: "Step running".into(),
                status: acp::PlanEntryStatus::InProgress,
            },
            PlanItem {
                content: "Step failed".into(),
                status: acp::PlanEntryStatus::Pending,
            },
            PlanItem {
                content: "Step pending".into(),
                status: acp::PlanEntryStatus::Pending,
            },
            PlanItem {
                content: "Step missing status".into(),
                status: acp::PlanEntryStatus::Pending,
            },
        ]
    );

    // Streaming: `ToolCall` starts without `rawInput`, then a `ToolCallUpdate` carries steps.
    thread.apply_update(acp::SessionUpdate::ToolCall(
        acp::ToolCall::new("steps-3", "update_steps")
            .kind(acp::ToolKind::Think)
            .status(acp::ToolCallStatus::Pending),
    ));
    thread.apply_update(acp::SessionUpdate::ToolCallUpdate(
        acp::ToolCallUpdate::new(
            "steps-3",
            acp::ToolCallUpdateFields::new()
                .status(acp::ToolCallStatus::InProgress)
                .raw_input(serde_json::json!({
                    "steps": [{ "title": "Streamed step", "status": "done" }]
                })),
        ),
    ));
    thread.apply_update(acp::SessionUpdate::ToolCallUpdate(
        acp::ToolCallUpdate::new(
            "steps-3",
            acp::ToolCallUpdateFields::new().status(acp::ToolCallStatus::Completed),
        ),
    ));
    assert_eq!(
        thread.plan(),
        [PlanItem {
            content: "Streamed step".into(),
            status: acp::PlanEntryStatus::Completed,
        }]
    );
    assert_eq!(
        thread.entries(),
        [Entry::AgentMessage("Starting.".into()), Entry::Plan]
    );
}

/// Malformed `update_steps` payloads never panic and don't wipe out an existing plan, while
/// shell commands or unrelated tool calls stay normal entries.
#[test]
fn update_steps_handles_malformed_payloads_and_ignores_unrelated_calls() {
    let mut thread = AgentThread::failed("Antigravity".into(), "not started");

    // Empty steps before any plan exists doesn't push a spurious `Entry::Plan`.
    thread.apply_update(acp::SessionUpdate::ToolCall(
        acp::ToolCall::new("empty-0", "Run update_steps")
            .kind(acp::ToolKind::Other)
            .raw_input(serde_json::json!({ "steps": [] })),
    ));
    assert!(thread.entries().is_empty());
    assert!(thread.plan().is_empty());

    // Set a real plan via stringified JSON input.
    thread.apply_update(acp::SessionUpdate::ToolCall(
        acp::ToolCall::new("steps-1", "Run update_steps?")
            .kind(acp::ToolKind::Other)
            .raw_input(serde_json::json!(
                r#"{"steps":[{"title":"Keep this","status":"in-progress"}]}"#
            )),
    ));
    assert_eq!(thread.entries(), [Entry::Plan]);
    assert_eq!(
        thread.plan(),
        [PlanItem {
            content: "Keep this".into(),
            status: acp::PlanEntryStatus::InProgress,
        }]
    );

    // Malformed payloads don't panic or clear the plan.
    for (index, raw_input) in [
        serde_json::Value::Null,
        serde_json::json!({}),
        serde_json::json!({ "other": 123 }),
        serde_json::json!({ "steps": "not an array" }),
        serde_json::json!({ "steps": [123, { "status": "done" }, { "title": "   " }] }),
        serde_json::json!("not json"),
    ]
    .into_iter()
    .enumerate()
    {
        thread.apply_update(acp::SessionUpdate::ToolCall(
            acp::ToolCall::new(format!("bad-{index}"), "Run update_steps")
                .kind(acp::ToolKind::Other)
                .raw_input(raw_input),
        ));
    }
    assert_eq!(thread.entries(), [Entry::Plan]);
    assert_eq!(thread.plan().len(), 1);
    assert_eq!(thread.plan()[0].content, "Keep this");

    // Explicit empty steps clears an existing plan.
    thread.apply_update(acp::SessionUpdate::ToolCall(
        acp::ToolCall::new("clear-1", "Run update_steps")
            .kind(acp::ToolKind::Other)
            .raw_input(serde_json::json!({ "steps": [] })),
    ));
    assert!(thread.plan().is_empty());

    // An `Execute` tool call literally named "Run update_steps" is a real command, not a plan.
    thread.apply_update(acp::SessionUpdate::ToolCall(
        acp::ToolCall::new("exec-1", "Run update_steps")
            .kind(acp::ToolKind::Execute)
            .status(acp::ToolCallStatus::Completed),
    ));
    assert!(matches!(
        thread.entries(),
        [Entry::Plan, Entry::ToolCall(call)] if call.id == acp::ToolCallId::new("exec-1")
    ));
}

/// Live `update_steps` calls and replayed `session/load` histories both populate the thread's
/// plan without emitting raw `Run update_steps` tool call entries.
#[tokio::test(flavor = "multi_thread")]
async fn update_steps_works_live_and_across_history_replay() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };

    // Live turn via mock_agent's `tool-call` prompt.
    let mut live = start(command.clone(), None);
    live.wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    let prompt = format!(
        "tool-call {}",
        serde_json::json!([
            {
                "title": "Run update_steps",
                "kind": "other",
                "rawInput": {
                    "steps": [
                        { "title": "Inspect protocol", "status": "done" },
                        { "title": "Write tests", "status": "in_progress" }
                    ]
                }
            },
            {
                "title": "Read crates/agent_thread/src/tool_calls.rs",
                "kind": "read"
            }
        ])
    );
    live.update(|thread| thread.send(prompt));
    live.wait_until(|thread| !thread.is_working()).await;
    assert_eq!(
        live.thread.plan(),
        [
            PlanItem {
                content: "Inspect protocol".into(),
                status: acp::PlanEntryStatus::Completed,
            },
            PlanItem {
                content: "Write tests".into(),
                status: acp::PlanEntryStatus::InProgress,
            },
        ]
    );
    let tool_titles: Vec<&str> = live
        .thread
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::ToolCall(call) => Some(call.title.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(tool_titles, ["Read crates/agent_thread/src/tool_calls.rs"]);
    assert!(live.thread.entries().contains(&Entry::Plan));

    // History replay via `session/load` (`MOCK_SESSIONS_FILE`).
    let dir = tempfile::tempdir().expect("temp dir");
    let sessions_file = dir.path().join("sessions.json");
    let sessions = serde_json::json!([{
        "sessionId": "agy-steps-replay",
        "cwd": "/tmp",
        "title": "Antigravity steps",
        "history": [
            {
                "sessionUpdate": "tool_call",
                "toolCallId": "replay-steps-1",
                "title": "Run update_steps",
                "kind": "other",
                "status": "in_progress",
                "rawInput": {
                    "steps": [
                        { "title": "Step one", "status": "in_progress" },
                        { "title": "Step two", "status": "pending" }
                    ]
                }
            },
            {
                "sessionUpdate": "tool_call_update",
                "toolCallId": "replay-steps-1",
                "status": "completed"
            },
            {
                "sessionUpdate": "tool_call",
                "toolCallId": "replay-steps-2",
                "title": "Run update_steps",
                "kind": "other",
                "status": "in_progress",
                "rawInput": {
                    "steps": [
                        { "title": "Step one", "status": "done" },
                        { "title": "Step two", "status": "skipped" }
                    ]
                }
            },
            {
                "sessionUpdate": "tool_call_update",
                "toolCallId": "replay-steps-2",
                "status": "completed"
            },
            {
                "sessionUpdate": "agent_message_chunk",
                "content": { "type": "text", "text": "All done." }
            }
        ]
    }]);
    std::fs::write(
        &sessions_file,
        serde_json::to_vec(&sessions).expect("serialize sessions"),
    )
    .expect("write sessions file");
    command.env.insert(
        "MOCK_SESSIONS_FILE".into(),
        sessions_file.to_string_lossy().into_owned(),
    );
    let mut replayed = start(command, Some(acp::SessionId::new("agy-steps-replay")));
    replayed
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(
        replayed.thread.entries(),
        [Entry::Plan, Entry::AgentMessage("All done.".into())]
    );
    assert_eq!(
        replayed.thread.plan(),
        [
            PlanItem {
                content: "Step one".into(),
                status: acp::PlanEntryStatus::Completed,
            },
            PlanItem {
                content: "Step two".into(),
                status: acp::PlanEntryStatus::Completed,
            },
        ]
    );
}

/// An image attached before the agent said it takes none reaches it as the file it's kept in.
#[test]
fn an_agent_that_takes_no_images_gets_the_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    let attachments =
        crate::attachments::Attachments::for_thread(dir.path(), projects::ThreadId(1));
    let id = attachments.add("image/png", b"a picture").expect("kept");
    let kept = attachments.path(&id);
    let mut thread = AgentThread::failed("Mock".into(), "not started");
    thread.set_attachments(attachments);
    let image = crate::message_parts::MessagePart::Image {
        id,
        data: "YSBwaWN0dXJl".into(),
    };
    let blocks = thread.content_blocks(vec![image.clone()]);
    let [acp::ContentBlock::ResourceLink(link)] = blocks.as_slice() else {
        panic!("expected a link, got {blocks:?}");
    };
    assert_eq!(
        link.uri,
        url::Url::from_file_path(&kept).expect("a URL").as_str()
    );

    thread.view.state.capabilities.prompt_capabilities.image = true;
    let blocks = thread.content_blocks(vec![image]);
    assert!(matches!(blocks.as_slice(), [acp::ContentBlock::Image(_)]));
}

#[test]
fn devin_tool_calls_keep_input_read_raw_output_and_attach_viewed_images() {
    let dir = tempfile::tempdir().expect("temp dir");
    let attachments =
        crate::attachments::Attachments::for_thread(dir.path(), projects::ThreadId(1));
    let mut thread = AgentThread::failed("Devin".into(), "not started");
    thread.set_attachments(attachments);

    // 1. Generic "Tool" title falls back to Devin's `cognition.ai/inferenceToolName`,
    //    `raw_input` survives an empty `{}` follow-up, and `raw_output` fills empty `content`.
    let mut meta = serde_json::Map::new();
    meta.insert("cognition.ai/inferenceToolName".into(), "grep".into());
    thread.apply_update(acp::SessionUpdate::ToolCall(
        acp::ToolCall::new("search-1", "Tool")
            .kind(acp::ToolKind::Search)
            .status(acp::ToolCallStatus::InProgress)
            .raw_input(serde_json::json!({"query": "work_groups", "path": "crates/app"}))
            .meta(meta),
    ));
    thread.apply_update(acp::SessionUpdate::ToolCallUpdate(
        acp::ToolCallUpdate::new(
            "search-1",
            acp::ToolCallUpdateFields::new()
                .status(acp::ToolCallStatus::Completed)
                .raw_input(serde_json::json!({}))
                .raw_output(serde_json::json!({"output": "Found 3 matches in work_groups.rs"})),
        ),
    ));
    let Entry::ToolCall(search) = &thread.entries()[0] else {
        panic!("expected search tool call");
    };
    assert_eq!(search.title, "grep");
    assert!(
        search
            .raw_input
            .as_deref()
            .is_some_and(|raw| raw.contains("work_groups")),
        "empty {{}} update must not overwrite raw_input: {:?}",
        search.raw_input
    );
    assert_eq!(search.text, ["Found 3 matches in work_groups.rs"]);

    // 2. A completed `Read` on a local PNG with only a `"1x1"` text stub attaches the image
    //    and clears the redundant dimension stub.
    let png_path = dir.path().join("shot.png");
    let png_bytes: &[u8] = &[
        0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H', b'D',
        b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, b'I', b'D', b'A', b'T', 0x78, 0x9c, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, b'I',
        b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
    ];
    std::fs::write(&png_path, png_bytes).expect("write png");

    thread.apply_update(acp::SessionUpdate::ToolCall(
        acp::ToolCall::new("read-img", "Read file")
            .kind(acp::ToolKind::Read)
            .status(acp::ToolCallStatus::InProgress)
            .locations(vec![acp::ToolCallLocation::new(png_path.clone())])
            .raw_input(serde_json::json!({"file_path": png_path})),
    ));
    thread.apply_update(acp::SessionUpdate::ToolCallUpdate(
        acp::ToolCallUpdate::new(
            "read-img",
            acp::ToolCallUpdateFields::new()
                .status(acp::ToolCallStatus::Completed)
                .content(vec![acp::ToolCallContent::from("1x1")]),
        ),
    ));
    let Entry::ToolCall(read_img) = &thread.entries()[1] else {
        panic!("expected read image tool call");
    };
    assert_eq!(read_img.images.len(), 1);
    assert_eq!(
        read_img.image_sizes[0].map(|size| (size.width, size.height)),
        Some((1, 1))
    );
    assert!(
        read_img.text.is_empty(),
        "dimension stub should be stripped once image is attached: {:?}",
        read_img.text
    );
}

#[test]
fn streaming_message_ids_split_thoughts_and_messages() {
    let mut thread = AgentThread::failed("Devin".into(), "not started");
    let thought = |text: &str, streaming_id: &str| {
        let mut meta = serde_json::Map::new();
        meta.insert(
            "cognition.ai/streamingMessageId".into(),
            streaming_id.into(),
        );
        acp::SessionUpdate::AgentThoughtChunk(
            acp::ContentChunk::new(acp::ContentBlock::Text(acp::TextContent::new(text))).meta(meta),
        )
    };
    thread.apply_update(thought("**First**\n", "msg-1"));
    thread.apply_update(thought("Checking.", "msg-1"));
    thread.apply_update(thought("**Second**\nDone.", "msg-2"));
    assert_eq!(
        thread.entries(),
        [
            Entry::AgentThought("**First**\nChecking.".into()),
            Entry::AgentThought("**Second**\nDone.".into()),
        ]
    );
}

/// Editing a message takes the plan made since it along: it's of work the conversation no
/// longer has, and the new session isn't told of it. One made before stays.
#[test]
fn an_edit_drops_the_plan_made_since() {
    let plan = vec![PlanItem {
        content: "Add the pay button".into(),
        status: acp::PlanEntryStatus::InProgress,
    }];
    let message = |text: &str| Entry::UserMessage(text.into());
    for (entries, stays) in [
        (vec![message("plan it"), Entry::Plan, message("go")], true),
        (
            vec![message("hello"), message("plan it"), Entry::Plan],
            false,
        ),
    ] {
        let edited = entries.len() - if stays { 1 } else { 2 };
        let mut thread = AgentThread::without_agent("Mock".into(), std::env::temp_dir());
        thread.restore_transcript(Transcript {
            entries,
            plan: plan.clone(),
            ..Transcript::default()
        });
        thread.replace_from(edited).expect("the user's message");
        assert_eq!(thread.state.plan.is_empty(), !stays);
    }
}
