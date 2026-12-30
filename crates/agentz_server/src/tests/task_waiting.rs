//! Tasks whose agent goes on past its turn: waiting on background work it goes on with (ACP
//! v2), sending its result with no prompt once the work ended (v1), or leaving a tool call
//! running. The parent is told the task ended only once that's over, or told again.

use super::*;

/// A project with a ready thread to delegate from, the mock agent on ACP v2 with `v2`.
async fn delegating_parent(v2: bool) -> Option<(TestServer, TestClient, ThreadId)> {
    let mut command = mock_agent()?;
    if v2 {
        command.env.insert("MOCK_ACP_V2".into(), "1".into());
    }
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
    if v2 {
        client.ok(Request::SetAcpV2(true)).await;
    }
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;
    Some((server, client, parent))
}

fn notices(client: &TestClient, parent: ThreadId, task: ThreadId) -> Vec<String> {
    let label = format!("Delegated task {} (", task.0);
    client
        .user_messages(parent)
        .into_iter()
        .filter(|message| message.contains(&label))
        .collect()
}

/// On v2 a task whose agent waits on a timer it set isn't ended when its turn does: it runs
/// until the agent went on with the result and is idle, and its parent hears once, with
/// that result.
#[tokio::test(flavor = "multi_thread")]
async fn a_task_waiting_on_background_work_ends_once_its_agent_goes_on() {
    let Some((_server, mut client, parent)) = delegating_parent(true).await else {
        return;
    };
    let task = task_id(
        &client
            .tool(
                parent,
                "agentz_subthread_start",
                json!({"task": "background-task 2"}),
            )
            .await,
    );
    let connection = ConnectionId::Thread(task);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && !thread.state.background_tasks.is_empty()
        })
        .await;
    assert!(client.task(task).is_some_and(|task| task.outcome.is_none()));
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": task.0}),
        )
        .await;
    assert_eq!(status["status"], json!("running"), "{status}");
    assert_eq!(status["workState"], json!("working"), "{status}");
    assert_eq!(status["threadStatus"], json!("running"), "{status}");

    client
        .wait_until(move |client| {
            client
                .task(task)
                .is_some_and(|task| task.outcome.is_some() && task.delivered)
        })
        .await;
    let outcome = client
        .task(task)
        .and_then(|task| task.outcome.clone())
        .expect("the task ended");
    assert_eq!(outcome.end, projects::TaskEnd::Completed);
    assert!(
        outcome
            .summary
            .as_deref()
            .is_some_and(|summary| summary.contains("finished")),
        "{outcome:?}"
    );
    client
        .wait_until(move |client| {
            !notices(client, parent, task).is_empty()
                && !client.thread(ConnectionId::Thread(parent)).is_working()
        })
        .await;
    let told = notices(&client, parent, task);
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("finished"), "{told:?}");
}

/// On v1 nothing says the agent goes on once its background command ends, so its task ends
/// with its turn; once the agent sends its result with no prompt, the task runs again and its
/// parent hears that result too.
#[tokio::test(flavor = "multi_thread")]
async fn a_task_whose_agent_goes_on_by_itself_on_v1_is_told_again() {
    let Some((_server, mut client, parent)) = delegating_parent(false).await else {
        return;
    };
    let task = task_id(
        &client
            .tool(
                parent,
                "agentz_subthread_start",
                json!({"task": "background-task 3"}),
            )
            .await,
    );
    // Told first of the turn's end.
    let first = task_notice(&mut client, parent, task).await;
    assert!(first.contains("Started in the background."), "{first}");
    assert!(!first.contains("finished"), "{first}");

    client
        .wait_until(move |client| {
            notices(client, parent, task)
                .iter()
                .any(|notice| notice.contains("finished"))
        })
        .await;
    let outcome = client
        .task(task)
        .and_then(|task| task.outcome.clone())
        .expect("the task ended again");
    assert_eq!(outcome.end, projects::TaskEnd::Completed);
    assert!(
        outcome
            .summary
            .as_deref()
            .is_some_and(|summary| summary.contains("finished")),
        "{outcome:?}"
    );
}

/// A command the agent starts with no prompt after its turn (OpenCode's late shell) holds
/// the task's end while it runs, and the task ends once its result's cost says it's done.
#[tokio::test(flavor = "multi_thread")]
async fn a_task_whose_agent_works_on_after_its_turn_ends_with_that_work() {
    let Some((_server, mut client, parent)) = delegating_parent(false).await else {
        return;
    };
    let task = task_id(
        &client
            .tool(
                parent,
                "agentz_subthread_start",
                json!({"task": "late-shell"}),
            )
            .await,
    );
    let connection = ConnectionId::Thread(task);
    client.subscribe_thread(connection).await;
    let late_shell = move |client: &TestClient, running: bool| {
        client.thread(connection).entries().iter().any(|entry| {
            matches!(entry, Entry::ToolCall(call)
                if call.id.0.as_ref() == "late-shell" && call.is_running() == running)
        })
    };
    client
        .wait_until(move |client| {
            late_shell(client, true) && client.task(task).is_some_and(|task| task.outcome.is_none())
        })
        .await;
    client
        .wait_until(move |client| {
            late_shell(client, false)
                && client
                    .task(task)
                    .is_some_and(|task| task.outcome.is_some() && task.delivered)
        })
        .await;
    assert!(!notices(&client, parent, task).is_empty());
}

