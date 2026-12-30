//! Messages sent while a turn runs: queued until it ends, or steering it, for threads
//! and subthreads alike.

use super::*;

/// Zed's queue, kept by the server: what's queued while the agent works waits there for the
/// app to come back, and for the server to come back, and goes once the turn ends.
#[tokio::test(flavor = "multi_thread")]
async fn queued_messages_outlive_the_app_and_the_server() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    // The new server's agent loads the session.
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history = history_dir.path().join("history.json");
    command.args.push(history.to_string_lossy().into_owned());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread_id).await;
    client.start_waiting_turn(thread_id).await;
    client.queue(thread_id, "first").await;
    client.queue(thread_id, "second").await;
    client
        .wait_until(|client| client.queued_texts(thread_id) == ["first", "second"])
        .await;
    drop(client);

    // The app comes back to the same queue.
    let mut client = server.connect().await;
    client
        .subscribe_thread(ConnectionId::Thread(thread_id))
        .await;
    assert_eq!(client.queued_texts(thread_id), ["first", "second"]);
    let first = client
        .thread(ConnectionId::Thread(thread_id))
        .state
        .queued_messages[0]
        .id;
    client
        .ok(Request::RemoveQueuedMessage {
            connection: ConnectionId::Thread(thread_id),
            id: first,
        })
        .await;
    client
        .wait_until(|client| client.queued_texts(thread_id) == ["second"])
        .await;
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);

    // So does a new server, which sends it once the thread's agent is back.
    let Some(server) = TestServer::start_with_agent(server.data_dir, server.project_dir, command)
    else {
        return;
    };
    let mut client = server.connect().await;
    client
        .subscribe_thread(ConnectionId::Thread(thread_id))
        .await;
    client
        .wait_until(|client| {
            client.queued_texts(thread_id).is_empty()
                && agent_text(client.thread(ConnectionId::Thread(thread_id)))
                    .contains("Echo: second")
        })
        .await;
}

/// Editing a queued message replaces its text in place: its id and order are the queue's.
#[tokio::test(flavor = "multi_thread")]
async fn updating_a_queued_message_keeps_its_place() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client.start_waiting_turn(thread_id).await;
    client.queue(thread_id, "first").await;
    client.queue(thread_id, "second").await;
    client
        .wait_until(|client| client.queued_texts(thread_id) == ["first", "second"])
        .await;
    let first = client.thread(connection).state.queued_messages[0].id;

    client
        .ok(Request::UpdateQueuedMessage {
            connection,
            id: first,
            prompt: PromptPart::text("first, edited"),
        })
        .await;
    client
        .wait_until(|client| client.queued_texts(thread_id) == ["first, edited", "second"])
        .await;
    assert_eq!(client.thread(connection).state.queued_messages[0].id, first);
    client
        .request(Request::UpdateQueuedMessage {
            connection,
            id: first + 100,
            prompt: PromptPart::text("gone"),
        })
        .await
        .expect_err("an unknown queued message");
}

/// Steering a queued message, for an agent that can't take one into its turn: it goes first
/// and the turn stops once its current step is done, here at once because the step waits for
/// permission.
#[tokio::test(flavor = "multi_thread")]
async fn steering_a_queued_message_ends_the_turn_for_it() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client.start_waiting_turn(thread_id).await;
    client.queue(thread_id, "later").await;
    client.queue(thread_id, "now").await;
    client
        .wait_until(|client| client.queued_texts(thread_id).len() == 2)
        .await;
    let now = client.thread(connection).state.queued_messages[1].id;
    client
        .ok(Request::SteerQueuedMessage {
            connection,
            id: now,
        })
        .await;
    client
        .wait_until(|client| {
            client.user_messages(thread_id) == ["permission", "now", "later"]
                && !client.thread(connection).is_working()
        })
        .await;
    assert!(client.queued_texts(thread_id).is_empty());
    assert!(!client.thread(connection).state.steering_queued);
}

