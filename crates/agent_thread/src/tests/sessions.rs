//! Tests of the agent's process and its sessions: opening, loading, resuming, forking and
//! listing and deleting them, the transcript kept over a replay, and stopping what the agent
//! started.

use super::*;

/// agentZ's tools go on the ACP connection to agents that take MCP servers there, and
/// through the stdio bridge to the others; the user's servers go to either.
#[test]
fn servers_on_the_acp_connection_replace_their_stdio_bridge() {
    let servers = vec![
        acp::McpServer::Acp(acp::McpServerAcp::new("agentz", "token")),
        acp::McpServer::Stdio(acp::McpServerStdio::new("agentz", "/bin/agentz-server")),
        acp::McpServer::Stdio(acp::McpServerStdio::new("github", "/bin/gh")),
    ];
    let names = |capabilities: acp::McpCapabilities| {
        servers_the_agent_takes(&capabilities, servers.clone())
            .iter()
            .map(|server| match server {
                acp::McpServer::Acp(server) => format!("{} (acp)", server.name),
                acp::McpServer::Stdio(server) => server.name.clone(),
                _ => "other".to_string(),
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(acp::McpCapabilities::new().acp(true)),
        ["agentz (acp)", "github"]
    );
    assert_eq!(names(acp::McpCapabilities::new()), ["agentz", "github"]);
}

/// Stopping an agent stops what it started with it.
#[tokio::test(flavor = "multi_thread")]
async fn stops_what_the_agent_started_with_it() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    let dir = tempfile::tempdir().expect("temp dir");
    let pid_file = dir.path().join("worker");
    command.env.insert(
        "MOCK_CHILD_PID_FILE".into(),
        pid_file.to_string_lossy().into_owned(),
    );
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    let pid: u32 = std::fs::read_to_string(&pid_file)
        .expect("the worker's pid")
        .parse()
        .expect("a pid");
    #[cfg(unix)]
    fn process_running(pid: u32) -> bool {
        let Ok(pid) = libc::pid_t::try_from(pid) else {
            return false;
        };
        // SAFETY: signal 0 only checks that the process exists.
        (unsafe { libc::kill(pid, 0) }) == 0
    }
    #[cfg(windows)]
    fn process_running(pid: u32) -> bool {
        use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };

        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if process.is_null() {
            return false;
        }
        let mut exit_code = 0;
        let running = unsafe { GetExitCodeProcess(process, &mut exit_code) } != 0
            && exit_code as i32 == STILL_ACTIVE;
        if unsafe { CloseHandle(process) } == 0 {
            log::warn!("failed to close the worker process handle");
        }
        running
    }
    assert!(process_running(pid));

    drop(thread);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while process_running(pid) && std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(!process_running(pid), "the worker outlived its agent");
}

/// New sessions start with the agent's saved defaults, against `test_support/mock_agent.py`.
#[tokio::test(flavor = "multi_thread")]
async fn applies_defaults_to_new_sessions() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);
    thread.update(|thread| {
        thread.set_defaults(SessionDefaults {
            mode: None,
            config_options: vec![
                (
                    acp::SessionConfigId::new("model"),
                    acp::SessionConfigOptionValue::value_id("opus"),
                ),
                (
                    acp::SessionConfigId::new("fast"),
                    acp::SessionConfigOptionValue::boolean(true),
                ),
                // No longer offered by the agent, so it's skipped.
                (
                    acp::SessionConfigId::new("effort"),
                    acp::SessionConfigOptionValue::value_id("extreme"),
                ),
            ],
        })
    });
    let current = |thread: &AgentThread, id: &str| {
        thread
            .config_options()
            .iter()
            .find(|option| option.id.0.as_ref() == id)
            .map(|option| match &option.kind {
                acp::SessionConfigKind::Select(select) => select.current_value.0.to_string(),
                acp::SessionConfigKind::Boolean(boolean) => boolean.current_value.to_string(),
                _ => String::new(),
            })
    };
    thread
        .wait_until(|thread| {
            thread.status() == &ConnectionStatus::Ready
                && current(thread, "model").as_deref() == Some("opus")
                && current(thread, "fast").as_deref() == Some("true")
        })
        .await;
    assert_eq!(current(&thread.thread, "effort").as_deref(), Some("medium"));
}

