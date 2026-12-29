//! Tests of ACP v2: asking for it, falling back to v1, and the agent's work as v2 reports it.

use super::*;

/// An agent that answers v2 is spoken to in v2. Its turn ends at its `idle`, not at the
/// prompt's answer, and its echo of the prompt doesn't show the prompt twice.
#[tokio::test(flavor = "multi_thread")]
async fn speaks_acp_v2_with_an_agent_that_does() {
    let Some(command) = v2_mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert!(thread.thread.is_v2());
    assert!(thread.thread.state.supports_steering);
    assert!(thread.thread.supports_logout());
    assert_eq!(thread.thread.config_options().len(), 4);
    assert_eq!(
        thread.thread.agent_state,
        Some(AgentState::Idle),
        "the state it reported before `session/new` named the session is kept"
    );

    thread.update(|thread| thread.send("hello".into()));
    thread
        .wait_until(|thread| !thread.is_working() && thread.agent_state == Some(AgentState::Idle))
        .await;
    assert_eq!(agent_text(&thread.thread), "Echo: hello");
    assert_eq!(user_messages(&thread.thread), ["hello"]);
    assert_eq!(
        thread.thread.last_stop_reason(),
        Some(&acp::StopReason::EndTurn)
    );
    assert_eq!(thread.thread.state.finished_turns.len(), 1);
}

/// With ACP v2 off, an agent that speaks v2 is asked for v1 only, and spoken to in it.
#[tokio::test(flavor = "multi_thread")]
async fn asks_for_v1_only_with_acp_v2_off() {
    let Some(command) = v2_mock_agent(&[]) else {
        return;
    };
    let mut thread = start_asking(command, None, false);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert!(!thread.thread.is_v2());
    thread.update(|thread| thread.send("hello".into()));
    thread
        .wait_until(|thread| !thread.is_working() && agent_text(thread) == "Echo: hello")
        .await;
    assert_eq!(user_messages(&thread.thread), ["hello"]);
}

/// An agent of v1 only refuses v2 (`-32022`), and a new process of it is spoken to in v1.
#[tokio::test(flavor = "multi_thread")]
async fn speaks_v1_with_an_agent_that_refuses_v2() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    command.env.insert("MOCK_ACP_V2".into(), "reject".into());
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert!(!thread.thread.is_v2());
    assert!(!thread.thread.state.supports_steering);
    thread.update(|thread| thread.send("hello".into()));
    thread
        .wait_until(|thread| !thread.is_working() && agent_text(thread) == "Echo: hello")
        .await;
    assert_eq!(thread.thread.status(), &ConnectionStatus::Ready);
}

/// An agent whose answer to v2's `initialize` says v2 but isn't one (Antigravity 1.5.2's)
/// is started again on v1, as Zed retries it.
#[tokio::test(flavor = "multi_thread")]
async fn speaks_v1_with_an_agent_whose_v2_reply_cant_be_read() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    command
        .env
        .insert("MOCK_ACP_V2".into(), "mislabeled".into());
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert!(!thread.thread.is_v2());
    thread.update(|thread| thread.send("hello".into()));
    thread
        .wait_until(|thread| !thread.is_working() && agent_text(thread) == "Echo: hello")
        .await;
}

/// On v2 a command left running in the background doesn't keep the thread working, as
/// Claude Agent's dev server did on v1: the agent says its turn ended. The command shows
/// until it ends, with no Stop (v2 has no request for it), and what the agent goes on with
/// once it ended is work of its own, until its next `idle`.
#[tokio::test(flavor = "multi_thread")]
async fn works_on_its_own_as_a_v2_agent_reports_it() {
    let Some(command) = v2_mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("background-task 2".into()));
    thread
        .wait_until(|thread| !thread.is_working() && thread.state.last_stop_reason.is_some())
        .await;
    assert_eq!(thread.thread.state.finished_turns.len(), 1);

    thread
        .wait_up_to(Duration::from_secs(10), |thread| thread.works_on_its_own())
        .await;
    thread
        .wait_until(|thread| {
            !thread.is_working()
                && last_agent_message(thread).as_deref() == Some("The command finished.")
        })
        .await;
    assert_eq!(user_messages(&thread.thread), ["background-task 2"]);
    assert_eq!(
        agent_messages(&thread.thread),
        ["Started in the background.", "The command finished."]
    );
}

