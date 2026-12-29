//! What a restart of the server cut short goes on once it's back: turns, delegated tasks,
//! agents' queued messages and the background work the agent waited on, unless the user
//! wouldn't want it to go on by itself.

use crate::server::restarts::{CONTINUE_PROMPT, SavedWork, UnfinishedWork};

use super::*;

/// Stops the server as Restart Server does, and starts another on the same data directory.
async fn restart(server: TestServer, client: TestClient, command: AgentCommand) -> TestServer {
    client_shuts_down(&server, client).await;
    TestServer::start_with_agent(server.data_dir, server.project_dir, command)
        .expect("the server starts again")
}

async fn client_shuts_down(server: &TestServer, mut client: TestClient) {
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
}

/// The mock agent, keeping its conversations in `history` so its sessions load after a
/// restart.
fn remembering_mock(history: &tempfile::TempDir) -> Option<AgentCommand> {
    let mut command = mock_agent()?;
    command.args.push(
        history
            .path()
            .join("history.json")
            .to_string_lossy()
            .into_owned(),
    );
    Some(command)
}

fn start(command: &AgentCommand) -> TestServer {
    TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
    )
    .expect("the server starts")
}

async fn connect_with_session(server: &TestServer) -> TestClient {
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    client
}

/// The thread's continuations, each sent by the server, not as the user.
fn continuations(client: &TestClient, thread_id: ThreadId) -> Vec<String> {
    let view = client.thread(ConnectionId::Thread(thread_id));
    view.entries()
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| match entry {
            Entry::UserMessage(text)
                if view.prompt_sender(index) == Some(ThreadCreator::Server) =>
            {
                Some(text.to_string())
            }
            _ => None,
        })
        .collect()
}

/// A turn running when the server stopped goes on with t3code's message once it's back, in
/// its session loaded again, and the message another thread's agent queued behind it is sent
/// after.
#[tokio::test(flavor = "multi_thread")]
async fn a_running_turn_is_continued_after_a_restart() {
    let history = tempfile::tempdir().expect("temp dir");
    let Some(command) = remembering_mock(&history) else {
        return;
    };
    let server = start(&command);
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let sender = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("running"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            client.thread(connection).entries.iter().any(
                |entry| matches!(entry, Entry::ToolCall(call) if call.id.0.as_ref() == "running-1"),
            )
        })
        .await;
    let queued = client
        .tool(
            sender,
            "agentz_thread_send",
            json!({"threadId": thread_id.0, "message": "after the turn", "mode": "queue"}),
        )
        .await;
    assert_eq!(queued["delivery"], json!("queued"), "{queued}");

    let server = restart(server, client, command).await;
    let mut client = connect_with_session(&server).await;
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            client.user_messages(thread_id).last().map(String::as_str) == Some("after the turn")
                && !client.thread(connection).is_working()
        })
        .await;
    assert_eq!(continuations(&client, thread_id), [CONTINUE_PROMPT]);
    let messages = client.user_messages(thread_id);
    assert_eq!(messages[messages.len() - 2], CONTINUE_PROMPT);
    let text = agent_text(client.thread(connection));
    assert!(text.contains(&format!("Echo: {CONTINUE_PROMPT}")), "{text}");
}