/// Runs the real process and protocol plumbing against `test_support/mock_agent.py`.
#[tokio::test(flavor = "multi_thread")]
async fn talks_to_a_real_agent_process() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);

    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("hello".into()));
    thread
        .wait_until(|thread| !thread.is_working() && thread.entries().len() >= 3)
        .await;
    let entries = thread.thread.entries();
    assert_eq!(entries[0], Entry::UserMessage("hello".into()));
    assert_eq!(entries[1], Entry::AgentMessage("Echo: hello".into()));
    assert!(matches!(&entries[2], Entry::ToolCall(call) if call.title == "Read README.md"));
    // The message's time and the turn's length show in the thread.
    assert!(thread.thread.sent_time(0).is_some());
    assert_eq!(thread.thread.sent_time(1), None);
    assert!(thread.thread.turn_record(1).is_some());
    assert_eq!(
        thread.thread.last_stop_reason(),
        Some(&acp::StopReason::EndTurn)
    );
    assert!(
        thread.events.iter().any(
            |event| matches!(event, AgentThreadEvent::FirstPrompt(prompt) if prompt == "hello")
        )
    );

    let ids: Vec<_> = thread
        .thread
        .config_options()
        .iter()
        .map(|option| option.id.0.to_string())
        .collect();
    assert_eq!(ids, vec!["mode", "model", "effort", "fast"]);
    thread.update(|thread| {
        thread.set_config_option(
            acp::SessionConfigId::new("model"),
            acp::SessionConfigOptionValue::value_id("opus"),
        )
    });
    let model_is = |thread: &AgentThread, expected: &str| {
        thread.config_options().iter().any(|option| {
            option.id.0.as_ref() == "model"
                && matches!(&option.kind, acp::SessionConfigKind::Select(select)
                    if select.current_value.0.as_ref() == expected)
        })
    };
    assert!(model_is(&thread.thread, "opus"));
    thread.wait_until(|thread| model_is(thread, "opus")).await;

    thread.update(|thread| thread.send("permission".into()));
    let tool_call_id = acp::ToolCallId::new("call-2");
    thread
        .wait_until(|thread| thread.permission_request(&tool_call_id).is_some())
        .await;
    thread.update(|thread| {
        let request = thread.permission_request(&tool_call_id).expect("request");
        assert_eq!(request.options.len(), 2);
        let allow = request.options[0].id.clone();
        thread.respond_to_permission(&tool_call_id, allow);
    });
    thread.wait_until(|thread| !thread.is_working()).await;
    let last_message = thread
        .thread
        .entries()
        .iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::AgentMessage(text) => Some(text.clone()),
            _ => None,
        });
    assert_eq!(
        last_message.as_deref(),
        Some("Echo: permission (chose allow)")
    );
}