/// On v2 the agent lists what it left running. A command that only sleeps is a timer the
/// agent set to check back, so the thread waits for it, and then for what the agent goes on
/// with once it ended, until its `idle`.
#[tokio::test(flavor = "multi_thread")]
async fn waits_for_a_timer_the_agent_left_running_on_v2() {
    let Some(command) = v2_mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("background-task 2".into()));
    thread
        .wait_until(|thread| !thread.is_working() && thread.state.last_stop_reason.is_some())
        .await;
    let tasks = &thread.thread.state.background_tasks;
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].kind, BackgroundTaskKind::Shell);
    assert_eq!(tasks[0].name.as_ref(), "sleep 2");
    assert!(tasks[0].awaited && tasks[0].can_stop);
    assert!(thread.thread.is_waiting());
    // A stopped turn leaves it running.
    let tool_call_id = tasks[0].tool_call_id.clone().expect("its tool call");
    assert!(thread.thread.runs_in_background(&tool_call_id));

    thread
        .wait_up_to(Duration::from_secs(10), |thread| {
            thread.state.background_tasks.is_empty()
        })
        .await;
    // Ended, it's due to bring its result.
    assert!(thread.thread.is_waiting());
    thread
        .wait_up_to(Duration::from_secs(10), |thread| {
            !thread.is_working()
                && last_agent_message(thread).as_deref() == Some("The command finished.")
        })
        .await;
    assert!(!thread.thread.is_waiting());
    assert!(!thread.thread.has_background_work());
}

/// A command the agent leaves running, such as a dev server, doesn't hold the thread until
/// the agent says it waits for it (`agentz_background_wait`), by the task id it was told
/// or with none. Stop cancels it.
#[tokio::test(flavor = "multi_thread")]
async fn waits_for_a_command_once_the_agent_says_so_on_v2() {
    let Some(command) = v2_mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("background-task 60 server".into()));
    thread
        .wait_until(|thread| !thread.is_working() && !thread.state.background_tasks.is_empty())
        .await;
    assert!(!thread.thread.is_waiting());
    assert!(thread.thread.has_background_work());

    let mut wait = BackgroundWait::default();
    thread.update(|thread| wait = thread.await_background(&["task-9".into()], true));
    assert!(wait.matched.is_empty());
    assert!(!thread.thread.is_waiting());

    thread
        .update(|thread| wait = thread.await_background(&["task-1".into(), "task-9".into()], true));
    assert_eq!(wait.matched, ["npm run dev"]);
    assert_eq!(wait.unmatched, ["task-9"]);
    assert!(thread.thread.is_waiting());

    thread.update(|thread| wait = thread.await_background(&[], false));
    assert_eq!(wait.matched, ["npm run dev"]);
    assert!(!thread.thread.is_waiting());
    thread.update(|thread| wait = thread.await_background(&[], true));
    assert!(thread.thread.is_waiting());

    let tool_call_id = thread.thread.state.background_tasks[0]
        .tool_call_id
        .clone()
        .expect("its tool call");
    thread.update(|thread| thread.cancel_tool_call(&tool_call_id));
    assert!(thread.thread.state.background_tasks[0].stopping);
    thread
        .wait_until(|thread| thread.state.background_tasks.is_empty())
        .await;
    // Stopped, it brings nothing: the agent doesn't go on, and the thread is done.
    assert!(!thread.thread.is_waiting());
    assert!(!thread.thread.is_working());
}