/// A delegated task running when the server stopped stays open: its child goes on and
/// reports to its parent as usual, instead of ending as Interrupted.
#[tokio::test(flavor = "multi_thread")]
async fn a_delegated_task_is_continued_and_reports_to_its_parent() {
    let history = tempfile::tempdir().expect("temp dir");
    let Some(command) = remembering_mock(&history) else {
        return;
    };
    let server = start(&command);
    let mut client = connect_with_session(&server).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    let child = task_id(
        &client
            .tool(parent, "delegate_task", json!({"task": "running"}))
            .await,
    );
    // Its agent has the task: one still to be sent goes itself, in place of a continuation.
    client.subscribe_thread(ConnectionId::Thread(child)).await;
    client
        .wait_until(|client| {
            client
                .thread(ConnectionId::Thread(child))
                .entries()
                .iter()
                .any(|entry| matches!(entry, Entry::ToolCall(_)))
        })
        .await;

    let server = restart(server, client, command).await;
    let mut client = connect_with_session(&server).await;
    assert_eq!(
        client.task(child).and_then(|task| task.outcome.clone()),
        None
    );
    client.subscribe_thread(ConnectionId::Thread(child)).await;
    client.subscribe_thread(ConnectionId::Thread(parent)).await;
    let notice = task_notice(&mut client, parent, child).await;
    assert!(notice.contains("[completed"), "{notice}");
    assert!(
        notice.contains(&format!("Echo: {CONTINUE_PROMPT}")),
        "{notice}"
    );
    assert_eq!(continuations(&client, child), [CONTINUE_PROMPT]);
    assert_eq!(
        client
            .task(child)
            .and_then(|task| task.outcome.as_ref())
            .map(|outcome| outcome.end),
        Some(TaskEnd::Completed)
    );
}

/// A task an older server had waiting its turn, which nothing starts anymore, ends as
/// cancelled, and its parent is told it never started, though the user had opened it, which
/// gave its agent a session. Work its parent sent it meanwhile, to go after its own prompt,
/// doesn't start it.
#[tokio::test(flavor = "multi_thread")]
async fn a_task_saved_waiting_its_turn_is_cancelled_and_its_parent_told() {
    let history = tempfile::tempdir().expect("temp dir");
    let Some(command) = remembering_mock(&history) else {
        return;
    };
    let server = start(&command);
    let mut client = connect_with_session(&server).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    let done = task_id(
        &client
            .tool(parent, "delegate_task", json!({"task": "hello"}))
            .await,
    );
    client
        .wait_until(|client| client.task(done).is_some_and(|task| task.delivered))
        .await;
    client_shuts_down(&server, client).await;

    let state_path = server.data_dir.path().join("state.json");
    let mut state: Value =
        serde_json::from_slice(&std::fs::read(&state_path).expect("the state")).expect("JSON");
    let threads = state["threads"].as_array_mut().expect("threads");
    let mut waiting = threads
        .iter()
        .find(|thread| thread["id"] == json!(done.0))
        .cloned()
        .expect("the task");
    let task = ThreadId(done.0 + 1);
    waiting["id"] = json!(task.0);
    waiting["title"] = json!("Later");
    waiting["task"] = json!({
        "parent": parent.0,
        "prompt": "hello",
        "queued": {"model": ["model", "haiku"], "mode": "default"},
    });
    threads.push(waiting);
    std::fs::write(&state_path, serde_json::to_vec(&state).expect("JSON")).expect("the state");
    let sent = json!({"text": "next", "from": {"Thread": parent.0}});
    let work = json!({"threads": [], "follow_ups": [[task.0, [sent]]]});
    std::fs::write(
        server.data_dir.path().join("unfinished-work.json"),
        serde_json::to_vec(&work).expect("JSON"),
    )
    .expect("the unfinished work");

    let server = TestServer::start_with_agent(server.data_dir, server.project_dir, command)
        .expect("the server starts again");
    let mut client = connect_with_session(&server).await;
    client.subscribe_thread(ConnectionId::Thread(parent)).await;
    let notice = task_notice(&mut client, parent, task).await;
    let told = format!("Delegated task {} (Later) [cancelled", task.0);
    assert!(notice.contains(&told), "{notice}");
    assert!(notice.contains("before the task started"), "{notice}");
    client.wait_until_ready(task).await;
    let messages = client.user_messages(task);
    assert!(!messages.contains(&"next".to_string()), "{messages:?}");
}