/// A thread closes its session before its agent stops: when reloading, before the new agent
/// opens one, and when the thread goes away.
#[tokio::test(flavor = "multi_thread")]
async fn closes_its_session_before_the_agent_stops() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    let closed_dir = tempfile::tempdir().expect("temp dir");
    let closed_file = closed_dir.path().join("closed");
    command.env.insert(
        "MOCK_CLOSED_FILE".into(),
        closed_file.to_string_lossy().into_owned(),
    );
    let closed = || std::fs::read_to_string(&closed_file).unwrap_or_default();
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(closed(), "");

    thread.update(AgentThread::reload);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(closed(), "session-1\n");

    drop(thread);
    let waited = tokio::time::timeout(Duration::from_secs(5), async {
        while closed() != "session-1\nsession-1\n" {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "closed: {:?}", closed());
}

/// A second thread given the first one's session id gets the conversation replayed.
#[tokio::test(flavor = "multi_thread")]
async fn reloads_previous_session() {
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history_file = history_dir
        .path()
        .join("history.json")
        .to_string_lossy()
        .into_owned();
    let Some(command) = mock_agent(&[history_file]) else {
        return;
    };
    let saved_sessions = |thread: &TestThread| -> Vec<acp::SessionId> {
        thread
            .events
            .iter()
            .filter_map(|event| match event {
                AgentThreadEvent::SessionStarted(session_id) => Some(session_id.clone()),
                _ => None,
            })
            .collect()
    };

    let mut first = start(command.clone(), None);
    first
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    // Agents don't keep a session without a prompt, so it isn't worth restoring yet.
    assert!(saved_sessions(&first).is_empty());
    first.update(|thread| thread.send("hello".into()));
    first
        .wait_until(|thread| !thread.is_working() && thread.entries().len() >= 3)
        .await;
    assert_eq!(saved_sessions(&first), [acp::SessionId::new("session-1")]);
    assert_eq!(first.thread.session_restore(), Some(SessionRestore::New));

    let mut second = start(command, Some(acp::SessionId::new("session-1")));
    second
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(
        second.thread.session_restore(),
        Some(SessionRestore::Loaded)
    );
    assert_eq!(
        second.thread.entries()[0],
        Entry::UserMessage("hello".into())
    );
    assert_eq!(
        second.thread.entries()[1],
        Entry::AgentMessage("Echo: hello".into())
    );
}

/// A thread given another's session to fork opens a fork of it when the agent can fork
/// sessions, which knows that conversation and is worth restoring at once. When forking
/// fails, a new session opens.
#[tokio::test(flavor = "multi_thread")]
async fn forks_the_session_it_was_given_when_the_agent_can() {
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history_file = history_dir
        .path()
        .join("history.json")
        .to_string_lossy()
        .into_owned();
    let Some(mut command) = mock_agent(&[history_file]) else {
        return;
    };
    command.env.insert("MOCK_FORK".into(), "1".into());
    let mut source = start(command.clone(), None);
    source
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    source.update(|thread| thread.send("hello".into()));
    source
        .wait_until(|thread| !thread.is_working() && thread.entries().len() >= 2)
        .await;

    let mut fork = start(command.clone(), None);
    fork.update(|thread| thread.fork_session(acp::SessionId::new("session-1")));
    fork.wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(fork.thread.session_restore(), Some(SessionRestore::Forked));
    assert!(fork.events.iter().any(|event| matches!(
        event,
        AgentThreadEvent::SessionStarted(session_id) if &*session_id.0 == "session-1-fork"
    )));
    fork.update(|thread| thread.send("recall".into()));
    fork.wait_until(|thread| !thread.is_working() && last_agent_message(thread).is_some())
        .await;
    assert_eq!(
        last_agent_message(&fork.thread).as_deref(),
        Some("Remembered: hello")
    );

    command.env.insert("MOCK_FORK".into(), "fail".into());
    let mut unforked = start(command, None);
    unforked.update(|thread| thread.fork_session(acp::SessionId::new("session-1")));
    unforked
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(unforked.thread.session_restore(), Some(SessionRestore::New));
}

/// An agent that forks sessions but can neither load nor resume them goes on in the fork it
/// made, as it answered it: the fork isn't opened again by its id, which such an agent
/// couldn't (Zed's 56fe3b83), and every message after the first goes to it too.
#[tokio::test(flavor = "multi_thread")]
async fn goes_on_in_a_fork_the_agent_cant_load() {
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history_file = history_dir
        .path()
        .join("history.json")
        .to_string_lossy()
        .into_owned();
    let Some(mut command) = mock_agent(&[history_file]) else {
        return;
    };
    command.env.insert("MOCK_FORK".into(), "1".into());
    command.env.insert("MOCK_NO_LOAD".into(), "1".into());
    let mut source = start(command.clone(), None);
    source
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    source.update(|thread| thread.send("hello".into()));
    source
        .wait_until(|thread| !thread.is_working() && thread.entries().len() >= 2)
        .await;

    let mut fork = start(command, None);
    fork.update(|thread| thread.fork_session(acp::SessionId::new("session-1")));
    fork.wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert!(!fork.thread.state.capabilities.load_session);
    assert!(
        fork.thread
            .state
            .capabilities
            .session_capabilities
            .resume
            .is_none()
    );
    assert_eq!(fork.thread.session_restore(), Some(SessionRestore::Forked));
    for sent in 1..=2 {
        fork.update(|thread| thread.send("recall".into()));
        fork.wait_until(|thread| !thread.is_working() && agent_messages(thread).len() >= sent)
            .await;
        assert_eq!(
            last_agent_message(&fork.thread).as_deref(),
            Some("Remembered: hello")
        );
    }
    assert_eq!(agent_messages(&fork.thread).len(), 2);
    let sessions: Vec<&str> = fork
        .events
        .iter()
        .filter_map(|event| match event {
            AgentThreadEvent::SessionStarted(session_id) => Some(&*session_id.0),
            _ => None,
        })
        .collect();
    assert_eq!(sessions, ["session-1-fork"]);
    assert_eq!(fork.thread.session_restore(), Some(SessionRestore::Forked));
}

/// An agent that resumes sessions but can't load them goes on in the previous session,
/// which it doesn't replay; one that does both loads it, which replays it. When resuming
/// fails, a new session opens without the conversation.
#[tokio::test(flavor = "multi_thread")]
async fn resumes_the_previous_session_when_the_agent_cant_load_it() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    command.env.insert("MOCK_RESUME".into(), "1".into());
    let session = Some(acp::SessionId::new("session-1"));
    let mut resumed = start(command.clone(), session.clone());
    resumed
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(
        resumed.thread.session_restore(),
        Some(SessionRestore::ResumedWithoutHistory)
    );
    // It goes on in the session it had rather than starting another.
    assert!(
        !resumed
            .events
            .iter()
            .any(|event| matches!(event, AgentThreadEvent::SessionStarted(_)))
    );
    assert!(resumed.thread.entries().is_empty());
    resumed.update(|thread| thread.send("hello".into()));
    resumed
        .wait_until(|thread| !thread.is_working() && last_agent_message(thread).is_some())
        .await;
    assert_eq!(
        last_agent_message(&resumed.thread).as_deref(),
        Some("Echo: hello")
    );
    // With the conversation agentZ kept, its earlier messages show, so nothing says they can't.
    let kept = Transcript::from(resumed.thread.transcript().expect("the conversation"));
    drop(resumed);
    let mut kept_resumed = start(command.clone(), session.clone());
    kept_resumed.update(|thread| thread.restore_transcript(kept.clone()));
    kept_resumed
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(kept_resumed.thread.entries(), kept.entries);
    assert_eq!(
        kept_resumed.thread.session_restore(),
        Some(SessionRestore::Loaded)
    );
    drop(kept_resumed);

    let history_dir = tempfile::tempdir().expect("temp dir");
    let history_file = history_dir
        .path()
        .join("history.json")
        .to_string_lossy()
        .into_owned();
    let Some(mut recording) = mock_agent(&[history_file]) else {
        return;
    };
    recording.env = command.env.clone();
    let mut first = start(recording.clone(), None);
    first
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    first.update(|thread| thread.send("hello".into()));
    first
        .wait_until(|thread| !thread.is_working() && thread.entries().len() >= 3)
        .await;
    let mut loaded = start(recording, session.clone());
    loaded
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(
        loaded.thread.session_restore(),
        Some(SessionRestore::Loaded)
    );
    assert_eq!(
        loaded.thread.entries()[0],
        Entry::UserMessage("hello".into())
    );

    command.env.insert("MOCK_RESUME".into(), "fail".into());
    let mut unresumed = start(command, session);
    unresumed
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(
        unresumed.thread.session_restore(),
        Some(SessionRestore::Unavailable)
    );
}

