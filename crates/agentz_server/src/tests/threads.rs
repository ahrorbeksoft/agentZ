//! A thread's life: prompting and naming it, retrying, drafts, archiving, snoozing, and
//! the agents kept or stopped behind it.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn prompts_a_thread_and_names_it() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    assert!(session.projects.projects.is_empty());

    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello there"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == "Echo: hello there"
        })
        .await;
    // The first prompt names the thread, and the session subscription hears about it.
    client
        .wait_until(|client| {
            client.projects.as_ref().is_some_and(|projects| {
                projects
                    .threads
                    .iter()
                    .any(|thread| thread.id == thread_id && thread.title == "hello there")
            })
        })
        .await;
    // The account's settings remember the options it offered.
    client
        .wait_until(|client| {
            client
                .accounts("mock")
                .account(AccountId(1))
                .is_some_and(|account| !account.settings.known_config_options.is_empty())
        })
        .await;

    client.ok(Request::DeleteThread(thread_id)).await;
    client
        .wait_until(|client| {
            client
                .events
                .iter()
                .any(|event| *event == Event::ConnectionClosed(connection))
        })
        .await;
    let error = client
        .request(Request::Prompt {
            connection,
            prompt: PromptPart::text("again"),
            message_id: None,
        })
        .await;
    assert!(error.is_err());
}

/// Retry sends a message whose turn failed again, with the conversation a fork brings, which
/// went with it the first time. The thread shows the message once.
#[tokio::test(flavor = "multi_thread")]
async fn retries_a_failed_message() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let old = ConnectionId::Thread(thread_id);
    client.subscribe_thread(old).await;
    client
        .ok(Request::Prompt {
            connection: old,
            prompt: PromptPart::text("build the page"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            !client.thread(old).is_working() && !agent_text(client.thread(old)).is_empty()
        })
        .await;
    let Response::ThreadCreated(new_id) = client
        .ok(Request::ForkThread {
            thread_id,
            entry: 1,
        })
        .await
    else {
        panic!("expected a thread");
    };
    let new = ConnectionId::Thread(new_id);
    client.subscribe_thread(new).await;

    client
        .ok(Request::Prompt {
            connection: new,
            prompt: PromptPart::text("network-error"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(new);
            !thread.is_working() && thread.failed_message() == Some(FailedMessage::TurnFailed)
        })
        .await;
    client.ok(Request::RetryMessage(new)).await;
    client
        .wait_until(|client| {
            let thread = client.thread(new);
            !thread.is_working()
                && agent_text(thread).ends_with("Echo: network-error [with agentz://handoff]")
        })
        .await;
    let thread = client.thread(new);
    assert_eq!(thread.failed_message(), None);
    assert_eq!(thread.turn_error(), None);
    let user_messages = thread
        .entries()
        .iter()
        .filter(|entry| matches!(entry, Entry::UserMessage(_)))
        .count();
    // The one the fork began with, and the retried one once.
    assert_eq!(user_messages, 2);
}

/// An archived thread's agent stops once nothing needs it and no client has the thread open,
/// and opening the thread again starts it.
#[tokio::test(flavor = "multi_thread")]
async fn stops_the_agent_of_an_archived_thread_left_idle() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let dir = tempfile::tempdir().expect("temp dir");
    let closed = dir.path().join("closed");
    command.env.insert(
        "MOCK_CLOSED_FILE".into(),
        closed.to_string_lossy().into_owned(),
    );
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == "Echo: hello"
        })
        .await;
    client.ok(Request::ArchiveThread(thread_id)).await;
    // It runs while it's open, past the moment a view takes to be rebuilt.
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(!closed.exists());

    client.ok(Request::UnsubscribeThread(connection)).await;
    // The file is there as soon as the mock opens it, before it has written the session.
    let deadline = Instant::now() + Duration::from_secs(10);
    let closed_sessions = loop {
        let closed_sessions = std::fs::read_to_string(&closed).unwrap_or_default();
        if !closed_sessions.is_empty() || Instant::now() >= deadline {
            break closed_sessions;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(
        closed_sessions.lines().count(),
        1,
        "the agent closed its session once"
    );

    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| client.thread(connection).status() == &ConnectionStatus::Ready)
        .await;
}