/// A turn waiting on the user's answer when the server stopped waits for the user after the
/// restart, as do those of the setting switched off.
#[tokio::test(flavor = "multi_thread")]
async fn turns_waiting_on_the_user_or_with_the_setting_off_are_not_continued() {
    let history = tempfile::tempdir().expect("temp dir");
    let Some(command) = remembering_mock(&history) else {
        return;
    };
    let server = start(&command);
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let asking = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(asking);
    client.wait_until_ready(asking).await;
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

    let server = restart(server, client, command.clone()).await;
    let mut client = connect_with_session(&server).await;
    // Its card says so before it's opened, and still does after another restart.
    let is_marked = |client: &TestClient, thread_id| {
        client
            .project_thread(thread_id)
            .is_some_and(|thread| thread.failure == Some(TurnFailure::AgentStopped))
    };
    client.wait_until(|client| is_marked(client, asking)).await;
    let server = restart(server, client, command.clone()).await;
    let mut client = connect_with_session(&server).await;
    client.wait_until_ready(asking).await;
    assert!(continuations(&client, asking).is_empty());
    assert!(is_marked(&client, asking));
    // The conversation says the turn was cut, and nothing in it still runs.
    let assert_cut = |client: &TestClient, thread_id| {
        let thread = client.thread(ConnectionId::Thread(thread_id));
        assert!(thread.entries().iter().all(|entry| {
            !matches!(entry, Entry::ToolCall(tool_call) if tool_call.is_running())
        }));
        let turn = thread.state.finished_turns.last().expect("the cut turn");
        assert_eq!(turn.entries_end, thread.entries().len());
        assert_eq!(
            turn.failure.as_ref().map(|failure| failure.kind),
            Some(TurnFailure::AgentStopped)
        );
    };
    assert_cut(&client, asking);

    // Switched off, a running turn stays cut short.
    client.ok(Request::SetContinueAfterRestarts(false)).await;
    let running = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(running);
    client.wait_until_ready(running).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("running"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| client.thread(connection).is_working())
        .await;
    let server = restart(server, client, command).await;
    let mut client = connect_with_session(&server).await;
    client.wait_until_ready(running).await;
    assert!(continuations(&client, running).is_empty());
    assert!(!client.thread(connection).is_working());
    assert_cut(&client, running);
}

/// A message that still waited for its agent as the server stopped goes itself once the server
/// is back: no agent has it, so there's nothing to continue.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_no_agent_had_goes_after_a_restart() {
    let history = tempfile::tempdir().expect("temp dir");
    let Some(command) = remembering_mock(&history) else {
        return;
    };
    // It never answers the first start.
    let stuck = AgentCommand {
        path: "/bin/sleep".into(),
        args: vec!["600".into()],
        ..command.clone()
    };
    let server = start(&stuck);
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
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
        .wait_until(|client| client.thread(connection).is_working())
        .await;

    let server = restart(server, client, command).await;
    let mut client = connect_with_session(&server).await;
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            agent_text(client.thread(connection)) == "Echo: hello"
                && !client.thread(connection).is_working()
        })
        .await;
    assert_eq!(client.user_messages(thread_id), ["hello"]);
    assert_eq!(client.thread(connection).failed_message(), None);
}

/// The threads the server before saw at work, as it saved them, for threads made here.
fn write_unfinished_work(data_dir: &Path, threads: Vec<UnfinishedWork>) {
    let saved = SavedWork {
        threads,
        follow_ups: Vec::new(),
    };
    std::fs::write(
        data_dir.join("unfinished-work.json"),
        serde_json::to_vec(&saved).expect("encodes"),
    )
    .expect("writes the unfinished work");
}

fn running(thread_id: ThreadId) -> UnfinishedWork {
    UnfinishedWork {
        turn_running: true,
        ..UnfinishedWork::new(thread_id)
    }
}