/// A session that doesn't load leaves the new one without the conversation: messages fail
/// rather than go to an agent that doesn't know it, until the user sends one anyway. When
/// the agent is logged in to another account than the session ran on, the thread says so.
#[tokio::test(flavor = "multi_thread")]
async fn holds_messages_when_the_conversation_is_lost() {
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history_file = history_dir
        .path()
        .join("history.json")
        .to_string_lossy()
        .into_owned();
    let Some(mut command) = mock_agent(&[history_file]) else {
        return;
    };
    let home = tempfile::tempdir().expect("temp dir");
    command.env.insert(
        "MOCK_HOME".into(),
        home.path().to_string_lossy().into_owned(),
    );
    let email = home.path().join("email");
    std::fs::write(&email, "a@example.com").expect("written");
    let session_logins = |thread: &TestThread| -> Vec<LoginIdentity> {
        thread
            .events
            .iter()
            .filter_map(|event| match event {
                AgentThreadEvent::SessionLogin(login) => Some(login.clone()),
                _ => None,
            })
            .collect()
    };
    let login = |email: &str| LoginIdentity {
        kind: "account".into(),
        key: Some(email.into()),
    };

    let mut first = start(command.clone(), None);
    first
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    first.update(|thread| thread.send("hello".into()));
    first
        .wait_until(|thread| !thread.is_working() && thread.entries().len() >= 3)
        .await;
    assert_eq!(session_logins(&first), [login("a@example.com")]);

    let session = Some(acp::SessionId::new("session-1"));
    let mut same = start(command.clone(), session.clone());
    same.update(|thread| thread.set_session_login(Some(login("a@example.com"))));
    same.wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(same.thread.session_restore(), Some(SessionRestore::Loaded));
    assert_eq!(same.thread.lost_history(), None);
    drop(same);

    std::fs::write(&email, "b@example.com").expect("written");
    let mut other = start(command, session);
    other.update(|thread| thread.set_session_login(Some(login("a@example.com"))));
    // Sent while the session opens, it waits for it.
    other.update(|thread| thread.send("go on".into()));
    other
        .wait_until(|thread| {
            thread.failed_message() == Some(FailedMessage::LostHistory)
                && thread.lost_history() == Some(LostHistory::AccountChanged)
        })
        .await;
    assert_eq!(
        other.thread.session_restore(),
        Some(SessionRestore::Unavailable)
    );
    assert!(!other.thread.is_working());
    other.update(|thread| thread.send("are you there?".into()));
    assert_eq!(
        other.thread.failed_message(),
        Some(FailedMessage::LostHistory)
    );
    assert!(!other.thread.is_working());
    assert!(session_logins(&other).is_empty());

    other.update(AgentThread::retry_message);
    other
        .wait_until(|thread| {
            !thread.is_working()
                && thread
                    .entries()
                    .contains(&Entry::AgentMessage("Echo: are you there?".into()))
        })
        .await;
    assert_eq!(other.thread.failed_message(), None);
    assert_eq!(other.thread.lost_history(), None);
    assert_eq!(session_logins(&other), [login("b@example.com")]);
    other.update(|thread| thread.send("next".into()));
    other
        .wait_until(|thread| {
            !thread.is_working()
                && thread
                    .entries()
                    .contains(&Entry::AgentMessage("Echo: next".into()))
        })
        .await;
    let replies: Vec<&Entry> = other
        .thread
        .entries()
        .iter()
        .filter(|entry| matches!(entry, Entry::AgentMessage(_)))
        .collect();
    assert_eq!(
        replies,
        [
            &Entry::AgentMessage("Echo: are you there?".into()),
            &Entry::AgentMessage("Echo: next".into())
        ]
    );
}