/// An agent that goes on sending after its turn, as Claude Agent does once a background task
/// ends, keeps running while it sends: it stops once it has been quiet for as long as its
/// thread allows.
#[tokio::test(flavor = "multi_thread")]
async fn keeps_an_agent_that_works_after_its_turn() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let dir = tempfile::tempdir().expect("temp dir");
    let closed = dir.path().join("closed");
    command.env.insert(
        "MOCK_CLOSED_FILE".into(),
        closed.to_string_lossy().into_owned(),
    );
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("background"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            agent_text(thread).contains("Working in the background.")
        })
        .await;
    // Archived, so 3 seconds without work would stop it.
    client.ok(Request::ArchiveThread(thread_id)).await;
    client.ok(Request::UnsubscribeThread(connection)).await;

    // It goes on for six seconds after its turn.
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(!closed.exists(), "the agent stopped while it worked");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !closed.exists() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(closed.exists(), "the agent kept running once it went quiet");
}

/// A new thread's first message is the server's once it says so, while what it mentions is
/// still read too: the thread is no draft any more, which would go as the user leaves it.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_whose_message_is_still_read_is_a_thread() {
    let Some(server) = TestServer::start() else {
        return;
    };
    // Reading it waits for something to write to it.
    let pipe = server.project_dir.path().join("plan");
    child_process::output(tokio::process::Command::new("mkfifo").arg(&pipe))
        .await
        .expect("a pipe");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: vec![
                PromptPart::Text("Go by ".into()),
                PromptPart::Path(pipe.clone()),
            ],
            message_id: None,
        })
        .await;
    // Answered once what the message changed was sent.
    client.ok(Request::Ping).await;
    let is_draft = client
        .project_thread(thread_id)
        .map(|thread| thread.is_draft);
    let shown = client.user_messages(thread_id);
    // First, as one still being read keeps the test from ending.
    tokio::task::spawn_blocking(move || {
        std::fs::OpenOptions::new().write(true).open(pipe).map(drop)
    })
    .await
    .expect("opened")
    .expect("the pipe");
    assert_eq!((is_draft, shown.len()), (Some(false), 0));
    client
        .wait_until(|client| client.user_messages(thread_id).len() == 1)
        .await;
}

/// A new thread is a draft until its first message, as in t3code: one left with nothing typed
/// is removed, and one with typed text stays until that's cleared.
#[tokio::test(flavor = "multi_thread")]
async fn removes_drafts_left_empty() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let old = ConnectionId::Thread(thread_id);
    client.subscribe_thread(old).await;
    let thread = |client: &TestClient, thread_id: ThreadId| {
        client
            .projects
            .as_ref()
            .and_then(|projects| {
                projects
                    .threads
                    .iter()
                    .find(|thread| thread.id == thread_id)
            })
            .cloned()
    };
    assert!(thread(&client, thread_id).is_some_and(|thread| thread.is_draft));
    client
        .ok(Request::Prompt {
            connection: old,
            prompt: PromptPart::text("build the page"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let view = client.thread(old);
            !view.is_working() && agent_text(view) == "Echo: build the page"
        })
        .await;
    assert!(thread(&client, thread_id).is_some_and(|thread| !thread.is_draft));

    let project_id = thread(&client, thread_id)
        .expect("the thread exists")
        .project_id;
    let mut drafts = Vec::new();
    for _ in 0..2 {
        match client
            .ok(Request::CreateThread {
                project_id,
                agent_id: AgentId::new("mock"),
                workspace: Default::default(),
                account: Default::default(),

                config_options: Vec::new(),
            })
            .await
        {
            Response::ThreadCreated(thread_id) => drafts.push(thread_id),
            response => panic!("unexpected response: {response:?}"),
        }
    }
    let [left, typed] = drafts[..] else {
        panic!("expected two threads");
    };
    for thread_id in drafts.iter().copied() {
        client
            .subscribe_thread(ConnectionId::Thread(thread_id))
            .await;
    }
    client
        .ok(Request::SetUnsentText {
            thread_id: typed,
            text: Some("fix the header".into()),
            mentions: Vec::new(),
        })
        .await;
    let mention = projects::UnsentMention {
        range: 8..19,
        target: projects::Mentioned::Path("/tmp/footer.css".into()),
    };
    client
        .ok(Request::SetUnsentText {
            thread_id,
            text: Some("and the @footer.css".into()),
            mentions: vec![mention.clone()],
        })
        .await;
    for thread_id in drafts.iter().copied() {
        client
            .ok(Request::UnsubscribeThread(ConnectionId::Thread(thread_id)))
            .await;
    }
    client
        .wait_until(|client| thread(client, left).is_none())
        .await;
    let typed_thread = thread(&client, typed).expect("typed text keeps a draft");
    assert!(typed_thread.is_draft);
    assert_eq!(typed_thread.unsent_text.as_deref(), Some("fix the header"));
    let typed_in_thread = thread(&client, thread_id).expect("the thread");
    assert_eq!(
        typed_in_thread.unsent_text.as_deref(),
        Some("and the @footer.css")
    );
    assert_eq!(typed_in_thread.unsent_mentions, vec![mention]);
    // Cleared, the draft goes like any other left empty.
    client
        .ok(Request::SetUnsentText {
            thread_id: typed,
            text: None,
            mentions: Vec::new(),
        })
        .await;
    client
        .wait_until(|client| thread(client, typed).is_none())
        .await;
    assert!(thread(&client, thread_id).is_some());
}

