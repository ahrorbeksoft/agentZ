//! Agents' sessions as threads: forking them from a reply, merging a fork back, subchats,
//! importing an agent's own sessions, and deleting them with their threads.

use super::*;

/// An agent that forks sessions forks the source's for a fork from its last reply, which then
/// knows the conversation: none waits for the fork's first message, and the fork goes on in
/// that session. A fork from an earlier reply, which the source's session can't be, brings the
/// conversation with its first message as before.
#[tokio::test(flavor = "multi_thread")]
async fn forks_the_agents_session_from_the_last_reply() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history = history_dir.path().join("history.json");
    command.args.push(history.to_string_lossy().into_owned());
    command.env.insert("MOCK_FORK".into(), "1".into());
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
    let source = ConnectionId::Thread(thread_id);
    client.subscribe_thread(source).await;
    for (prompt, reply) in [
        ("build the page", "Echo: build the page"),
        ("add a test", "Echo: add a test"),
    ] {
        client
            .ok(Request::Prompt {
                connection: source,
                prompt: PromptPart::text(prompt),
                message_id: None,
            })
            .await;
        client
            .wait_until(|client| {
                let thread = client.thread(source);
                !thread.is_working() && agent_text(thread).ends_with(reply)
            })
            .await;
    }
    client
        .wait_until(|client| {
            client
                .project_thread(thread_id)
                .is_some_and(|thread| thread.session_id.is_some())
        })
        .await;
    let entries = client.thread(source).entries().to_vec();
    let first_reply = entries
        .iter()
        .position(|entry| matches!(entry, Entry::AgentMessage(_)))
        .expect("the first reply");
    let last_reply = entries
        .iter()
        .rposition(|entry| matches!(entry, Entry::AgentMessage(_)))
        .expect("the last reply");

    let Response::ThreadCreated(fork_id) = client
        .ok(Request::ForkThread {
            thread_id,
            entry: last_reply,
        })
        .await
    else {
        panic!("expected a thread");
    };
    let fork = ConnectionId::Thread(fork_id);
    client.subscribe_thread(fork).await;
    client
        .wait_until(|client| {
            let thread = client.thread(fork);
            thread.session_restore() == Some(SessionRestore::Forked)
                && thread.pending_handoffs().is_empty()
                && client
                    .project_thread(fork_id)
                    .and_then(|thread| thread.session_id.as_deref())
                    == Some("session-1-fork")
        })
        .await;
    // It keeps the conversation it began with, and its source.
    assert_eq!(client.thread(fork).entries(), entries.as_slice());
    assert_eq!(
        client
            .project_thread(fork_id)
            .and_then(|thread| thread.forked_from),
        Some(projects::ForkPoint {
            thread: thread_id,
            entries: entries.len(),
            // What the app's chip counts: the agent knows the conversation, so no handoff says.
            messages: 4,
        })
    );
    let saved = server
        .data_dir
        .path()
        .join(format!("handoffs/{}.json", fork_id.0));
    assert!(!saved.exists());
    client
        .ok(Request::Prompt {
            connection: fork,
            prompt: PromptPart::text("recall"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(fork);
            !thread.is_working()
                && agent_text(thread).ends_with("Remembered: build the page, add a test")
        })
        .await;

    let Response::ThreadCreated(early_id) = client
        .ok(Request::ForkThread {
            thread_id,
            entry: first_reply,
        })
        .await
    else {
        panic!("expected a thread");
    };
    let early = ConnectionId::Thread(early_id);
    client.subscribe_thread(early).await;
    client
        .wait_until(|client| client.thread(early).status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(
        client.thread(early).session_restore(),
        Some(SessionRestore::New)
    );
    let handoff = client
        .thread(early)
        .pending_handoffs()
        .first()
        .cloned()
        .expect("the conversation waits for the fork's first message");
    assert_eq!(handoff.source, HandoffSource::Fork { source: thread_id });
    client
        .ok(Request::Prompt {
            connection: early,
            prompt: PromptPart::text("try another way"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(early);
            !thread.is_working()
                && agent_text(thread).ends_with("Echo: try another way [with agentz://handoff]")
        })
        .await;
}

/// Fork from This Response: a thread in the same folder that begins with the conversation up
/// to the end of that reply's turn, which its first message brings. Merge Back hands what
/// happened in the fork since to the source's next message.
#[tokio::test(flavor = "multi_thread")]
async fn forks_a_thread_from_a_reply_and_merges_it_back() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let source = ConnectionId::Thread(thread_id);
    client.subscribe_thread(source).await;
    for (prompt, reply) in [
        ("build the page", "Echo: build the page"),
        ("add a test", "Echo: add a test"),
    ] {
        client
            .ok(Request::Prompt {
                connection: source,
                prompt: PromptPart::text(prompt),
                message_id: None,
            })
            .await;
        client
            .wait_until(|client| {
                let thread = client.thread(source);
                !thread.is_working() && agent_text(thread).ends_with(reply)
            })
            .await;
    }
    let entries = client.thread(source).entries().to_vec();
    let reply = entries
        .iter()
        .position(|entry| matches!(entry, Entry::AgentMessage(_)))
        .expect("the first reply");
    let end = entries
        .iter()
        .rposition(|entry| matches!(entry, Entry::UserMessage(_)))
        .expect("the second message");

    let error = client
        .request(Request::ForkThread {
            thread_id,
            entry: end,
        })
        .await
        .expect_err("a message isn't a reply");
    assert!(error.message.contains("reply"), "{}", error.message);
    let error = client
        .request(Request::MergeBack(thread_id))
        .await
        .expect_err("the thread isn't a fork");
    assert!(error.message.contains("isn't a fork"), "{}", error.message);

    let Response::ThreadCreated(fork_id) = client
        .ok(Request::ForkThread {
            thread_id,
            entry: reply,
        })
        .await
    else {
        panic!("expected a thread");
    };
    let fork = ConnectionId::Thread(fork_id);
    client.subscribe_thread(fork).await;
    let record = |client: &TestClient, id: ThreadId| {
        client
            .projects
            .as_ref()
            .and_then(|projects| projects.threads.iter().find(|thread| thread.id == id))
            .cloned()
            .expect("the thread")
    };
    let fork_record = record(&client, fork_id);
    assert_eq!(
        fork_record.title,
        format!("{} fork", record(&client, thread_id).title)
    );
    assert_eq!(
        fork_record.forked_from,
        Some(projects::ForkPoint {
            thread: thread_id,
            entries: end,
            messages: 2,
        })
    );
    assert!(!fork_record.is_draft);
    client
        .wait_until(|client| client.thread(fork).entries() == &entries[..end])
        .await;
    let handoff = client
        .thread(fork)
        .pending_handoffs()
        .first()
        .cloned()
        .expect("the conversation waits for the fork's first message");
    assert_eq!(handoff.source, HandoffSource::Fork { source: thread_id });
    assert_eq!(handoff.messages, 2);
    assert!(handoff.text.contains("is a fork of thread"));
    assert!(!handoff.text.contains("add a test"));
    let saved = server
        .data_dir
        .path()
        .join(format!("handoffs/{}.json", fork_id.0));
    assert!(saved.exists());

    client
        .ok(Request::Prompt {
            connection: fork,
            prompt: PromptPart::text("try another way"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(fork);
            !thread.is_working()
                && agent_text(thread).ends_with("Echo: try another way [with agentz://handoff]")
        })
        .await;
    assert!(client.thread(fork).pending_handoffs().is_empty());
    client.wait_until(|_| !saved.exists()).await;

    // Merged twice before the source's next message, it brings the latest once.
    client.ok(Request::MergeBack(fork_id)).await;
    client.ok(Request::MergeBack(fork_id)).await;
    let pending = client.thread(source).pending_handoffs().to_vec();
    assert_eq!(pending.len(), 1, "{pending:?}");
    assert!(matches!(
        &pending[0].source,
        HandoffSource::Merge { fork, .. } if *fork == fork_id
    ));
    assert_eq!(pending[0].messages, 2);
    assert!(pending[0].text.contains("Merged back"));
    assert!(pending[0].text.contains("try another way"));
    assert!(!pending[0].text.contains("turn=\"1\""));

    client
        .ok(Request::Prompt {
            connection: source,
            prompt: PromptPart::text("keep it"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(source);
            !thread.is_working()
                && agent_text(thread).ends_with("Echo: keep it [with agentz://handoff]")
        })
        .await;
    let thread = client.thread(source);
    assert!(thread.pending_handoffs().is_empty());
    let message = thread
        .entries()
        .iter()
        .rposition(|entry| matches!(entry, Entry::UserMessage(_)))
        .expect("the message");
    assert!(matches!(
        thread.handoff_mark(message).map(|mark| &mark.source),
        Some(HandoffSource::Merge { fork, .. }) if *fork == fork_id
    ));
}

/// An agent's sessions list with the project each would go to, import as threads in that
/// project (once), and load their conversation when opened.
#[tokio::test(flavor = "multi_thread")]
async fn lists_and_imports_an_agents_sessions() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let project_dir = tempfile::tempdir().expect("temp dir");
    // Agents report folders as they were given, which may not be canonical (`/var` on macOS
    // is `/private/var`).
    let project_path = project_dir.path().to_path_buf();
    let elsewhere = data_dir.path().to_path_buf();
    let sessions_file = data_dir.path().join("sessions.json");
    let sessions = json!([
        {"sessionId": "fix-login", "cwd": project_path, "title": "Fix the login",
         "updatedAt": "2026-05-01T10:00:00Z",
         "history": [{"sessionUpdate": "agent_message_chunk",
                      "content": {"type": "text", "text": "Fixed it earlier."}}]},
        {"sessionId": "untitled", "cwd": project_path},
        {"sessionId": "other-folder", "cwd": elsewhere, "title": "Somewhere else"},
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
    let Response::ProjectAdded(project_id) = client
        .ok(Request::AddProject {
            path: project_path.clone(),
        })
        .await
    else {
        panic!("expected a project");
    };
    assert!(
        client
            .welcome
            .capabilities
            .iter()
            .any(|capability| capability == agentz_protocol::CAPABILITY_IMPORT_SESSIONS)
    );

    let list = async |client: &mut TestClient| match client
        .ok(Request::ListAgentSessions {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
        })
        .await
    {
        Response::AgentSessions(AgentSessions::Listed(sessions)) => sessions,
        response => panic!("unexpected response: {response:?}"),
    };
    let sessions = list(&mut client).await;
    let summary: Vec<_> = sessions
        .iter()
        .map(|session| {
            (
                session.session_id.as_str(),
                session.title.as_deref(),
                session.project_id,
                session.thread_id,
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("fix-login", Some("Fix the login"), Some(project_id), None),
            ("untitled", None, Some(project_id), None),
            ("other-folder", Some("Somewhere else"), None, None),
        ]
    );
    let updated_at = sessions[0].updated_at.expect("a time");
    assert_eq!(
        updated_at
            .duration_since(std::time::UNIX_EPOCH)
            .expect("after the epoch")
            .as_secs(),
        1_777_629_600
    );

    let Response::ThreadsImported(imported) = client
        .ok(Request::ImportAgentSessions {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
            sessions: sessions.clone(),
            archived: false,
        })
        .await
    else {
        panic!("expected imported threads");
    };
    assert_eq!(imported.len(), 2, "the session outside a project stays out");
    let projects = client.projects.clone().expect("projects");
    let titles: Vec<_> = imported
        .iter()
        .map(|id| {
            let thread = projects
                .threads
                .iter()
                .find(|thread| thread.id == *id)
                .expect("an imported thread");
            (thread.title.as_str(), thread.last_activity_at)
        })
        .collect();
    assert_eq!(titles[0], ("Fix the login", Some(updated_at)));
    assert_eq!(titles[1].0, "Imported thread");

    let listed_again = list(&mut client).await;
    assert_eq!(listed_again[0].thread_id, Some(imported[0]));
    let Response::ThreadsImported(again) = client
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
    assert!(again.is_empty(), "sessions are imported once");

    let connection = ConnectionId::Thread(imported[0]);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| agent_text(client.thread(connection)) == "Fixed it earlier.")
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn subchat_opens_beside_a_thread_with_its_conversation() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let source = ConnectionId::Thread(thread_id);
    client.subscribe_thread(source).await;
    prompt_and_wait(&mut client, thread_id, "build the page").await;
    let entries = client.thread(source).entries().to_vec();

    // With a draft, it waits for the user's first message.
    let Response::ThreadCreated(drafted) = client
        .ok(Request::ForkSubchat {
            thread_id,
            prompt: None,
            draft: Some("what's left?".into()),
        })
        .await
    else {
        panic!("expected a thread");
    };
    client.subscribe_thread(ConnectionId::Thread(drafted)).await;
    let record = client
        .project_thread(drafted)
        .cloned()
        .expect("the subchat");
    assert_eq!(
        record.subchat,
        Some(projects::Subchat {
            parent: thread_id,
            entries: entries.len(),
        })
    );
    assert_eq!(record.parent(), Some(thread_id));
    assert_eq!(record.title, "Subchat");
    // A draft until its first message, kept by what's typed in it.
    assert!(record.is_draft);
    assert_eq!(record.unsent_text.as_deref(), Some("what's left?"));
    assert!(
        client
            .thread(ConnectionId::Thread(drafted))
            .entries()
            .is_empty()
    );
    let sources: Vec<HandoffSource> = client
        .thread(ConnectionId::Thread(drafted))
        .pending_handoffs()
        .iter()
        .map(|handoff| handoff.source.clone())
        .collect();
    assert_eq!(
        sources,
        [
            HandoffSource::Fork { source: thread_id },
            HandoffSource::Subchat { parent: thread_id },
        ]
    );

    // With a prompt, it goes at once, with the conversation, and the thread is as it was.
    let Response::ThreadCreated(subchat) = client
        .ok(Request::ForkSubchat {
            thread_id,
            prompt: Some("what next?".into()),
            draft: None,
        })
        .await
    else {
        panic!("expected a thread");
    };
    let connection = ConnectionId::Thread(subchat);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && agent_text(thread).starts_with("Echo: what next? [with agentz://handoff")
        })
        .await;
    assert!(client.thread(connection).pending_handoffs().is_empty());
    assert_eq!(client.thread(source).entries(), entries.as_slice());
    assert!(
        client
            .project_thread(subchat)
            .is_some_and(|record| !record.is_draft)
    );

    // Started with nothing sent or typed and left, it goes, as a new thread left empty does;
    // the one with a draft stays.
    let Response::ThreadCreated(empty) = client
        .ok(Request::ForkSubchat {
            thread_id,
            prompt: None,
            draft: None,
        })
        .await
    else {
        panic!("expected a thread");
    };
    client.subscribe_thread(ConnectionId::Thread(empty)).await;
    for left in [empty, drafted] {
        client
            .ok(Request::UnsubscribeThread(ConnectionId::Thread(left)))
            .await;
    }
    client
        .wait_until(|client| client.project_thread(empty).is_none())
        .await;
    assert!(client.project_thread(drafted).is_some());
}

/// Deleting a thread deletes the sessions it made or loaded from its agent's history, its
/// subthreads' too, so they don't come back to import; not its agent's own subagents'
/// sessions, which are the agent's.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_thread_deletes_its_agents_sessions() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let project_dir = tempfile::tempdir().expect("temp dir");
    let sessions_file = data_dir.path().join("sessions.json");
    let deleted_file = data_dir.path().join("deleted");
    let project_path = project_dir.path().to_path_buf();
    let sessions = json!([
        {"sessionId": "fix-login", "cwd": project_path, "title": "Fix the login"},
        {"sessionId": "untitled", "cwd": project_path},
    ]);
    std::fs::write(&sessions_file, sessions.to_string()).expect("writing sessions");
    for (variable, path) in [
        ("MOCK_SESSIONS_FILE", &sessions_file),
        ("MOCK_DELETED_FILE", &deleted_file),
    ] {
        command
            .env
            .insert(variable.into(), path.to_string_lossy().into_owned());
    }
    let Some(server) = TestServer::start_with_agent(data_dir, project_dir, command) else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(&project_path).await;
    let list = async |client: &mut TestClient| match client
        .ok(Request::ListAgentSessions {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
        })
        .await
    {
        Response::AgentSessions(AgentSessions::Listed(sessions)) => sessions,
        response => panic!("unexpected response: {response:?}"),
    };
    let deleted = || {
        let mut deleted: Vec<String> = std::fs::read_to_string(&deleted_file)
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect();
        deleted.sort();
        deleted
    };

    let sessions = list(&mut client).await;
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
    let fix_login = imported
        .iter()
        .copied()
        .find(|thread_id| {
            client
                .project_thread(*thread_id)
                .is_some_and(|thread| thread.session_id.as_deref() == Some("fix-login"))
        })
        .expect("the imported thread");
    client.ok(Request::DeleteThread(fix_login)).await;
    eventually("its session is deleted", || deleted() == ["fix-login"]).await;
    let listed: Vec<String> = list(&mut client)
        .await
        .into_iter()
        .map(|session| session.session_id)
        .collect();
    assert_eq!(listed, ["untitled"]);

    // A thread with a subthread of agentZ's and its agent's own subagents.
    let parent = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;
    let helper = task_id(
        &client
            .tool(parent, "delegate_task", json!({"task": "hello"}))
            .await,
    );
    client.wait_until_ready(helper).await;
    prompt_and_wait(&mut client, parent, "subagents").await;
    let session_of = |client: &TestClient, thread_id| {
        client
            .project_thread(thread_id)
            .and_then(|thread| thread.session_id.clone())
            .expect("a session")
    };
    let mut expected = vec![session_of(&client, parent), session_of(&client, helper)];
    assert_ne!(expected[0], expected[1]);
    let subagent_sessions: Vec<String> = client
        .projects
        .as_ref()
        .expect("projects")
        .threads
        .iter()
        .filter_map(|thread| thread.task.as_ref()?.agent_session.clone())
        .collect();
    assert_eq!(subagent_sessions.len(), 2);
    client.ok(Request::DeleteThread(parent)).await;
    expected.push("fix-login".into());
    expected.sort();
    eventually("their sessions are deleted", || deleted() == expected).await;
    // Nothing else is on its way.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(deleted(), expected);
    assert!(
        subagent_sessions
            .iter()
            .all(|session| !deleted().contains(session))
    );
}
