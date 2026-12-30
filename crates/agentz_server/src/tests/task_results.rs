//! How tasks end and their results reach the parent: completing it, interrupted tasks,
//! and results waiting for the parent's turn.

use super::*;

/// A parent that delegated tasks waits for them: hearing that one ended doesn't complete it
/// while another runs, and it completes once, after hearing of the last. It's busy from the
/// start until then, through the turns their results start.
#[tokio::test(flavor = "multi_thread")]
async fn a_parent_completes_after_its_last_task() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.subscribe_thread(ConnectionId::Thread(parent)).await;
    let is_waiting = move |client: &TestClient| {
        client
            .projects
            .as_ref()
            .is_some_and(|projects| projects.waiting_threads.contains(&parent))
    };
    let completed_at =
        move |client: &TestClient| client.project_thread(parent).and_then(|t| t.completed_at);
    let busy_since = move |client: &TestClient| {
        client.projects.as_ref().and_then(|projects| {
            projects
                .busy_since
                .iter()
                .find(|(thread, _)| *thread == parent)
                .map(|(_, since)| *since)
        })
    };

    let blocked = task_id(
        &client
            .tool(
                parent,
                "agentz_subthread_start",
                json!({"task": "permission"}),
            )
            .await,
    );
    let quick = task_id(
        &client
            .tool(parent, "agentz_subthread_start", json!({"task": "hello"}))
            .await,
    );
    client
        .wait_until(move |client| busy_since(client).is_some())
        .await;
    let since = busy_since(&client);
    client
        .wait_until(move |client| {
            client.task(quick).is_some_and(|task| task.delivered)
                && !client.thread(ConnectionId::Thread(parent)).is_working()
                && client
                    .user_messages(parent)
                    .iter()
                    .any(|message| message.contains(&quick.0.to_string()))
        })
        .await;
    assert!(is_waiting(&client));
    assert_eq!(completed_at(&client), None);
    assert_eq!(busy_since(&client), since);

    let connection = ConnectionId::Thread(blocked);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            !client
                .thread(connection)
                .state
                .permission_requests
                .is_empty()
        })
        .await;
    let tool_call_id = client.thread(connection).state.permission_requests[0]
        .tool_call_id
        .clone();
    client
        .ok(Request::RespondToPermission {
            connection,
            tool_call_id,
            option_id: acp::PermissionOptionId::new("allow"),
        })
        .await;
    client
        .wait_until(move |client| {
            client.task(blocked).is_some_and(|task| task.delivered)
                && !client.thread(ConnectionId::Thread(parent)).is_working()
                && !is_waiting(client)
                && completed_at(client).is_some()
                && busy_since(client).is_none()
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn tasks_running_when_the_server_stops_end_as_interrupted_with_continuing_off() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    // Switched on, the task would go on after the restart (`tests::restarts`).
    client.ok(Request::SetContinueAfterRestarts(false)).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    let child = task_id(
        &client
            .tool(parent, "agentz_subthread_start", json!({"task": "slow"}))
            .await,
    );
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);

    let Some(server) = TestServer::start_with(server.data_dir, server.project_dir) else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let outcome = client
        .task(child)
        .and_then(|task| task.outcome.clone())
        .expect("the task ended");
    assert_eq!(outcome.end, projects::TaskEnd::Interrupted);
    // The parent is told once the server is back.
    client.subscribe_thread(ConnectionId::Thread(parent)).await;
    client
        .wait_until(|client| {
            client
                .user_messages(parent)
                .iter()
                .any(|message| message.starts_with("Delegated task"))
        })
        .await;
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": child.0}),
        )
        .await;
    assert_eq!(status["status"], json!("interrupted"));
}

/// A server with a parent thread in a "permission" turn, which waits for its answer: its agent
/// (on ACP v1) takes messages only between turns.
async fn parent_in_a_waiting_turn(
    command: AgentCommand,
) -> Option<(TestServer, TestClient, ThreadId)> {
    let server = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    )?;
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;
    client.start_waiting_turn(parent).await;
    Some((server, client, parent))
}

