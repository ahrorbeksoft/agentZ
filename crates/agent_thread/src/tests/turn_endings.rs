//! Tests of how turns end (refused, or cut at the output limit) and of where the agent was
//! updated: kept in each turn's record and in the transcript, so the thread shows them again.

use super::*;

async fn finish_turn(thread: &mut TestThread, prompt: &str) -> TurnOutcome {
    let turns = thread.thread.state.finished_turns.len();
    thread.update(|thread| thread.send(prompt.into()));
    thread
        .wait_until(|thread| !thread.is_working() && thread.state.finished_turns.len() > turns)
        .await;
    thread
        .thread
        .state
        .finished_turns
        .last()
        .expect("the turn's record")
        .outcome
}

/// A turn the agent refused, or ended at its output limit, says so in its record; the next
/// turn that ends as usual is completed.
async fn records_how_turns_end(command: AgentCommand) {
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;

    assert_eq!(
        finish_turn(&mut thread, "refuse").await,
        TurnOutcome::Refused
    );
    assert_eq!(
        thread.thread.last_stop_reason(),
        Some(&acp::StopReason::Refusal)
    );
    assert_eq!(
        finish_turn(&mut thread, "max-tokens").await,
        TurnOutcome::OutputLimit
    );
    assert_eq!(
        last_agent_message(&thread.thread).as_deref(),
        Some("Here's the migration: ALTER TABLE order_items ADD COLUMN")
    );
    assert_eq!(
        finish_turn(&mut thread, "hello").await,
        TurnOutcome::Completed
    );

    let transcript = Transcript::from(thread.thread.transcript().expect("the conversation"));
    let outcomes: Vec<TurnOutcome> = transcript
        .finished_turns
        .iter()
        .map(|turn| turn.outcome)
        .collect();
    assert_eq!(
        outcomes,
        [
            TurnOutcome::Refused,
            TurnOutcome::OutputLimit,
            TurnOutcome::Completed
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn records_refused_and_cut_turns() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    records_how_turns_end(command).await;
}

/// On ACP v2 the turn ends with the stop reason of its `idle`.
#[tokio::test(flavor = "multi_thread")]
async fn records_refused_and_cut_turns_on_acp_v2() {
    let Some(command) = v2_mock_agent(&[]) else {
        return;
    };
    records_how_turns_end(command).await;
}

/// What can't wait to be saved is the user's message and the turn's end; what the agent does
/// in between can, in a long conversation, whose every save writes all of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_and_a_turns_end_are_saved_soon() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    let before = thread.thread.conversation_revision();
    thread.update(|thread| thread.send("stream 400 5".into()));
    let with_message = thread.thread.conversation_revision();
    assert!(thread.thread.is_working());
    assert!(thread.thread.saves_soon(before), "the message");
    assert!(!thread.thread.saves_soon(with_message));
    thread
        .wait_until(|thread| thread.conversation_revision() > with_message)
        .await;
    assert!(thread.thread.is_working());
    assert!(!thread.thread.saves_soon(with_message), "its work");
    thread.wait_until(|thread| !thread.is_working()).await;
    assert!(thread.thread.saves_soon(with_message), "its end");
}

/// Where the agent was updated is marked after the conversation so far, kept in the
/// transcript and restored with it. A thread with nothing in it has nowhere to show it.
#[tokio::test(flavor = "multi_thread")]
async fn keeps_where_the_agent_was_updated() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command.clone(), None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.mark_agent_updated("mock", "Mock", "2.0.0"));
    assert!(thread.thread.state.agent_updates.is_empty());

    finish_turn(&mut thread, "hello").await;
    let revision = thread.thread.conversation_revision();
    thread.update(|thread| thread.mark_agent_updated("mock", "Mock", "2.0.0"));
    assert_ne!(thread.thread.conversation_revision(), revision);
    let update = AgentUpdate {
        entry: thread.thread.entries().len(),
        agent_id: "mock".into(),
        name: "Mock".into(),
        version: "2.0.0".into(),
    };
    assert_eq!(
        thread.thread.state.agent_updates,
        std::slice::from_ref(&update)
    );

    let transcript = Transcript::from(thread.thread.transcript().expect("the conversation"));
    assert_eq!(transcript.agent_updates, std::slice::from_ref(&update));
    let mut reopened = start(command, None);
    reopened.update(|thread| thread.restore_transcript(transcript));
    assert_eq!(reopened.thread.state.agent_updates, [update]);
}

