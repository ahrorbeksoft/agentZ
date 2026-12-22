//! Thread updates: only the state's fields that changed, tool calls' output as edits, and
//! which updates only stream.

use super::*;

fn round_trip(server: &ThreadView, client: &mut ThreadView) -> ThreadUpdate {
    let update = server.changes_since(client).expect("changes");
    let json = serde_json::to_string(&update).expect("encodes");
    let decoded: ThreadUpdate = serde_json::from_str(&json).expect("decodes");
    assert_eq!(decoded, update);
    client.apply(decoded);
    assert_eq!(client, server);
    update
}

fn long_state() -> ThreadState {
    let mut state = ThreadState {
        agent_name: "Mock".into(),
        available_commands: (0..50)
            .map(|index| acp::AvailableCommand::new(format!("command-{index}"), "Does things"))
            .collect(),
        ..ThreadState::default()
    };
    state.finished_turns = (0..200)
        .map(|index| TurnTime {
            entries_start: index * 2,
            entries_end: index * 2 + 2,
            duration: std::time::Duration::from_secs(3),
            agent: None,
            model: Some("model".into()),
            effort: None,
            model_changes: Vec::new(),
            outcome: TurnOutcome::Completed,
            ended_at: None,
            failure: None,
        })
        .collect();
    state
}

#[test]
fn a_state_change_sends_only_its_field() {
    let mut server = ThreadView {
        state: long_state(),
        entries: Vec::new(),
    };
    let mut client = server.clone();
    server.state.usage = Some(ContextUsage {
        used: 10,
        size: 100,
    });
    let update = round_trip(&server, &mut client);
    assert_eq!(
        update.state,
        vec![StateChange::Usage(Some(ContextUsage {
            used: 10,
            size: 100
        }))]
    );
    let whole = serde_json::to_string(&server.state).expect("encodes").len();
    let sent = serde_json::to_string(&update).expect("encodes").len();
    assert!(sent * 50 < whole, "{sent} bytes of {whole}");
}

#[test]
fn a_list_that_grows_sends_what_it_gained() {
    let mut server = ThreadView {
        state: long_state(),
        entries: Vec::new(),
    };
    let mut client = server.clone();
    let mut turn = server.state.finished_turns[0].clone();
    turn.entries_start = 400;
    turn.entries_end = 402;
    server.state.finished_turns.push(turn.clone());
    server.state.turn_started_at = None;
    let update = round_trip(&server, &mut client);
    assert_eq!(
        update.state,
        vec![StateChange::FinishedTurns(ListChange {
            keep: 200,
            items: vec![turn],
        })]
    );

    // Shorter, and changed in the middle.
    server.state.finished_turns.truncate(10);
    server.state.finished_turns[3].duration = std::time::Duration::from_secs(9);
    round_trip(&server, &mut client);
    server.state.finished_turns.clear();
    round_trip(&server, &mut client);
}

#[test]
fn every_field_of_the_state_goes_and_applies() {
    let mut server = ThreadView::default();
    let mut client = server.clone();
    server.state = long_state();
    server.state.status = ConnectionStatus::Ready;
    server.state.cwd = "/tmp/project".into();
    server.state.capabilities.prompt_capabilities.image = true;
    server.state.steering_queued = true;
    server.state.sent_times = vec![(0, SystemTime::UNIX_EPOCH)];
    server.state.task_notices = vec![3];
    server.state.logged_in = Some(true);
    let update = round_trip(&server, &mut client);
    assert_eq!(update.state.len(), 10);
}

fn running_command(text: &str) -> ToolCall {
    let mut tool_call = ToolCall::new(
        acp::ToolCallId::new("call-1"),
        "Run tests".into(),
        acp::ToolKind::Execute,
        acp::ToolCallStatus::InProgress,
    );
    tool_call.text = vec![format!("```live\n{text}\n```")];
    tool_call.raw_input = Some("```json\n{\"command\": \"cargo test\"}\n```".into());
    tool_call
}