/// Delegates `task` and waits for it to end, and for its notice to reach the parent's thread,
/// where it waits for the turn to end on an agent that doesn't take messages into one.
async fn delegate_and_end(client: &mut TestClient, parent: ThreadId, task: &str) -> ThreadId {
    let delegated = client
        .tool(
            parent,
            "agentz_subthread_start",
            json!({"task": task, "title": "Helper"}),
        )
        .await;
    let helper = task_id(&delegated);
    client
        .wait_until(|client| {
            client
                .task(helper)
                .is_some_and(|task| task.outcome.is_some())
        })
        .await;
    // Nothing shows it: the notice goes once the task's changes are read, then waits.
    client.settle(Duration::from_millis(500)).await;
    helper
}

impl TestClient {
    /// Gives the server `time` to do what it shouldn't, and takes in what it sent meanwhile: a
    /// sleep alone reads nothing, so a check after one looks at the copy from before it.
    pub(super) async fn settle(&mut self, time: Duration) {
        tokio::time::sleep(time).await;
        self.ok(Request::Ping).await;
    }
}

/// A task that ends while its parent's turn runs is told to the parent in that turn when its
/// agent takes messages into one (ACP v2 here), so it goes on with the result. The notice is
/// marked as one, as when it starts a turn.
#[tokio::test(flavor = "multi_thread")]
async fn a_tasks_result_steers_its_parents_running_turn() {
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
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(parent);
    client.wait_until_ready(parent).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("background"),
            message_id: None,
        })
        .await;
    // The prompt's answer ends, then the mock works on in the background for seconds.
    client
        .wait_until(|client| {
            agent_text(client.thread(connection)).contains("Working in the background")
                && !client.thread(connection).is_working()
        })
        .await;
    client
        .wait_until(|client| client.thread(connection).is_working())
        .await;
    assert!(client.thread(connection).state.supports_steering);

    let delegated = client
        .tool(
            parent,
            "agentz_subthread_start",
            json!({"task": "hello", "title": "Helper"}),
        )
        .await;
    let helper = task_id(&delegated);
    let notice = task_notice(&mut client, parent, helper).await;
    client
        .wait_until(|client| client.task(helper).is_some_and(|task| task.delivered))
        .await;

    let view = client.thread(connection);
    let notice_index = view
        .entries()
        .iter()
        .position(|entry| matches!(entry, Entry::UserMessage(text) if *text == notice))
        .expect("the notice's entry");
    assert!(view.is_task_notice(notice_index));
    assert_eq!(view.announced_tasks(notice_index), [helper]);
    assert!(
        view.steered_messages().contains(&notice_index),
        "the notice went into the running turn"
    );
}

/// A task's result sent into a turn isn't the user's message: it never shows in the parent's
/// queue as steering. It reaches the agent as a steer does, while the parent's command goes on
/// in the background.
#[tokio::test(flavor = "multi_thread")]
async fn a_tasks_result_stays_out_of_the_queue_and_reaches_a_running_command() {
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
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(parent);
    client.wait_until_ready(parent).await;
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

    let delegated = client
        .tool(
            parent,
            "agentz_subthread_start",
            json!({"task": "hello", "title": "Helper"}),
        )
        .await;
    let helper = task_id(&delegated);
    let notice = task_notice(&mut client, parent, helper).await;
    client
        .wait_until(|client| client.task(helper).is_some_and(|task| task.delivered))
        .await;
    assert_eq!(client.user_messages(parent), ["running", notice.as_str()]);
    let view = client.thread(connection);
    assert!(view.state.steering_messages.is_empty());
    assert!(view.state.queued_messages.is_empty());
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    assert_eq!(
        client.thread(connection).state.background_tasks.len(),
        1,
        "the parent's command goes on"
    );
}