/// An empty draft whose client's connection drops waits for it: the user may be typing in it
/// meanwhile, which only the app has.
#[tokio::test(flavor = "multi_thread")]
async fn an_empty_draft_waits_for_its_dropped_client() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    client
        .subscribe_thread(ConnectionId::Thread(thread_id))
        .await;
    drop(client);
    // Past the 3 seconds one the user left stays.
    tokio::time::sleep(Duration::from_secs(5)).await;

    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    assert!(
        session
            .projects
            .threads
            .iter()
            .any(|thread| thread.id == thread_id && thread.is_draft)
    );
}

/// The point of the server: a turn keeps going without a client, and the next client sees
/// where it got to.
#[tokio::test(flavor = "multi_thread")]
async fn threads_outlive_their_clients() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("permission"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            !client
                .thread(connection)
                .state
                .permission_requests
                .is_empty()
        })
        .await;
    drop(client);

    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    assert_eq!(session.projects.blocked_threads, vec![thread_id]);
    assert_eq!(session.projects.working_threads, vec![thread_id]);
    client.projects = Some(session.projects);
    client.subscribe_thread(connection).await;
    let thread = client.thread(connection);
    assert!(thread.is_working());
    let request = thread
        .state
        .permission_requests
        .first()
        .expect("the request is still waiting")
        .clone();
    client
        .ok(Request::RespondToPermission {
            connection,
            tool_call_id: request.tool_call_id,
            option_id: acp::PermissionOptionId::new("allow"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread).ends_with("(chose allow)")
        })
        .await;
    client
        .wait_until(|client| {
            client.projects.as_ref().is_some_and(|projects| {
                projects.blocked_threads.is_empty()
                    && projects.working_threads.is_empty()
                    && projects
                        .threads
                        .iter()
                        .any(|thread| thread.id == thread_id && thread.completed_at.is_some())
            })
        })
        .await;
}

/// The sidebar shows a thread whose agent asked for input as awaiting it, until it's answered.
#[tokio::test(flavor = "multi_thread")]
async fn threads_waiting_for_input_are_marked() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("form"),
            message_id: None,
        })
        .await;
    let awaiting_input = move |client: &TestClient| {
        client
            .projects
            .as_ref()
            .is_some_and(|projects| projects.awaiting_input_threads.contains(&thread_id))
    };
    client
        .wait_until(move |client| {
            awaiting_input(client) && !client.thread(connection).elicitations().is_empty()
        })
        .await;
    let elicitation = client
        .thread(connection)
        .elicitations()
        .first()
        .expect("the agent asked for input")
        .clone();
    client
        .ok(Request::RespondToElicitation {
            connection,
            elicitation: elicitation.id,
            action: acp::ElicitationAction::Decline,
        })
        .await;
    client
        .wait_until(move |client| !awaiting_input(client))
        .await;
}