/// A thread started with its transcript shows it, and drops what the agent replays of it as
/// the session loads, as when the agent reloads. One that has none yet keeps the replay.
#[tokio::test(flavor = "multi_thread")]
async fn keeps_its_transcript_over_the_replay() {
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history_file = history_dir
        .path()
        .join("history.json")
        .to_string_lossy()
        .into_owned();
    let Some(command) = mock_agent(&[history_file]) else {
        return;
    };
    let mut first = start(command.clone(), None);
    assert_eq!(first.thread.conversation_revision(), None);
    first
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    first.update(|thread| thread.send("hello".into()));
    first
        .wait_until(|thread| !thread.is_working() && thread.entries().len() >= 3)
        .await;
    let transcript = Transcript::from(first.thread.transcript().expect("the whole conversation"));
    assert_eq!(transcript.entries, first.thread.entries());
    assert_eq!(transcript.finished_turns.len(), 1);
    assert!(transcript.sent_times.iter().any(|(index, _)| *index == 0));

    // Only the end of a long conversation comes back from some agents: the thread keeps
    // the start the agent no longer replays.
    let mut kept = transcript.clone();
    kept.entries
        .insert(0, Entry::AgentMessage("From before the replay".into()));
    let session = Some(acp::SessionId::new("session-1"));
    let mut second = start(command.clone(), session.clone());
    second.update(|thread| thread.restore_transcript(kept.clone()));
    assert_eq!(second.thread.entries(), kept.entries);
    assert!(second.thread.conversation_revision().is_some());
    second
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(
        second.thread.session_restore(),
        Some(SessionRestore::Loaded)
    );
    assert_eq!(second.thread.entries(), kept.entries);
    assert_eq!(
        second.thread.transcript().map(Transcript::from),
        Some(kept.clone())
    );

    second.update(AgentThread::reload);
    second
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(second.thread.entries(), kept.entries);

    let mut replayed = start(command, session);
    replayed
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    // A replayed tool call has no times: it didn't run here.
    let untimed = |entries: &[Entry]| -> Vec<Entry> {
        entries
            .iter()
            .cloned()
            .map(|mut entry| {
                if let Entry::ToolCall(tool_call) = &mut entry {
                    tool_call.started_at = None;
                    tool_call.duration = None;
                }
                entry
            })
            .collect()
    };
    assert_eq!(replayed.thread.entries(), untimed(&transcript.entries));
}