/// A turn that ended with a tool call still running holds its task's end: the agent may go
/// on with the call's result.
#[tokio::test(flavor = "multi_thread")]
async fn a_task_whose_turn_left_a_tool_call_running_keeps_running() {
    let Some((_server, mut client, parent)) = delegating_parent(false).await else {
        return;
    };
    let call = json!({"title": "Run the tests", "kind": "execute", "status": "in_progress"});
    let task = task_id(
        &client
            .tool(
                parent,
                "agentz_subthread_start",
                json!({"task": format!("tool-call {call}")}),
            )
            .await,
    );
    let connection = ConnectionId::Thread(task);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && !thread.state.finished_turns.is_empty()
        })
        .await;
    // A batch or two later it still hasn't ended.
    client.prompt_and_wait(parent, "hello").await;
    assert!(client.task(task).is_some_and(|task| task.outcome.is_none()));
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": task.0}),
        )
        .await;
    assert_eq!(status["status"], json!("running"), "{status}");
    assert_eq!(status["workState"], json!("working"), "{status}");
}

/// The task's end, its parent told of it once, after the user stopped it with `Request::Cancel`
/// while its turn was over.
async fn stopped_while_waiting(
    client: &mut TestClient,
    parent: ThreadId,
    task: ThreadId,
) -> projects::TaskOutcome {
    client.ok(Request::Cancel(ConnectionId::Thread(task))).await;
    client
        .wait_until(move |client| {
            client
                .task(task)
                .is_some_and(|task| task.outcome.is_some() && task.delivered)
                && notices(client, parent, task).len() == 1
                && !client.thread(ConnectionId::Thread(parent)).is_working()
        })
        .await;
    client
        .task(task)
        .and_then(|task| task.outcome.clone())
        .expect("the task ended")
}

/// Stop on a task whose turn is over and that waits for a command in the background stops the
/// command and ends the task as a stopped turn does, rather than doing nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_task_waiting_on_background_work_can_be_stopped() {
    let Some((_server, mut client, parent)) = delegating_parent(true).await else {
        return;
    };
    let task = task_id(
        &client
            .tool(
                parent,
                "agentz_subthread_start",
                json!({"task": "background-task 300"}),
            )
            .await,
    );
    let connection = ConnectionId::Thread(task);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && !thread.state.background_tasks.is_empty()
        })
        .await;
    let outcome = stopped_while_waiting(&mut client, parent, task).await;
    assert_eq!(outcome.end, projects::TaskEnd::Interrupted, "{outcome:?}");
    client
        .wait_until(|client| client.thread(connection).state.background_tasks.is_empty())
        .await;
    assert!(!client.thread(connection).is_working());
}

/// So does Stop on one its turn left a tool call running in, on v1, which lists no
/// background work.
#[tokio::test(flavor = "multi_thread")]
async fn a_task_whose_turn_left_a_tool_call_running_can_be_stopped() {
    let Some((_server, mut client, parent)) = delegating_parent(false).await else {
        return;
    };
    let call = json!({"title": "Run the tests", "kind": "execute", "status": "in_progress"});
    let task = task_id(
        &client
            .tool(
                parent,
                "agentz_subthread_start",
                json!({"task": format!("tool-call {call}")}),
            )
            .await,
    );
    let connection = ConnectionId::Thread(task);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && !thread.state.finished_turns.is_empty()
        })
        .await;
    assert!(client.task(task).is_some_and(|task| task.outcome.is_none()));
    let outcome = stopped_while_waiting(&mut client, parent, task).await;
    assert_eq!(outcome.end, projects::TaskEnd::Interrupted, "{outcome:?}");
}

/// A parent that cancels a task whose turn is over and that waits for a command in the
/// background stops the command too, or its agent would go on with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_task_leaves_no_background_work_it_waits_for() {
    let Some((_server, mut client, parent)) = delegating_parent(true).await else {
        return;
    };
    let task = task_id(
        &client
            .tool(
                parent,
                "agentz_subthread_start",
                json!({"task": "background-task 300"}),
            )
            .await,
    );
    let connection = ConnectionId::Thread(task);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && !thread.state.background_tasks.is_empty()
        })
        .await;
    client
        .tool(
            parent,
            "agentz_subthread_cancel",
            json!({"threadId": task.0}),
        )
        .await;
    client
        .wait_until(|client| client.thread(connection).state.background_tasks.is_empty())
        .await;
}