/// A Monitor the agent started is work it waits for: it's told of each line, but not of an id
/// to mark it with. A mark it takes off stays off.
#[tokio::test(flavor = "multi_thread")]
async fn waits_for_a_monitor_the_agent_started_on_v2() {
    let Some(command) = v2_mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("background-task 60 monitor".into()));
    thread
        .wait_until(|thread| !thread.is_working() && !thread.state.background_tasks.is_empty())
        .await;
    assert!(thread.thread.is_waiting());

    let mut wait = BackgroundWait::default();
    thread.update(|thread| wait = thread.await_background(&["b7fwrq3in".into()], true));
    assert_eq!(wait.unmatched, ["b7fwrq3in"]);
    assert_eq!(wait.running, ["tail -f build.log"]);

    thread.update(|thread| wait = thread.await_background(&[], false));
    assert!(!thread.thread.is_waiting());
    // The next turn's end lists it again.
    thread.update(|thread| thread.send("hello".into()));
    thread
        .wait_until(|thread| thread.state.finished_turns.len() == 2)
        .await;
    assert_eq!(thread.thread.state.background_tasks.len(), 1);
    assert!(!thread.thread.is_waiting());
}

/// Work the agent refuses to stop runs on, and can be asked to stop again.
#[tokio::test(flavor = "multi_thread")]
async fn says_when_the_agent_doesnt_stop_its_background_work_on_v2() {
    let Some(command) = v2_mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("background-task 60 server unstoppable".into()));
    thread
        .wait_until(|thread| !thread.is_working() && !thread.state.background_tasks.is_empty())
        .await;
    let tool_call_id = thread.thread.state.background_tasks[0]
        .tool_call_id
        .clone()
        .expect("its tool call");
    thread.update(|thread| thread.cancel_tool_call(&tool_call_id));
    assert!(thread.thread.state.background_tasks[0].stopping);
    thread
        .wait_until(|thread| !thread.state.background_tasks[0].stopping)
        .await;
    let notice = thread.thread.state.notices.last().expect("a notice");
    assert_eq!(notice.title, "Couldn't stop npm run dev");
    assert_eq!(notice.description.as_deref(), Some("The task didn't stop"));
}

/// On v2 a session loads by resuming it with its replay, which shows as v1's does.
#[tokio::test(flavor = "multi_thread")]
async fn loads_a_v2_session_with_its_replay() {
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history_file = history_dir
        .path()
        .join("history.json")
        .to_string_lossy()
        .into_owned();
    let Some(command) = v2_mock_agent(&[history_file]) else {
        return;
    };
    let mut first = start(command.clone(), None);
    first
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    first.update(|thread| thread.send("hello".into()));
    first
        .wait_until(|thread| !thread.is_working() && agent_text(thread) == "Echo: hello")
        .await;
    let session = first
        .thread
        .session
        .as_ref()
        .map(|session| session.session_id.clone());
    drop(first);

    let mut thread = start(command, session);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert!(thread.thread.is_v2());
    assert_eq!(user_messages(&thread.thread), ["hello"]);
    assert_eq!(agent_text(&thread.thread), "Echo: hello");
    // The state it reports before the resume's answer, which isn't a turn's end.
    assert_eq!(thread.thread.agent_state, Some(AgentState::Idle));
    assert!(!thread.thread.is_working());
    assert!(thread.thread.state.finished_turns.is_empty());
    thread.update(|thread| thread.send("next".into()));
    thread
        .wait_until(|thread| {
            !thread.is_working() && last_agent_message(thread).as_deref() == Some("Echo: next")
        })
        .await;
    assert_eq!(user_messages(&thread.thread), ["hello", "next"]);
}