/// Every page of an agent's sessions is listed, and a thread opened with a listed session
/// loads that session's conversation. Agents that can't list, or want a login, say so.
#[tokio::test(flavor = "multi_thread")]
async fn lists_an_agents_sessions() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    let unsupported = list_sessions(ready(command.clone()), true)
        .await
        .expect("listing");
    assert!(matches!(unsupported, SessionListing::Unsupported));

    let sessions_dir = tempfile::tempdir().expect("temp dir");
    let sessions_file = sessions_dir.path().join("sessions.json");
    let sessions: Vec<Value> = (1..=5)
        .map(|number| {
            serde_json::json!({
                "sessionId": format!("listed-{number}"),
                "cwd": format!("/projects/{}", number % 2),
                "title": format!("Session {number}"),
                "history": [{"sessionUpdate": "agent_message_chunk",
                             "content": {"type": "text", "text": format!("Earlier {number}")}}],
            })
        })
        .collect();
    std::fs::write(&sessions_file, serde_json::to_vec(&sessions).expect("json"))
        .expect("writing sessions");
    command.env.insert(
        "MOCK_SESSIONS_FILE".into(),
        sessions_file.to_string_lossy().into_owned(),
    );
    let SessionListing::Listed(listed) = list_sessions(ready(command.clone()), true)
        .await
        .expect("listing")
    else {
        panic!("the mock agent lists its sessions");
    };
    let ids: Vec<&str> = listed
        .iter()
        .map(|session| &*session.session_id.0)
        .collect();
    assert_eq!(
        ids,
        ["listed-1", "listed-2", "listed-3", "listed-4", "listed-5"]
    );
    assert_eq!(listed[1].cwd, PathBuf::from("/projects/0"));
    assert_eq!(listed[1].title.as_deref(), Some("Session 2"));

    let mut thread = start(command.clone(), Some(acp::SessionId::new("listed-3")));
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(
        thread.thread.entries(),
        [Entry::AgentMessage("Earlier 3".into())]
    );

    command.env.insert(
        "MOCK_LOGIN_FILE".into(),
        sessions_dir
            .path()
            .join("logged-in")
            .to_string_lossy()
            .into_owned(),
    );
    let logged_out = list_sessions(ready(command), true).await.expect("listing");
    assert!(matches!(logged_out, SessionListing::LoggedOut));
}