/// A task that ends while its parent's turn runs waits for the turn to end when the agent
/// doesn't take messages into one.
#[tokio::test(flavor = "multi_thread")]
async fn a_tasks_result_waits_for_a_turn_its_agent_cant_steer() {
    let Some(command) = mock_agent() else {
        return;
    };
    let Some((_server, mut client, parent)) = parent_in_a_waiting_turn(command).await else {
        return;
    };
    let connection = ConnectionId::Thread(parent);
    let helper = delegate_and_end(&mut client, parent, "hello").await;
    assert_eq!(client.user_messages(parent), ["permission"]);
    assert!(!client.task(helper).is_some_and(|task| task.delivered));

    client.answer_permission(parent).await;
    let notice = task_notice(&mut client, parent, helper).await;
    client
        .wait_until(|client| client.task(helper).is_some_and(|task| task.delivered))
        .await;
    let view = client.thread(connection);
    let notice_index = view
        .entries()
        .iter()
        .position(|entry| matches!(entry, Entry::UserMessage(text) if *text == notice))
        .expect("the notice's entry");
    assert!(view.is_task_notice(notice_index));
    assert!(
        !view.steered_messages().contains(&notice_index),
        "the notice started a turn of its own"
    );
}

/// A task's result that its parent's agent didn't take into its turn waits for the turn to
/// end, and isn't counted as told until the agent has it: a server that stops meanwhile tells
/// the parent once it's back.
#[tokio::test(flavor = "multi_thread")]
async fn a_tasks_result_waiting_for_its_parents_turn_is_told_after_a_restart() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let history_dir = tempfile::tempdir().expect("temp dir");
    command.args.push(
        history_dir
            .path()
            .join("history.json")
            .to_string_lossy()
            .into_owned(),
    );
    let Some((server, mut client, parent)) = parent_in_a_waiting_turn(command.clone()).await else {
        return;
    };
    let helper = delegate_and_end(&mut client, parent, "hello").await;
    assert!(
        !client.task(helper).is_some_and(|task| task.delivered),
        "the result waits for the turn to end"
    );
    assert_eq!(client.user_messages(parent), ["permission"]);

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
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    client.subscribe_thread(ConnectionId::Thread(parent)).await;
    let notice = task_notice(&mut client, parent, helper).await;
    assert!(notice.ends_with("Echo: hello"), "{notice}");
    client
        .wait_until(|client| client.task(helper).is_some_and(|task| task.delivered))
        .await;
}

/// A result the parent reads with agentz_subthread_status while it waits for the turn to end isn't told
/// again: that would cost the parent a turn for what it knows.
#[tokio::test(flavor = "multi_thread")]
async fn a_result_read_while_it_waits_for_the_turn_is_not_told_again() {
    let Some(command) = mock_agent() else {
        return;
    };
    let Some((_server, mut client, parent)) = parent_in_a_waiting_turn(command).await else {
        return;
    };
    let connection = ConnectionId::Thread(parent);
    let helper = delegate_and_end(&mut client, parent, "hello").await;
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": helper.0}),
        )
        .await;
    assert_eq!(status["summary"], json!("Echo: hello"));

    client.answer_permission(parent).await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    client.settle(Duration::from_millis(300)).await;
    assert!(!client.thread(connection).is_working());
    assert_eq!(client.user_messages(parent), ["permission"]);
    assert!(client.task(helper).is_some_and(|task| task.delivered));
}

/// More work for a task whose result waits for its parent's turn to end replaces that result:
/// the parent is told only of the new end.
#[tokio::test(flavor = "multi_thread")]
async fn more_work_for_a_task_replaces_its_result_waiting_for_the_turn() {
    let Some(command) = mock_agent() else {
        return;
    };
    let Some((_server, mut client, parent)) = parent_in_a_waiting_turn(command).await else {
        return;
    };
    let connection = ConnectionId::Thread(parent);
    let helper = delegate_and_end(&mut client, parent, "hello").await;
    client
        .tool(
            parent,
            "agentz_subthread_send",
            json!({"threadId": helper.0, "message": "again"}),
        )
        .await;
    client
        .wait_until(|client| {
            client.task(helper).is_some_and(|task| {
                task.outcome
                    .as_ref()
                    .is_some_and(|outcome| outcome.summary.as_deref() == Some("Echo: again"))
            })
        })
        .await;

    client.answer_permission(parent).await;
    let notice = task_notice(&mut client, parent, helper).await;
    assert!(notice.ends_with("Echo: again"), "{notice}");
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    assert_eq!(
        client.user_messages(parent),
        ["permission", notice.as_str()]
    );
    assert!(client.task(helper).is_some_and(|task| task.delivered));
}