/// A snoozed thread keeps its wake time until a message brings it back, and one waiting on the
/// user isn't snoozed (t3code's snooze).
#[tokio::test(flavor = "multi_thread")]
async fn snoozed_threads_wake_when_messaged() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == "Echo: hello"
        })
        .await;
    let snoozed_until = move |client: &TestClient| client.project_thread(thread_id)?.snoozed_until;

    let error = client
        .request(Request::SnoozeThread {
            thread_id,
            until: SystemTime::now() - Duration::from_secs(60),
        })
        .await
        .expect_err("a wake time that has passed");
    assert_eq!(error.message, "the wake time has passed");
    // Times go to clients in whole milliseconds.
    let until = SystemTime::UNIX_EPOCH
        + Duration::from_millis(
            (SystemTime::now() + Duration::from_secs(3600))
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |since| since.as_millis() as u64),
        );
    client.ok(Request::SnoozeThread { thread_id, until }).await;
    client
        .wait_until(move |client| snoozed_until(client) == Some(until))
        .await;

    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("form"),
            message_id: None,
        })
        .await;
    client
        .wait_until(move |client| {
            snoozed_until(client).is_none()
                && client
                    .project_thread(thread_id)
                    .is_some_and(|thread| thread.woke_at.is_some())
        })
        .await;
    client
        .wait_until(move |client| {
            client
                .projects
                .as_ref()
                .is_some_and(|projects| projects.awaiting_input_threads.contains(&thread_id))
        })
        .await;
    let error = client
        .request(Request::SnoozeThread { thread_id, until })
        .await
        .expect_err("waiting for input");
    assert_eq!(
        error.message,
        "the thread is waiting for your answer, so it can't be snoozed"
    );
}

/// Threads left alone for as many days as the setting says are archived, but not those used
/// since, nor one a client has open. The server keeps the setting.
#[tokio::test(flavor = "multi_thread")]
async fn threads_left_alone_are_archived_when_asked() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let project_dir = tempfile::tempdir().expect("temp dir");
    let project_path = project_dir.path().to_path_buf();
    let sessions_file = data_dir.path().join("sessions.json");
    let sessions = json!([
        {"sessionId": "forgotten", "cwd": project_path, "title": "Forgotten",
         "updatedAt": "2020-01-01T00:00:00Z"},
        {"sessionId": "open", "cwd": project_path, "title": "Open",
         "updatedAt": "2020-01-01T00:00:00Z"},
        {"sessionId": "recent", "cwd": project_path, "title": "Recent",
         "updatedAt": "2999-01-01T00:00:00Z"},
    ]);
    std::fs::write(&sessions_file, sessions.to_string()).expect("writing sessions");
    command.env.insert(
        "MOCK_SESSIONS_FILE".into(),
        sessions_file.to_string_lossy().into_owned(),
    );
    let Some(server) = TestServer::start_with_agent(data_dir, project_dir, command) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client
        .ok(Request::AddProject {
            path: project_path.clone(),
        })
        .await;
    let Response::AgentSessions(AgentSessions::Listed(sessions)) = client
        .ok(Request::ListAgentSessions {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
        })
        .await
    else {
        panic!("expected sessions");
    };
    let Response::ThreadsImported(imported) = client
        .ok(Request::ImportAgentSessions {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
            sessions,
            archived: false,
        })
        .await
    else {
        panic!("expected imported threads");
    };
    let [forgotten, open, recent] = imported[..] else {
        panic!("expected three threads");
    };
    client.subscribe_thread(ConnectionId::Thread(open)).await;

    client.ok(Request::SetAutoArchive(Some(3))).await;
    let is_archived = |client: &TestClient, thread_id: ThreadId| {
        client
            .projects
            .as_ref()
            .and_then(|projects| {
                projects
                    .threads
                    .iter()
                    .find(|thread| thread.id == thread_id)
            })
            .is_some_and(|thread| thread.archived_at.is_some())
    };
    client
        .wait_until(|client| is_archived(client, forgotten))
        .await;
    assert!(!is_archived(&client, open), "a client has it open");
    assert!(!is_archived(&client, recent), "it was used lately");
    let kept = std::fs::read_to_string(server.data_dir.path().join("auto-archive.json"))
        .expect("the setting is kept");
    assert_eq!(kept.trim(), "3");
}

