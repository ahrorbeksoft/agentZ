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

/// Steering, for an agent that can't take a message into its turn: the message goes first and
/// the turn ends at the next step, here at once, as its only step waits for an answer.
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

/// `task_send` steers a running subthread directly when its agent takes messages mid-turn,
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
        .tool(parent, "delegate_task", json!({"task": "permission"}))
        .await;
    let child = ThreadId(delegated["taskId"].as_u64().expect("taskId"));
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
            "task_send",
            json!({"taskId": child.0, "message": "use queue"}),
        )
        .await;
    assert_eq!(sent["delivery"], json!("steered"), "{sent}");
    client
        .wait_until(|client| {
            client
                .thread(connection)
                .state
                .steering_messages
                .iter()
                .any(|message| message.prompt == PromptPart::text("use queue"))
        })
        .await;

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