/// A session that's active stays so when resuming it fails: the thread stays with it rather
/// than open a new one, what the agent goes on with shows, and what it asks, for its subagent
/// too, waits for the next resume, which goes to the same process.
#[tokio::test(flavor = "multi_thread")]
async fn stays_with_an_active_session_it_couldnt_resume() {
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history_file = history_dir
        .path()
        .join("history.json")
        .to_string_lossy()
        .into_owned();
    let Some(mut command) = v2_mock_agent(&[history_file]) else {
        return;
    };
    command
        .env
        .insert("MOCK_ACTIVE_RESUME".into(), "fail".into());
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("subagent-stop".into()));
    thread
        .wait_until(|thread| thread.subagent_sessions.values().any(|running| *running))
        .await;
    let process = thread.thread.agent_pid();
    let session_id = |thread: &AgentThread| {
        thread
            .session
            .as_ref()
            .map(|session| session.session_id.clone())
    };
    let session = session_id(&thread.thread);
    let subagent = thread
        .thread
        .subagent_sessions
        .keys()
        .next()
        .expect("the subagent")
        .clone();

    // As the user does who logs in another way, then has it checked.
    thread.update(|thread| {
        thread.reauthenticate();
        thread.retry_session();
    });
    thread
        .wait_until(|thread| {
            thread.auth_error().is_some() && agent_text(thread).ends_with(" cancelled: -32800")
        })
        .await;
    assert_eq!(thread.thread.status(), &ConnectionStatus::AuthRequired);
    assert_eq!(session_id(&thread.thread), session);
    assert_eq!(thread.thread.state.lost_history, None);
    assert_eq!(
        agent_text(&thread.thread),
        "Still working. cancelled: -32800"
    );
    assert!(thread.thread.state.permission_requests.is_empty());
    assert!(thread.thread.elicitations().is_empty());

    thread.update(|thread| thread.retry_session());
    thread
        .wait_until(|thread| {
            thread.status() == &ConnectionStatus::Ready && !thread.elicitations().is_empty()
        })
        .await;
    assert_eq!(session_id(&thread.thread), session);
    assert_eq!(thread.thread.agent_pid(), process);
    let asked: Vec<_> = thread
        .thread
        .state
        .permission_requests
        .iter()
        .map(|request| (request.title.clone(), request.subagent_card.clone()))
        .collect();
    assert_eq!(
        asked,
        [
            ("Edit session.txt".to_string(), None),
            (
                "Edit subagent.txt".to_string(),
                Some(subagent_card_id(&subagent))
            ),
        ]
    );
    // Its history doesn't show again, and what it held back while it replayed it does.
    assert_eq!(
        agent_text(&thread.thread),
        "Still working. cancelled: -32800 Back."
    );
    assert_eq!(user_messages(&thread.thread), ["subagent-stop"]);

    let form = thread.thread.elicitations()[0].id;
    thread.update(|thread| {
        for name in ["session", "subagent"] {
            thread.respond_to_permission(
                &acp::ToolCallId::new(format!("{name}-call")),
                acp::PermissionOptionId::new("allow"),
            );
        }
        thread.respond_to_elicitation(form, acp::ElicitationAction::Decline);
        thread.stop_subagent(&subagent);
    });
    thread
        .wait_until(|thread| !thread.is_working() && thread.state.last_stop_reason.is_some())
        .await;
    let text = agent_text(&thread.thread);
    for answer in ["session: allow", "subagent: allow", "form: decline"] {
        assert!(text.contains(answer), "{answer} in {text}");
    }
    // The subagent worked on through it all, until it was stopped, and its subthread gets
    // nothing it has already.
    let of_subagent: Vec<_> = thread
        .events
        .iter()
        .filter_map(|event| match event {
            AgentThreadEvent::SubagentStarted(_) => Some("started".to_string()),
            AgentThreadEvent::SubagentUpdate {
                update: acp::SessionUpdate::AgentMessageChunk(chunk),
                ..
            } => match &chunk.content {
                acp::ContentBlock::Text(text) => Some(text.text.clone()),
                _ => None,
            },
            AgentThreadEvent::SubagentEnded { end, .. } => Some(format!("{end:?}")),
            _ => None,
        })
        .collect();
    assert_eq!(of_subagent, ["started", "Searching on.", "Cancelled"]);
}