/// While that step's tool call still runs, steering waits for the step rather than cutting
/// through it. Once the turn is stopped, the steering message goes first.
#[tokio::test(flavor = "multi_thread")]
async fn steering_waits_for_a_running_tool_calls_step() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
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
    client.queue(thread_id, "now").await;
    client
        .wait_until(|client| client.queued_texts(thread_id) == ["now"])
        .await;
    let id = client.thread(connection).state.queued_messages[0].id;
    client
        .ok(Request::SteerQueuedMessage { connection, id })
        .await;

    client.settle(Duration::from_millis(300)).await;
    let thread = client.thread(connection);
    assert!(thread.is_working());
    assert!(thread.state.steering_queued);
    assert_eq!(client.queued_texts(thread_id), ["now"]);
    assert_eq!(client.user_messages(thread_id), ["running"]);

    client.ok(Request::Cancel(connection)).await;
    client
        .wait_until(|client| {
            client.user_messages(thread_id) == ["running", "now"]
                && !client.thread(connection).is_working()
        })
        .await;
    assert!(!client.thread(connection).state.steering_queued);
}

/// Send Now moves its message to the front and stops the turn at once, even while a tool
/// call runs.
#[tokio::test(flavor = "multi_thread")]
async fn send_now_cancels_the_turn_and_sends_first() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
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
    client.queue(thread_id, "later").await;
    client.queue(thread_id, "now").await;
    client
        .wait_until(|client| client.queued_texts(thread_id).len() == 2)
        .await;
    let now = client.thread(connection).state.queued_messages[1].id;
    client
        .ok(Request::SendQueuedMessageNow {
            connection,
            id: now,
        })
        .await;
    client
        .wait_until(|client| {
            client.user_messages(thread_id) == ["running", "now", "later"]
                && !client.thread(connection).is_working()
        })
        .await;
    assert!(client.queued_texts(thread_id).is_empty());
    assert!(!client.thread(connection).state.steering_queued);
}

/// A steered message the agent doesn't take in yet shows as steering, out of the queue, until
/// it shows in the thread: on ACP v2 it's a prompt the agent takes in once the turn ends, as
/// the mock does, as Claude Agent does.
#[tokio::test(flavor = "multi_thread")]
async fn a_steered_message_shows_as_steering_until_it_goes() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_ACP_V2".into(), "1".into());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SetAcpV2(true)).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client.start_waiting_turn(thread_id).await;
    client.queue(thread_id, "later").await;
    client
        .wait_until(|client| client.queued_texts(thread_id).len() == 1)
        .await;
    let id = client.thread(connection).state.queued_messages[0].id;
    client
        .ok(Request::SteerQueuedMessage { connection, id })
        .await;
    // Out of the queue at once, and shown as steering in the same change.
    let state = &client.thread(connection).state;
    assert!(state.queued_messages.is_empty());
    assert_eq!(
        state.steering_messages,
        [QueuedMessage {
            id,
            prompt: PromptPart::text("later"),
            message_id: None,
        }]
    );
    let shown_until = tokio::time::timeout(
        Duration::from_millis(300),
        client.wait_until(|client| client.thread(connection).state.steering_messages.is_empty()),
    )
    .await;
    assert!(shown_until.is_err(), "it shows until the turn ends");
    assert_eq!(client.user_messages(thread_id), ["permission"]);

    client.answer_permission(thread_id).await;
    client
        .wait_until(|client| {
            client.user_messages(thread_id) == ["permission", "later"]
                && !client.thread(connection).is_working()
        })
        .await;
    assert!(client.thread(connection).state.steering_messages.is_empty());
}

/// Claude Agent takes a steered message in at once while a command runs, the command going
/// on in the background (agentZ's proxy in front of its Claude Code asks for that; the mock
/// does it by itself), so Steer doesn't wait for the command.
#[tokio::test(flavor = "multi_thread")]
async fn steer_reaches_a_v2_agent_while_its_command_runs() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_ACP_V2".into(), "1".into());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SetAcpV2(true)).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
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
            client.thread(connection).entries().iter().any(|entry| {
                matches!(entry, Entry::ToolCall(tool_call)
                    if tool_call.status == acp::ToolCallStatus::InProgress)
            })
        })
        .await;
    client.queue(thread_id, "later").await;
    client
        .wait_until(|client| client.queued_texts(thread_id).len() == 1)
        .await;
    let id = client.thread(connection).state.queued_messages[0].id;
    client
        .ok(Request::SteerQueuedMessage { connection, id })
        .await;
    tokio::time::timeout(
        Duration::from_secs(5),
        client.wait_until(|client| client.user_messages(thread_id) == ["running", "later"]),
    )
    .await
    .expect("the steer reached the agent while its command ran");
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    let state = &client.thread(connection).state;
    assert!(state.steering_messages.is_empty());
    assert_eq!(state.background_tasks.len(), 1, "the command goes on");
}