#[test]
fn a_running_command_sends_what_its_output_gained() {
    let output: String = (0..2_000)
        .map(|line| format!("test {line} ... ok\n"))
        .collect();
    let mut server = ThreadView {
        state: ThreadState::default(),
        entries: vec![
            Entry::UserMessage("run the tests".into()),
            Entry::ToolCall(running_command(&output)),
        ],
    };
    let mut client = server.clone();
    let mut sent_bytes = 0;
    for chunk in 0..20 {
        let Entry::ToolCall(tool_call) = &mut server.entries[1] else {
            unreachable!("the command is a tool call");
        };
        let grown = format!("{output}chunk {chunk}\n");
        *tool_call = running_command(&grown);
        tool_call.sent.push(format!(
            "{{\"sessionUpdate\":\"tool_call_update\",\"n\":{chunk}}}"
        ));
        let update = round_trip(&server, &mut client);
        assert!(update.only_streams(2), "{update:?}");
        let (_, edit) = &update.tool_calls[0];
        assert!(edit.call.is_none());
        sent_bytes += serde_json::to_string(&update).expect("encodes").len();
    }
    assert!(sent_bytes < 8_000, "sent {sent_bytes} bytes for 20 chunks");

    // Its end changes the rest of the call, which then goes, but not its output again.
    let Entry::ToolCall(tool_call) = &mut server.entries[1] else {
        unreachable!("the command is a tool call");
    };
    tool_call.status = acp::ToolCallStatus::Completed;
    tool_call.exit_code = Some(0);
    let update = round_trip(&server, &mut client);
    assert!(!update.only_streams(2));
    let (_, edit) = &update.tool_calls[0];
    assert!(edit.call.as_ref().is_some_and(|call| call.text.is_empty()));
    assert!(serde_json::to_string(&update).expect("encodes").len() < 1_000);
}

#[test]
fn a_tool_call_replaced_by_another_goes_whole() {
    let mut server = ThreadView {
        state: ThreadState::default(),
        entries: vec![Entry::ToolCall(running_command("a"))],
    };
    let mut client = server.clone();
    let mut other = running_command("b");
    other.id = acp::ToolCallId::new("call-2");
    other.raw_input = None;
    server.entries[0] = Entry::ToolCall(other);
    let update = round_trip(&server, &mut client);
    assert_eq!(update.entries.len(), 1);
    assert!(update.tool_calls.is_empty());

    // Its input set, then changed.
    let Entry::ToolCall(tool_call) = &mut server.entries[0] else {
        unreachable!("a tool call");
    };
    tool_call.raw_input = Some("{\"a\": 1".into());
    let update = round_trip(&server, &mut client);
    assert!(matches!(
        update.tool_calls[0].1.raw_input,
        Some(RawInputChange::Set(_))
    ));
    let Entry::ToolCall(tool_call) = &mut server.entries[0] else {
        unreachable!("a tool call");
    };
    tool_call.raw_input = Some("{\"a\": 1, \"b\": 2}".into());
    let update = round_trip(&server, &mut client);
    assert!(matches!(
        update.tool_calls[0].1.raw_input,
        Some(RawInputChange::Edit(_))
    ));
}

#[test]
fn only_streamed_text_and_usage_can_wait() {
    let mut server = ThreadView {
        state: ThreadState::default(),
        entries: vec![Entry::AgentMessage("Hel".into())],
    };
    let client = server.clone();
    server.entries[0] = Entry::AgentMessage("Hello".into());
    server.state.usage = Some(ContextUsage { used: 1, size: 2 });
    assert!(
        server
            .changes_since(&client)
            .expect("changes")
            .only_streams(1)
    );

    let mut asking = server.clone();
    asking.state.turn_started_at = Some(SystemTime::UNIX_EPOCH);
    assert!(
        !asking
            .changes_since(&client)
            .expect("changes")
            .only_streams(1)
    );
    let mut longer = server.clone();
    longer.entries.push(Entry::AgentThought("Hmm".into()));
    assert!(
        !longer
            .changes_since(&client)
            .expect("changes")
            .only_streams(1)
    );
}