/// An agent that can't start says why as it exits, rather than once listing takes too long.
#[tokio::test(flavor = "multi_thread")]
async fn listing_says_why_the_agent_exited() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    command.args = vec![
        "-c".into(),
        "import sys; sys.exit('no such module: agent')".into(),
    ];
    let listing =
        tokio::time::timeout(Duration::from_secs(10), list_sessions(ready(command), true))
            .await
            .expect("an answer as the agent exits");
    let error = format!("{:#}", listing.expect_err("the agent exited"));
    assert!(error.contains("no such module: agent"), "{error}");
}

/// An agent that deletes sessions is asked to, on ACP v1 and v2, and a session it no longer
/// has counts as deleted, as Zed takes it. Agents that can't delete sessions say so.
#[tokio::test(flavor = "multi_thread")]
async fn deletes_an_agents_sessions() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    let session = |id: &str| acp::SessionId::new(id.to_string());
    let unsupported = delete_sessions(ready(command.clone()), true, vec![session("listed-1")])
        .await
        .expect("deleting");
    assert_eq!(unsupported, SessionDeletion::Unsupported);

    let sessions_dir = tempfile::tempdir().expect("temp dir");
    let sessions_file = sessions_dir.path().join("sessions.json");
    let deleted_file = sessions_dir.path().join("deleted");
    let sessions: Vec<Value> = (1..=3)
        .map(|number| serde_json::json!({"sessionId": format!("listed-{number}"), "cwd": "/"}))
        .collect();
    std::fs::write(&sessions_file, serde_json::to_vec(&sessions).expect("json"))
        .expect("writing sessions");
    command.env.insert(
        "MOCK_SESSIONS_FILE".into(),
        sessions_file.to_string_lossy().into_owned(),
    );
    command.env.insert(
        "MOCK_DELETED_FILE".into(),
        deleted_file.to_string_lossy().into_owned(),
    );
    let deleted = delete_sessions(
        ready(command.clone()),
        false,
        vec![session("listed-1"), session("listed-1")],
    )
    .await
    .expect("deleting");
    assert_eq!(deleted, SessionDeletion::Deleted);
    command.env.insert("MOCK_ACP_V2".into(), "1".into());
    let deleted = delete_sessions(ready(command.clone()), true, vec![session("listed-3")])
        .await
        .expect("deleting on v2");
    assert_eq!(deleted, SessionDeletion::Deleted);
    assert_eq!(
        std::fs::read_to_string(&deleted_file).expect("the deleted sessions"),
        "listed-1\nlisted-3\n"
    );
    let SessionListing::Listed(listed) =
        list_sessions(ready(command), true).await.expect("listing")
    else {
        panic!("the mock agent lists its sessions");
    };
    let ids: Vec<&str> = listed
        .iter()
        .map(|session| &*session.session_id.0)
        .collect();
    assert_eq!(ids, ["listed-2"]);
}