/// A new thread's message outlives an agent that can't start: it's in the conversation, not
/// sent, also once the server was started again, and Retry or the next message sends it once the
/// agent can start. Reload Agent starts the agent of its settings then too.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_message_to_an_agent_that_cant_start_is_kept_for_retry() {
    let Some(mock) = mock_agent() else {
        return;
    };
    let tools = tempfile::tempdir().expect("temp dir");
    let launcher = tools.path().join("agent");
    let install = || {
        use std::os::unix::fs::PermissionsExt as _;
        let script = format!(
            "#!/bin/sh\nexec '{}' '{}' \"$@\"\n",
            mock.path.display(),
            mock.args[0]
        );
        std::fs::write(&launcher, script).expect("written");
        std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755))
            .expect("runnable");
    };
    let command = AgentCommand {
        path: launcher.clone(),
        args: Vec::new(),
        ..mock.clone()
    };
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let mut threads = Vec::new();
    for _ in 0..2 {
        let thread_id = client.create_thread_in(project_id).await;
        let connection = ConnectionId::Thread(thread_id);
        client.subscribe_thread(connection).await;
        client
            .ok(Request::Prompt {
                connection,
                prompt: PromptPart::text("a long message"),
                message_id: None,
            })
            .await;
        threads.push(thread_id);
    }
    let is_kept = |client: &TestClient, thread_id| {
        let thread = client.thread(ConnectionId::Thread(thread_id));
        thread.failed_message() == Some(FailedMessage::TurnFailed)
            && matches!(thread.status(), ConnectionStatus::Failed(_))
            && client.user_messages(thread_id) == ["a long message"]
            && !thread.is_working()
    };
    client
        .wait_until(|client| threads.iter().all(|thread_id| is_kept(client, *thread_id)))
        .await;

    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);
    let Some(server) = TestServer::start_with_agent(server.data_dir, server.project_dir, command)
    else {
        return;
    };
    let mut client = server.connect().await;
    let [retried, messaged] = threads[..] else {
        unreachable!()
    };
    for thread_id in [retried, messaged] {
        client
            .subscribe_thread(ConnectionId::Thread(thread_id))
            .await;
        client.wait_until(|client| is_kept(client, thread_id)).await;
    }
    let opened = client
        .ok(Request::OpenLoginSession {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
        })
        .await;
    let Response::LoginSessionOpened(login) = opened else {
        panic!("expected a login session");
    };
    let login = ConnectionId::LoginSession(login);
    client.subscribe_thread(login).await;
    client
        .wait_until(|client| matches!(client.thread(login).status(), ConnectionStatus::Failed(_)))
        .await;

    install();
    // Its settings' session has no command to start again with either.
    client.ok(Request::Reload(login)).await;
    client
        .wait_until(|client| *client.thread(login).status() == ConnectionStatus::Ready)
        .await;
    client
        .ok(Request::RetryMessage(ConnectionId::Thread(retried)))
        .await;
    client
        .ok(Request::Prompt {
            connection: ConnectionId::Thread(messaged),
            prompt: PromptPart::text("and more"),
            message_id: None,
        })
        .await;
    for (thread_id, answer) in [
        (retried, "Echo: a long message"),
        (messaged, "Echo: a long message\n\nand more"),
    ] {
        let connection = ConnectionId::Thread(thread_id);
        client
            .wait_until(|client| {
                !client.thread(connection).is_working()
                    && agent_text(client.thread(connection)) == answer
            })
            .await;
        assert_eq!(client.thread(connection).failed_message(), None);
    }
}