/// `agentz_subthread_send` steers a running subthread directly when its agent takes messages mid-turn,
/// keeping the parent thread as the message's sender.
#[tokio::test(flavor = "multi_thread")]
async fn task_send_steers_a_running_subthread_when_its_agent_supports_steering() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_ACP_V2".into(), "1".into());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SetAcpV2(true)).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;

    let delegated = client
        .tool(
            parent,
            "agentz_subthread_start",
            json!({"task": "permission"}),
        )
        .await;
    let child = ThreadId(delegated["threadId"].as_u64().expect("threadId"));
    let connection = ConnectionId::Thread(child);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            thread.state.supports_steering && !thread.state.permission_requests.is_empty()
        })
        .await;

    let sent = client
        .tool(
            parent,
            "agentz_subthread_send",
            json!({"threadId": child.0, "message": "use queue"}),
        )
        .await;
    assert_eq!(sent["delivery"], json!("steered"), "{sent}");
    // The parent's message isn't the user's: it isn't in the child's queue, and it waits for
    // the agent's step without stopping it.
    client.settle(Duration::from_millis(300)).await;
    let state = &client.thread(connection).state;
    assert!(state.steering_messages.is_empty());
    assert!(state.queued_messages.is_empty());
    assert!(!state.permission_requests.is_empty());
    assert_eq!(client.user_messages(child), ["permission"]);

    client.answer_permission(child).await;
    client
        .wait_until(|client| {
            client.user_messages(child) == ["permission", "use queue"]
                && !client.thread(connection).is_working()
        })
        .await;
    let thread = client.thread(connection);
    assert!(thread.state.steering_messages.is_empty());
    let steered_index = thread
        .entries
        .iter()
        .position(|entry| matches!(entry, Entry::UserMessage(text) if text == "use queue"))
        .expect("steered message in child thread");
    assert!(
        thread
            .state
            .prompts_from_agents
            .contains(&(steered_index, ThreadCreator::Thread(parent))),
        "steered message keeps parent attribution: {:?}",
        thread.state.prompts_from_agents
    );
}

/// `agentz_thread_send` steers a running thread in `auto` mode when its agent supports steering
/// (here Antigravity's v1 prompt steering), while `queue` mode still waits for the turn to end.
#[tokio::test(flavor = "multi_thread")]
async fn thread_send_steers_in_auto_mode_and_queues_in_queue_mode() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command
        .env
        .insert("MOCK_ANTIGRAVITY".into(), "1.5.25".into());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let sender = client.create_thread_in(project_id).await;
    let target = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(target);
    client.wait_until_ready(sender).await;
    client.wait_until_ready(target).await;
    assert!(client.thread(connection).state.supports_steering);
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

    let steered = client
        .tool(
            sender,
            "agentz_thread_send",
            json!({"threadId": target.0, "message": "permission", "mode": "auto"}),
        )
        .await;
    assert_eq!(steered["delivery"], json!("steered"), "{steered}");
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.state.permission_requests.is_empty()
                && client.user_messages(target) == ["running", "permission"]
        })
        .await;

    let queued = client
        .tool(
            sender,
            "agentz_thread_send",
            json!({"threadId": target.0, "message": "wait after", "mode": "queue"}),
        )
        .await;
    assert_eq!(queued["delivery"], json!("queued"), "{queued}");

    client.answer_permission(target).await;
    client
        .wait_until(|client| {
            client.user_messages(target) == ["running", "permission", "wait after"]
                && !client.thread(connection).is_working()
        })
        .await;
    let thread = client.thread(connection);
    assert!(thread.state.steering_messages.is_empty());
    for text in ["permission", "wait after"] {
        let index = thread
            .entries
            .iter()
            .position(|entry| matches!(entry, Entry::UserMessage(body) if body == text))
            .expect("message in target thread");
        assert!(
            thread
                .state
                .prompts_from_agents
                .contains(&(index, ThreadCreator::Thread(sender))),
            "{text} keeps sender attribution: {:?}",
            thread.state.prompts_from_agents
        );
    }
}

