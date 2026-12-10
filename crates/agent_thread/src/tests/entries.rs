//! Tests of how what the agent streams shows in the conversation: messages, mentions, diffs,
//! notices and compactions.

use super::*;

#[test]
fn mentions_of_paths_with_spaces_stay_one_link() {
    let path = PathBuf::from("/Users/me/Desktop/Screen Recording 1.mov");
    assert_eq!(
        message_markdown(&[
            MessagePart::Text("look at ".into()),
            MessagePart::File {
                path,
                contents: None,
            },
        ]),
        "look at [@Screen Recording 1.mov](file:///Users/me/Desktop/Screen%20Recording%201.mov)"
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
        "  look at [@a](file:///tmp/a)\n  and this"
    );
}

#[test]
fn diff_line_counts() {
    let diff = FileDiff {
        path: PathBuf::from("a.rs"),
        old_text: Some("a\nb\nc\nd\n".into()),
        new_text: "a\nB\nB2\nc\nd\n".into(),
        start_line: None,
    };
    assert_eq!(diff.line_counts(), (2, 1));
    assert_eq!(diff.changed_lines(), (vec!["b"], vec!["B", "B2"]));
    assert_eq!(
        diff.hunk(1),
        vec![
            (DiffLineKind::Context, "a"),
            (DiffLineKind::Removed, "b"),
            (DiffLineKind::Added, "B"),
            (DiffLineKind::Added, "B2"),
            (DiffLineKind::Context, "c"),
        ]
    );
    let created = FileDiff {
        path: PathBuf::from("b.rs"),
        old_text: None,
        new_text: "x\ny\n".into(),
        start_line: None,
    };
    assert_eq!(created.line_counts(), (2, 0));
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