/// None of these go on by themselves: an archived or snoozed thread, one the user asked to
/// stop, and one whose turn three restarts in five minutes cut short. One cut short twice
/// does, and counts as a third.
#[tokio::test(flavor = "multi_thread")]
async fn guards_keep_threads_from_going_on_by_themselves() {
    let history = tempfile::tempdir().expect("temp dir");
    let Some(command) = remembering_mock(&history) else {
        return;
    };
    let server = start(&command);
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let mut threads = Vec::new();
    for _ in 0..5 {
        let thread_id = client.create_thread_in(project_id).await;
        client.wait_until_ready(thread_id).await;
        client
            .ok(Request::Prompt {
                connection: ConnectionId::Thread(thread_id),
                prompt: PromptPart::text("hello"),
                message_id: None,
            })
            .await;
        threads.push(thread_id);
    }
    let [archived, snoozed, stopped, looping, twice] = threads[..] else {
        unreachable!()
    };
    client
        .wait_until(|client| {
            threads
                .iter()
                .all(|thread_id| !client.thread(ConnectionId::Thread(*thread_id)).is_working())
        })
        .await;
    client.ok(Request::ArchiveThread(archived)).await;
    client
        .ok(Request::SnoozeThread {
            thread_id: snoozed,
            until: SystemTime::now() + Duration::from_secs(3600),
        })
        .await;
    client_shuts_down(&server, client).await;

    let now = SystemTime::now();
    let ago = |seconds| now - Duration::from_secs(seconds);
    write_unfinished_work(
        server.data_dir.path(),
        vec![
            running(archived),
            running(snoozed),
            UnfinishedWork {
                stop_requested: true,
                ..running(stopped)
            },
            UnfinishedWork {
                continued_at: vec![ago(200), ago(100), ago(10)],
                ..running(looping)
            },
            UnfinishedWork {
                // The oldest is out of the window.
                continued_at: vec![ago(400), ago(100), ago(10)],
                ..running(twice)
            },
        ],
    );
    let server = TestServer::start_with_agent(server.data_dir, server.project_dir, command)
        .expect("the server starts again");
    let mut client = connect_with_session(&server).await;
    client.subscribe_thread(ConnectionId::Thread(twice)).await;
    client
        .wait_until(|client| {
            continuations(client, twice).len() == 1
                && !client.thread(ConnectionId::Thread(twice)).is_working()
        })
        .await;
    // Nothing is left to continue once it ended.
    let deadline = Instant::now() + TIMEOUT;
    while !crate::server::restarts::load(server.data_dir.path())
        .expect("reads the file")
        .threads
        .iter()
        // Those cut short for good wait to be opened, to say so.
        .all(|work| work.cut)
    {
        assert!(Instant::now() < deadline, "the file still lists work");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    for thread_id in [archived, snoozed, stopped, looping] {
        client.wait_until_ready(thread_id).await;
        assert!(
            continuations(&client, thread_id).is_empty(),
            "thread {} went on",
            thread_id.0
        );
    }
}

/// While the continuation runs, the file counts it with the continuations before it, so a
/// turn that keeps crashing the server stops after the third.
#[tokio::test(flavor = "multi_thread")]
async fn a_continued_turn_counts_the_continuations_before_it() {
    let history = tempfile::tempdir().expect("temp dir");
    let Some(command) = remembering_mock(&history) else {
        return;
    };
    let server = start(&command);
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread_id).await;
    client_shuts_down(&server, client).await;
    let before = SystemTime::now() - Duration::from_secs(30);
    write_unfinished_work(
        server.data_dir.path(),
        vec![UnfinishedWork {
            continued_at: vec![before],
            ..running(thread_id)
        }],
    );
    let mut command = command;
    // The continuation's turn runs until it's stopped, like one that crashes the server.
    command.env.insert(
        "MOCK_SCRIPTS".into(),
        json!({ CONTINUE_PROMPT: "running" }).to_string(),
    );
    let server = TestServer::start_with_agent(server.data_dir, server.project_dir, command)
        .expect("the server starts again");
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let saved = crate::server::restarts::load(server.data_dir.path()).expect("reads it");
        if let [work] = &saved.threads[..]
            && work.turn_running
            && work.continued_at.len() == 2
        {
            assert_eq!(work.continued_at[0], before);
            break;
        }
        assert!(Instant::now() < deadline, "the turn never ran: {saved:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// A turn that only compacts the context is no work to go on with: `/compact` goes again as it
/// was, and shows once.
#[tokio::test(flavor = "multi_thread")]
async fn a_compaction_cut_short_goes_again() {
    const COMPACT: &str = "/compact keep the API";
    let history = tempfile::tempdir().expect("temp dir");
    let Some(command) = remembering_mock(&history) else {
        return;
    };
    let mut endless = command.clone();
    endless.env.insert(
        "MOCK_SCRIPTS".into(),
        json!({ COMPACT: "running" }).to_string(),
    );
    let server = start(&endless);
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text(COMPACT),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            client
                .thread(connection)
                .entries
                .iter()
                .any(|entry| matches!(entry, Entry::ToolCall(_)))
        })
        .await;

    let server = restart(server, client, command).await;
    let mut client = connect_with_session(&server).await;
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread).contains("Echo:")
        })
        .await;
    let thread = client.thread(connection);
    assert!(agent_text(thread).ends_with(&format!("Echo: {COMPACT}")));
    let messages: Vec<&str> = thread
        .entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::UserMessage(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(messages, [COMPACT]);
}

