//! Tests of the agent's own subagents in ACP's subagent sessions.

use super::*;

/// The subthread the server makes of what the thread heard of the subagent in `session`.
fn subthread_of(events: &[AgentThreadEvent], session: &str) -> AgentThread {
    let from = || projects::ThreadCreator::Thread(projects::ThreadId(1));
    let mut subthread = AgentThread::subagent("Mock".into(), std::env::temp_dir());
    for event in events {
        match event {
            AgentThreadEvent::SubagentStarted(subagent) if subagent.session == session => {
                subthread.start_subagent(subagent.task.clone().map(|task| (task, from())))
            }
            AgentThreadEvent::SubagentPrompted {
                session: prompted,
                prompt,
            } if prompted == session => subthread.start_subagent(Some((prompt.clone(), from()))),
            AgentThreadEvent::SubagentUpdate {
                session: updated,
                update,
            } if updated == session => subthread.apply_subagent_update(update.clone()),
            AgentThreadEvent::SubagentEnded { session: ended, .. } if ended == session => {
                subthread.end_subagent()
            }
            _ => {}
        }
    }
    subthread
}

fn subagents_started(thread: &TestThread) -> Vec<Subagent> {
    thread
        .events
        .iter()
        .filter_map(|event| match event {
            AgentThreadEvent::SubagentStarted(subagent) => Some(subagent.clone()),
            _ => None,
        })
        .collect()
}

fn subagents_ended(thread: &TestThread) -> Vec<(String, projects::TaskEnd)> {
    thread
        .events
        .iter()
        .filter_map(|event| match event {
            AgentThreadEvent::SubagentEnded { session, end } => Some((session.clone(), *end)),
            _ => None,
        })
        .collect()
}

/// An agent that implements ACP's subagent sessions announces each subagent with
/// `subagent_update` and sends its prompt as a message in its session, whole or streamed:
/// the subthread starts with that prompt, and the subagent ends once it's idle.
#[tokio::test(flavor = "multi_thread")]
async fn runs_acps_subagent_sessions() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("subagents standard 0".into()));
    thread
        .wait_until(|thread| {
            !thread.is_working()
                && last_agent_message(thread).as_deref() == Some("Both subagents are done.")
        })
        .await;
    assert_eq!(user_messages(&thread.thread), ["subagents standard 0"]);
    assert!(
        !thread
            .thread
            .entries()
            .iter()
            .any(|entry| matches!(entry, Entry::ToolCall(_)))
    );

    let started = subagents_started(&thread);
    let names: Vec<&str> = started
        .iter()
        .map(|subagent| subagent.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "Find where the login view is drawn",
            "Find how Add Account logs in"
        ]
    );
    assert!(started.iter().all(|subagent| subagent.task.is_none()
        && subagent.stoppable
        && subagent.parent_session.is_none()));
    assert_eq!(
        subagents_ended(&thread),
        started
            .iter()
            .map(|subagent| (subagent.session.clone(), projects::TaskEnd::Completed))
            .collect::<Vec<_>>()
    );

    let expected = [
        (
            "Find the code that draws the login view in a thread.",
            vec![
                "Search for \"render_centered\"",
                "Read crates/app/src/agent_login.rs",
                "Read crates/app/src/agent_view.rs",
            ],
            "The thread's login is drawn by `AgentLogin::render_centered` in \
             `crates/app/src/agent_login.rs`.",
        ),
        (
            "Find how the Add Account dialog logs an account in.",
            vec![
                "Search for \"LoginLayout::Dialog\"",
                "Read crates/app/src/settings_page.rs",
            ],
            "Add Account shows the same login in `LoginLayout::Dialog`.",
        ),
    ];
    for (subagent, (prompt, steps, report)) in started.iter().zip(expected) {
        let subthread = subthread_of(&thread.events, &subagent.session);
        assert!(!subthread.is_working());
        assert_eq!(user_messages(&subthread), [prompt]);
        let titles: Vec<&str> = subthread
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                Entry::ToolCall(tool_call) => Some(tool_call.title.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(titles, steps);
        assert_eq!(last_agent_message(&subthread).as_deref(), Some(report));
    }
}