/// What the user or server adds while the transcript read is in flight goes after what the
/// read returns, with its entry indexes moved, instead of being replaced by it.
#[tokio::test(flavor = "multi_thread")]
async fn a_transcript_load_keeps_what_was_added_while_reading() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread.update(|thread| {
        thread.expect_transcript();
        thread.mark_agent_updated("mock", "Mock", "2.0.0");
        assert!(thread.state.agent_updates.is_empty());
        thread.send_as("new".into(), Some(7));
        thread.transcript_loaded(Some(Transcript {
            entries: vec![Entry::UserMessage("old".into())],
            sent_times: vec![(0, std::time::SystemTime::UNIX_EPOCH)],
            ..Transcript::default()
        }));
    });
    // The thread is titled already, by its first message.
    let titled = |thread: &TestThread| {
        thread
            .events
            .iter()
            .any(|event| matches!(event, AgentThreadEvent::FirstPrompt(_)))
    };
    assert!(!titled(&thread));
    // The turn is the new message's, not one that began before it.
    assert_eq!(thread.thread.state.turn_started_entries, 2);
    assert!(thread.thread.steered_messages().is_empty());
    assert_eq!(thread.thread.state.message_marks[0].entry, Some(1));

    assert_eq!(user_messages(&thread.thread), ["old", "new"]);
    assert_eq!(
        thread
            .thread
            .state
            .sent_times
            .iter()
            .map(|(entry, _)| *entry)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    assert_eq!(
        thread.thread.state.agent_updates,
        [AgentUpdate {
            entry: 2,
            agent_id: "mock".into(),
            name: "Mock".into(),
            version: "2.0.0".into(),
        }]
    );
    thread.wait_until(|thread| !thread.is_working()).await;
    let turn = thread.thread.state.finished_turns.last().expect("the turn");
    assert_eq!(turn.entries_start, 2);
    assert!(thread.thread.steered_messages().is_empty());

    // With nothing kept, the message is the conversation's first.
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command.clone(), None);
    thread.update(|thread| {
        thread.expect_transcript();
        thread.send("new".into());
    });
    assert!(!titled(&thread));
    thread.update(|thread| thread.transcript_loaded(None));
    assert!(titled(&thread));

    // Not where the agent has the conversation still, as an imported thread's, to replay.
    for sent_while_reading in [true, false] {
        let mut thread = start(command.clone(), Some(acp::SessionId::new("imported")));
        thread.update(|thread| {
            thread.expect_transcript();
            if sent_while_reading {
                thread.send("new".into());
            }
            thread.transcript_loaded(None);
            if !sent_while_reading {
                thread.send("new".into());
            }
        });
        assert_eq!(user_messages(&thread.thread), ["new"]);
        assert!(!titled(&thread));
    }
}

/// What ran as the conversation was kept ended with its agent: a command, and a compaction. A
/// subagent's card ends with its subthread. A turn the server's stop cut for good says so.
#[test]
fn a_kept_turn_that_still_ran_is_over() {
    let sent_at = std::time::SystemTime::UNIX_EPOCH;
    let running = |id: &str, subthread| ToolCall {
        started_at: Some(sent_at + Duration::from_secs(20)),
        subthread,
        ..ToolCall::new(
            acp::ToolCallId::new(id),
            "npm test".into(),
            acp::ToolKind::Execute,
            acp::ToolCallStatus::InProgress,
        )
    };
    let kept = || Transcript {
        entries: vec![
            Entry::UserMessage("test it".into()),
            Entry::ToolCall(running("run", None)),
            Entry::ToolCall(running("card", Some(projects::ThreadId(4)))),
        ],
        sent_times: vec![(0, sent_at)],
        ..Transcript::default()
    };
    let restored = |transcript: Transcript| {
        let mut thread = AgentThread::without_agent("Mock".into(), std::env::temp_dir());
        thread.restore_transcript(transcript);
        thread
    };
    let thread = restored(kept());
    let runs: Vec<bool> = thread
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::ToolCall(tool_call) => Some(tool_call.is_running()),
            _ => None,
        })
        .collect();
    assert_eq!(runs, [false, true]);
    assert_eq!(thread.failure(), None);

    let mut cut = kept();
    cut.cut_last_turn(false);
    let thread = restored(cut);
    assert_eq!(thread.failure(), Some(projects::TurnFailure::AgentStopped));
    let turn = &thread.state.finished_turns[0];
    assert_eq!((turn.entries_start, turn.entries_end), (1, 3));
    assert_eq!(turn.duration, Duration::from_secs(20));

    let mut stopped = kept();
    stopped.cut_last_turn(true);
    let thread = restored(stopped);
    assert_eq!(thread.failure(), None);
    assert_eq!(thread.state.finished_turns[0].outcome, TurnOutcome::Stopped);
    // Its turn is recorded already.
    let mut ended = Transcript::from(thread.transcript().expect("the conversation"));
    ended.cut_last_turn(false);
    assert_eq!(ended.finished_turns.len(), 1);
}

/// Stop ends the turn even when the agent never answers its prompt once asked to: after
/// [`STOP_TIMEOUT`] the turn ends as stopped, and the answer that comes later doesn't end the
/// next turn.
#[tokio::test(flavor = "multi_thread")]
async fn stop_ends_a_turn_the_agent_doesnt_stop() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("ignore-cancel".into()));
    thread.wait_until(|thread| thread.is_working()).await;
    thread.update(|thread| thread.cancel());
    // The agent doesn't answer, so the turn runs on until the timeout.
    thread.handle_messages_for(Duration::from_secs(1)).await;
    assert!(thread.thread.is_working());
    thread
        .wait_up_to(STOP_TIMEOUT + Duration::from_secs(5), |thread| {
            !thread.is_working()
        })
        .await;
    let turn = thread
        .thread
        .state
        .finished_turns
        .last()
        .expect("the stopped turn");
    assert_eq!(turn.outcome, TurnOutcome::Stopped);
    assert!(thread.thread.state.turn_error.is_none());

    // The next prompt brings the old one's late answer first, which ends nothing.
    assert_eq!(
        finish_turn(&mut thread, "hello").await,
        TurnOutcome::Completed
    );
    assert_eq!(
        last_agent_message(&thread.thread).as_deref(),
        Some("Echo: hello")
    );
    assert_eq!(thread.thread.state.finished_turns.len(), 2);
}