/// A thread the user's first message happens to name as new ones are goes on in its session.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_titled_as_a_new_one_keeps_its_session() {
    let history = tempfile::tempdir().expect("temp dir");
    let Some(command) = remembering_mock(&history) else {
        return;
    };
    let server = start(&command);
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    prompt_and_wait(&mut client, thread_id, projects::NEW_THREAD_TITLE).await;

    let server = restart(server, client, command).await;
    let mut client = connect_with_session(&server).await;
    client.subscribe_thread(connection).await;
    client.wait_until_ready(thread_id).await;
    assert_eq!(
        client.thread(connection).session_restore(),
        Some(agentz_protocol::thread::SessionRestore::Loaded)
    );
}

/// On ACP v2, a timer the agent waited on that the restart stopped wakes it with t3code's
/// note alone, naming the command, which won't report back on its own.
#[tokio::test(flavor = "multi_thread")]
async fn background_work_the_restart_stopped_is_named() {
    let history = tempfile::tempdir().expect("temp dir");
    let Some(mut command) = remembering_mock(&history) else {
        return;
    };
    command.env.insert("MOCK_ACP_V2".into(), "1".into());
    let server = start(&command);
    let mut client = connect_with_session(&server).await;
    client.ok(Request::SetAcpV2(true)).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("background-task 30"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && !thread.state.background_tasks.is_empty()
        })
        .await;

    let server = restart(server, client, command).await;
    let mut client = connect_with_session(&server).await;
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| continuations(client, thread_id).len() == 1)
        .await;
    let note = &continuations(&client, thread_id)[0];
    assert!(
        note.starts_with(
            "Note: the agentZ server restarted, and this background work was cancelled"
        ),
        "{note}"
    );
    assert!(note.contains("will not report back on its own"), "{note}");
    assert!(note.ends_with("\n- shell: sleep 30"), "{note}");
    assert!(!note.contains(CONTINUE_PROMPT), "{note}");
}

/// The mock with each continuation mapped to `script`.
fn continuing_with(command: &AgentCommand, script: &str) -> AgentCommand {
    let mut command = command.clone();
    command.env.insert(
        "MOCK_SCRIPTS".into(),
        json!({ CONTINUE_PROMPT: script }).to_string(),
    );
    command
}

/// Starts a turn on the thread that the restart cuts short.
async fn start_running(client: &mut TestClient, connection: ConnectionId) {
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("running"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            client.thread(connection).entries.iter().any(
                |entry| matches!(entry, Entry::ToolCall(call) if call.id.0.as_ref() == "running-1"),
            )
        })
        .await;
}