/// A subagent that was done works again once its agent sends it another message, in the
/// same session.
#[tokio::test(flavor = "multi_thread")]
async fn a_subagent_sent_another_message_works_again() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("subagents standard resume 0".into()));
    thread
        .wait_until(|thread| {
            !thread.is_working()
                && last_agent_message(thread).as_deref() == Some("Both subagents are done.")
        })
        .await;
    let started = subagents_started(&thread);
    assert_eq!(started.len(), 3);
    let first = started[0].session.clone();
    assert_eq!(started[2].session, first);
    let ended: Vec<String> = subagents_ended(&thread)
        .into_iter()
        .map(|(session, end)| {
            assert_eq!(end, projects::TaskEnd::Completed);
            session
        })
        .collect();
    assert_eq!(
        ended,
        [first.clone(), started[1].session.clone(), first.clone()]
    );
    let subthread = subthread_of(&thread.events, &first);
    assert!(!subthread.is_working());
    assert_eq!(
        user_messages(&subthread),
        [
            "Find the code that draws the login view in a thread.",
            "Find where it's styled too."
        ]
    );
    assert_eq!(
        last_agent_message(&subthread).as_deref(),
        Some("It's styled in the same file.")
    );
}

/// A subagent its agent lets agentZ stop stops with `session/cancel` for its session,
/// and the turn goes on.
#[tokio::test(flavor = "multi_thread")]
async fn stops_a_subagent_its_agent_lets_stop() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("subagent-stop".into()));
    thread
        .wait_until(|thread| !thread.subagent_messages.is_empty())
        .await;
    let started = subagents_started(&thread);
    assert_eq!(started.len(), 1);
    assert!(started[0].stoppable);
    assert!(thread.thread.is_working());
    let session = started[0].session.clone();
    thread.update(|thread| thread.stop_subagent(&session));
    thread
        .wait_until(|thread| {
            !thread.is_working()
                && last_agent_message(thread).as_deref() == Some("The subagent stopped.")
        })
        .await;
    assert_eq!(
        subagents_ended(&thread),
        [(session.clone(), projects::TaskEnd::Cancelled)]
    );
    let subthread = subthread_of(&thread.events, &session);
    assert_eq!(
        user_messages(&subthread),
        ["Search the whole disk for Rust files."]
    );
}

/// A subagent's permission request is asked in the thread, while its tool call goes to
/// the subagent's subthread.
#[tokio::test(flavor = "multi_thread")]
async fn asks_a_subagents_permission_in_the_thread() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("subagents permission".into()));
    thread
        .wait_until(|thread| !thread.state.permission_requests.is_empty())
        .await;
    let request = thread.thread.state.permission_requests[0].clone();
    assert_eq!(request.title, "Edit .env");
    assert_eq!(
        thread.thread.orphan_permission_requests().count(),
        1,
        "the tool call is the subagent's"
    );
    let session = thread.events.iter().find_map(|event| match event {
        AgentThreadEvent::SubagentUpdate {
            session,
            update: acp::SessionUpdate::ToolCallUpdate(update),
        } if update.tool_call_id == request.tool_call_id => Some(session.clone()),
        _ => None,
    });
    let session = session.expect("the tool call goes to the subagent's subthread");
    assert_eq!(request.subagent_card, Some(subagent_card_id(&session)));
    thread.update(|thread| {
        thread.respond_to_permission(&request.tool_call_id, acp::PermissionOptionId::new("allow"))
    });
    thread
        .wait_until(|thread| {
            !thread.is_working()
                && last_agent_message(thread).as_deref() == Some("Both subagents are done.")
        })
        .await;
    assert!(
        !thread
            .thread
            .entries()
            .iter()
            .any(|entry| matches!(entry, Entry::ToolCall(_)))
    );
}

/// The agent's own subagents stop with a turn the agent doesn't stop when asked: it won't say
/// that they ended either.
#[tokio::test(flavor = "multi_thread")]
async fn subagents_end_with_a_turn_the_agent_doesnt_stop() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("subagents standard 60".into()));
    thread
        .wait_until(|thread| {
            thread
                .subagent_sessions
                .values()
                .filter(|running| **running)
                .count()
                == 2
        })
        .await;
    thread.update(AgentThread::cancel);
    thread
        .wait_up_to(STOP_TIMEOUT + Duration::from_secs(5), |thread| {
            !thread.is_working()
        })
        .await;
    let ends: Vec<projects::TaskEnd> = subagents_ended(&thread)
        .into_iter()
        .map(|(_, end)| end)
        .collect();
    assert_eq!(ends, [projects::TaskEnd::Interrupted; 2]);
}