/// A turn that runs as its session can't be resumed, for want of a login too, goes on. Stopped,
/// it has what the agent asked meanwhile cancelled, and none of it shows once the session is
/// resumed: an agent may wait for each answer before it stops.
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_goes_on_through_a_failed_resume_until_its_stopped() {
    for failure in ["fail", "login"] {
        let Some(mut command) = v2_mock_agent(&[]) else {
            return;
        };
        command
            .env
            .insert("MOCK_ACTIVE_RESUME".into(), failure.into());
        let mut thread = start(command, None);
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        thread.update(|thread| thread.send("running".into()));
        thread
            .wait_until(|thread| thread.agent_state == Some(AgentState::Running))
            .await;
        thread.update(|thread| {
            thread.reauthenticate();
            thread.retry_session();
        });
        thread
            .wait_until(|thread| {
                thread.status() == &ConnectionStatus::AuthRequired
                    && agent_text(thread).ends_with(" cancelled: -32800")
            })
            .await;
        assert!(thread.thread.is_working(), "{failure}");
        assert!(thread.thread.state.finished_turns.is_empty(), "{failure}");

        thread.update(AgentThread::cancel);
        thread
            .wait_until(|thread| {
                let text = agent_text(thread);
                !thread.is_working()
                    && text.contains(" session: cancelled")
                    && text.contains(" form: cancel")
            })
            .await;
        thread.update(|thread| thread.retry_session());
        thread
            .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
            .await;
        assert!(thread.thread.state.permission_requests.is_empty());
        assert!(thread.thread.elicitations().is_empty());
        assert_eq!(thread.thread.state.finished_turns.len(), 1, "{failure}");
        assert_eq!(
            thread.thread.last_stop_reason(),
            Some(&acp::StopReason::Cancelled)
        );
    }
}

/// Work the agent starts by itself in a session it couldn't resume is the thread's work too:
/// the server stops an agent whose thread has none.
#[tokio::test(flavor = "multi_thread")]
async fn follows_the_work_of_a_session_it_couldnt_resume() {
    let Some(mut command) = v2_mock_agent(&[]) else {
        return;
    };
    command
        .env
        .insert("MOCK_ACTIVE_RESUME".into(), "fail".into());
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("background-task 1".into()));
    thread
        .wait_until(|thread| !thread.is_working() && thread.agent_state == Some(AgentState::Idle))
        .await;
    thread.update(|thread| {
        thread.reauthenticate();
        thread.retry_session();
    });
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::AuthRequired)
        .await;
    thread.events.clear();
    thread
        .wait_until(|thread| thread.agent_state == Some(AgentState::Running))
        .await;
    assert!(thread.thread.is_working());
    thread
        .wait_until(|thread| thread.agent_state == Some(AgentState::Idle))
        .await;
    assert!(!thread.thread.is_working());
    assert_eq!(working_changes(&thread.events), [true, false]);
    assert_eq!(thread.thread.status(), &ConnectionStatus::AuthRequired);
}

fn working_changes(events: &[AgentThreadEvent]) -> Vec<bool> {
    events
        .iter()
        .filter_map(|event| match event {
            AgentThreadEvent::WorkingChanged(working) => Some(*working),
            _ => None,
        })
        .collect()
}

/// A compaction the agent starts by itself while idle, as Claude Agent does before its prompt
/// cache expires, is quiet, as t3code keeps it: the thread doesn't work to its owner, no turn
/// ends, and the compaction joins the turn before it. One that fails is a turn of its own.
#[tokio::test(flavor = "multi_thread")]
async fn compacts_quietly_when_the_agent_does_by_itself() {
    let Some(command) = v2_mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("idle-compact".into()));
    thread
        .wait_up_to(Duration::from_secs(10), |thread| {
            !thread.is_working()
                && thread.entries().iter().any(|entry| {
                    matches!(entry, Entry::Compaction(compaction)
                        if compaction.status == acp::CompactionStatus::Completed)
                })
        })
        .await;
    assert_eq!(working_changes(&thread.events), [true, false]);
    let compaction = thread
        .thread
        .entries()
        .iter()
        .find_map(|entry| match entry {
            Entry::Compaction(compaction) => Some(compaction.clone()),
            _ => None,
        })
        .expect("a compaction");
    assert!(compaction.idle);
    let turns = &thread.thread.state.finished_turns;
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].entries_end, thread.thread.entries().len());

    thread.update(|thread| thread.send("idle-compact fail".into()));
    thread
        .wait_up_to(Duration::from_secs(10), |thread| {
            !thread.is_working()
                && thread.entries().iter().any(|entry| {
                    matches!(entry, Entry::Compaction(compaction)
                        if compaction.status == acp::CompactionStatus::Failed)
                })
        })
        .await;
    assert_eq!(
        working_changes(&thread.events),
        [true, false, true, false, true, false]
    );
}