/// The session a restart loads again opens on the agent's own settings, and the continuation
/// is sent as the thread's are put back: its turn runs on them and is named by them, with no
/// divider of a change between it and the turn before.
#[tokio::test(flavor = "multi_thread")]
async fn a_continued_turn_runs_on_the_threads_settings() {
    let history = tempfile::tempdir().expect("temp dir");
    let Some(command) = remembering_mock(&history) else {
        return;
    };
    let server = start(&command);
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    for (config_id, value) in [("model", "opus"), ("effort", "high")] {
        client
            .ok(Request::SetConfigOption {
                connection,
                config_id: acp::SessionConfigId::new(config_id),
                value: acp::SessionConfigOptionValue::value_id(value),
            })
            .await;
        client
            .wait_until(|client| {
                config_value(client.thread(connection), config_id).as_deref() == Some(value)
            })
            .await;
    }
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("settings"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            agent_text(client.thread(connection)).contains("Settings: opus high")
                && !client.thread(connection).is_working()
        })
        .await;
    start_running(&mut client, connection).await;

    // As Claude Agent does, the mock answers a model change late: the continuation is sent
    // while the effort hasn't gone back yet.
    let mut command = continuing_with(&command, "settings");
    command.env.insert("MOCK_SLOW_MODEL".into(), "1".into());
    let server = restart(server, client, command).await;
    let mut client = connect_with_session(&server).await;
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            agent_text(client.thread(connection))
                .matches("Settings: opus high")
                .count()
                == 2
                && !client.thread(connection).is_working()
        })
        .await;
    let view = client.thread(connection);
    let continuation = view
        .entries()
        .iter()
        .rposition(|entry| matches!(entry, Entry::UserMessage(_)))
        .expect("the continuation");
    assert_eq!(
        view.prompt_sender(continuation),
        Some(ThreadCreator::Server)
    );
    assert_eq!(view.model_switch(continuation), None);
    let turn = view
        .state
        .finished_turns
        .last()
        .expect("the continued turn");
    assert_eq!(turn.model.as_deref(), Some("Opus"));
    assert_eq!(turn.effort.as_deref(), Some("High"));
    assert_eq!(config_value(view, "effort").as_deref(), Some("high"));
}

/// A continuation a second restart cut short before the agent answered goes to the agent
/// again, and the thread shows it once.
#[tokio::test(flavor = "multi_thread")]
async fn a_continuation_cut_short_again_shows_once() {
    let history = tempfile::tempdir().expect("temp dir");
    let Some(command) = remembering_mock(&history) else {
        return;
    };
    let server = start(&command);
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    start_running(&mut client, connection).await;

    // The continuation's turn gets no answer, as when the agent can't reach its API.
    let server = restart(server, client, continuing_with(&command, "hang")).await;
    let mut client = connect_with_session(&server).await;
    client.subscribe_thread(connection).await;
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let saved = crate::server::restarts::load(server.data_dir.path()).expect("reads it");
        if saved
            .threads
            .iter()
            .any(|work| work.thread_id == thread_id && work.unanswered_continuation)
        {
            break;
        }
        assert!(Instant::now() < deadline, "never continued: {saved:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    client
        .wait_until(|client| continuations(client, thread_id) == [CONTINUE_PROMPT])
        .await;

    let server = restart(server, client, continuing_with(&command, "settings")).await;
    let mut client = connect_with_session(&server).await;
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            agent_text(client.thread(connection)).contains("Settings:")
                && !client.thread(connection).is_working()
        })
        .await;
    assert_eq!(continuations(&client, thread_id), [CONTINUE_PROMPT]);
    let text = agent_text(client.thread(connection));
    assert_eq!(text.matches("Settings:").count(), 1, "{text}");
}

/// A thread reads as Markdown in Zed's format, from its running agent's thread, and after a
/// restart from its transcript.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_reads_as_markdown_with_its_agent_running_or_not() {
    let Some(command) = mock_agent() else {
        return;
    };
    let server = start(&command);
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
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
    // The mock reads a file as it answers.
    let expected = "## User\n\nhello there\n\n## Assistant\n\nEcho: hello there\n\n\
                    **Tool Call: Read README.md**\nStatus: Completed\n\n";
    let Response::ThreadMarkdown(markdown) = client.ok(Request::ThreadMarkdown(thread_id)).await
    else {
        panic!("expected the thread's Markdown");
    };
    assert_eq!(markdown, expected);

    let server = restart(server, client, command).await;
    let mut client = connect_with_session(&server).await;
    let Response::ThreadMarkdown(markdown) = client.ok(Request::ThreadMarkdown(thread_id)).await
    else {
        panic!("expected the thread's Markdown");
    };
    assert_eq!(markdown, expected);
}