/// Agents' messages steer a running turn past the user's queued message, but not once it has
/// waited five minutes (t3code's #58381): each steer kept the turn going, so a steady stream
/// of them kept the queued message waiting forever. They queue behind it then.
#[tokio::test(flavor = "multi_thread")]
async fn agents_stop_steering_past_a_message_queued_too_long() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command
        .env
        .insert("MOCK_ANTIGRAVITY".into(), "1.5.25".into());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let sender = client.create_thread_in(project_id).await;
    let target = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(target);
    client.wait_until_ready(sender).await;
    client.wait_until_ready(target).await;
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
    client.queue(target, "queued").await;

    let steered = client
        .tool(
            sender,
            "agentz_thread_send",
            json!({"threadId": target.0, "message": "permission", "mode": "auto"}),
        )
        .await;
    assert_eq!(steered["delivery"], json!("steered"), "{steered}");
    client
        .wait_until(|client| {
            !client
                .thread(connection)
                .state
                .permission_requests
                .is_empty()
        })
        .await;

    let (done, backdated) = futures::channel::oneshot::channel();
    server
        .handle
        .inputs
        .unbounded_send(crate::server::Input::Run(Box::new(move |server| {
            server.queued_ago(target, Duration::from_secs(6 * 60));
            done.send(()).expect("the test waits");
        })))
        .expect("the actor's inbox");
    backdated.await.expect("backdated");
    let late = client
        .tool(
            sender,
            "agentz_thread_send",
            json!({"threadId": target.0, "message": "late ping", "mode": "auto"}),
        )
        .await;
    assert_eq!(late["delivery"], json!("queued"), "{late}");

    client.answer_permission(target).await;
    client
        .wait_until(|client| {
            client.user_messages(target) == ["running", "permission", "queued", "late ping"]
                && !client.thread(connection).is_working()
        })
        .await;
}

/// A command of the mock's whose agent exits in the middle of its first `crash` turn, and loads
/// its session when it starts again.
#[cfg(unix)]
fn crashing_mock(dir: &tempfile::TempDir) -> Option<AgentCommand> {
    let path = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
    let mut command = mock_agent()?;
    command.args.push(path("history.json"));
    command
        .env
        .insert("MOCK_CRASH_FILE".into(), path("crashed"));
    Some(command)
}

/// Ends the thread's agent as a crash does.
#[cfg(unix)]
async fn kill_agent(server: &TestServer, thread_id: ThreadId) {
    let pid = server
        .handle
        .on_server(move |server| server.agent_pid(thread_id))
        .await
        .expect("the agent runs");
    // SAFETY: only sends a signal to the mock agent.
    assert_eq!(unsafe { libc::kill(pid as i32, libc::SIGKILL) }, 0);
}

/// A message steered into a turn whose agent stops before it takes it in goes back to the
/// queue. The next message starts the agent again, and both go, once each and in order. A
/// server that stops while the agent still has one to take in finds it queued, too.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_steered_message_comes_back_when_its_agent_stops() {
    let history = tempfile::tempdir().expect("temp dir");
    let Some(mut command) = crashing_mock(&history) else {
        return;
    };
    command.env.insert("MOCK_ACP_V2".into(), "1".into());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SetAcpV2(true)).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    let steer = async |client: &mut TestClient, text: &str| {
        client.start_waiting_turn(thread_id).await;
        client.queue(thread_id, text).await;
        client
            .wait_until(|client| client.queued_texts(thread_id) == [text])
            .await;
        let id = client.thread(connection).state.queued_messages[0].id;
        client
            .ok(Request::SteerQueuedMessage { connection, id })
            .await;
        client
            .wait_until(|client| {
                client.queued_texts(thread_id).is_empty()
                    && client.thread(connection).state.steering_messages.len() == 1
            })
            .await;
    };
    steer(&mut client, "use tabs").await;
    kill_agent(&server, thread_id).await;
    client
        .wait_until(|client| {
            client.queued_texts(thread_id) == ["use tabs"]
                && client.thread(connection).state.steering_messages.is_empty()
        })
        .await;
    assert_eq!(client.user_messages(thread_id), ["permission"]);

    client.queue(thread_id, "are you there").await;
    client
        .wait_until(|client| {
            client.user_messages(thread_id) == ["permission", "use tabs", "are you there"]
                && !client.thread(connection).is_working()
        })
        .await;
    let text = agent_text(client.thread(connection));
    assert_eq!(text.matches("Echo: use tabs").count(), 1, "{text}");
    assert!(text.ends_with("Echo: are you there"), "{text}");

    steer(&mut client, "and spaces").await;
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
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            client
                .user_messages(thread_id)
                .ends_with(&["and spaces".to_string()])
                && !client.thread(connection).is_working()
        })
        .await;
}

/// A queued message that can't be sent when its turn comes stays in the queue, which says why
/// and takes an edit of it, and goes once it can. It wakes a thread the message left snoozed.
/// One that mentions a thread deleted meanwhile goes with a note in its place.
#[tokio::test(flavor = "multi_thread")]
async fn a_queued_message_that_cant_be_sent_stays_queued() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let folder = server.project_dir.path().join("elsewhere");
    std::fs::create_dir(&folder).expect("a folder");
    let thread_id = client.create_thread_in(project_id).await;
    let mentioned = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    // Sent Now, or as another message joins it.
    for sends_now in [true, false] {
        let before = client.user_messages(thread_id);
        if !sends_now {
            client
                .ok(Request::SnoozeThread {
                    thread_id,
                    until: projects::indefinitely(),
                })
                .await;
            client.ok(Request::KeepSnoozed(thread_id)).await;
        }
        client.start_waiting_turn(thread_id).await;
        let mut prompt = vec![PromptPart::Text("like ".into())];
        if sends_now {
            prompt.push(PromptPart::Thread(mentioned));
        }
        client
            .ok(Request::QueueMessage {
                connection,
                prompt,
                message_id: None,
            })
            .await;
        client
            .wait_until(|client| client.queued_texts(thread_id).len() == 1)
            .await;
        if sends_now {
            client.ok(Request::DeleteThread(mentioned)).await;
        }

        // The folder it works in is gone as the turn ends.
        let gone = folder.clone();
        server
            .handle
            .on_server(move |server| {
                server.work_in(thread_id, gone.clone());
                std::fs::remove_dir(&gone).expect("removed");
            })
            .await;
        client.answer_permission(thread_id).await;
        client
            .wait_until(|client| !client.thread(connection).is_working())
            .await;
        server
            .handle
            .on_server(move |server| assert!(server.has_refused_message(thread_id)))
            .await;
        client
            .wait_until(|client| {
                client
                    .project_thread(thread_id)
                    .is_some_and(|thread| thread.snoozed_until.is_none())
            })
            .await;
        assert_eq!(client.queued_texts(thread_id), ["like "]);
        assert_eq!(client.user_messages(thread_id).len(), before.len() + 1);
        let message = client.thread(connection).state.queued_messages[0].clone();
        let refusal = Some(QueueRefusal {
            message: message.id,
            reason: "Its folder is gone".into(),
        });
        assert_eq!(client.thread(connection).state.queue_refusal, refusal);
        let mut prompt = message.prompt;
        prompt[0] = PromptPart::Text("as in ".into());
        client
            .ok(Request::UpdateQueuedMessage {
                connection,
                id: message.id,
                prompt,
            })
            .await;
        client
            .wait_until(|client| {
                client.queued_texts(thread_id) == ["as in "]
                    && client.thread(connection).state.queue_refusal == refusal
            })
            .await;

        std::fs::create_dir(&folder).expect("it's back");
        if sends_now {
            let id = message.id;
            client
                .ok(Request::SendQueuedMessageNow { connection, id })
                .await;
        } else {
            client.queue(thread_id, "and more").await;
        }
        client
            .wait_until(|client| {
                client.user_messages(thread_id).len() >= before.len() + 2
                    && client.queued_texts(thread_id).is_empty()
                    && client.thread(connection).state.queue_refusal.is_none()
                    && !client.thread(connection).is_working()
            })
            .await;
    }
    assert!(
        client.user_messages(thread_id)[1].starts_with("as in [@Deleted thread]("),
        "{:?}",
        client.user_messages(thread_id)
    );
}
