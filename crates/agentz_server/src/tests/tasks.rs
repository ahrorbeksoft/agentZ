//! Delegated tasks: delegating to subthreads, waiting for them, their questions and
//! permission requests, and handoffs.

use super::*;

/// A project with a ready thread to delegate from.
async fn delegating_parent(server: &TestServer) -> (TestClient, ThreadId) {
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;
    (client, parent)
}

#[tokio::test(flavor = "multi_thread")]
async fn delegate_task_waits_for_its_task_in_wait_mode() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, parent) = delegating_parent(&server).await;

    // It returns with the task's result, which then counts as delivered.
    let done = client
        .tool(
            parent,
            "agentz_subthread_start",
            json!({"task": "hello", "title": "Waited", "mode": "wait"}),
        )
        .await;
    let waited = task_id(&done);
    assert_eq!(done["status"], json!("completed"), "{done}");
    assert_eq!(done["summary"], json!("Echo: hello"));
    assert_eq!(done["waitTimedOut"], json!(false));
    assert_eq!(done["hasPendingQuestion"], json!(false));
    assert_eq!(done["pendingApproval"], json!(null));
    assert!(done.get("executedModel").is_some(), "{done}");
    assert!(client.task(waited).is_some_and(|task| task.delivered));

    // The time running out ends the wait, not the task.
    let running = client
        .tool(
            parent,
            "agentz_subthread_start",
            json!({"task": "slow", "mode": "wait", "timeoutMs": 100}),
        )
        .await;
    assert_eq!(running["waitTimedOut"], json!(true), "{running}");
    assert_eq!(running["status"], json!("running"), "{running}");
    assert!(running["note"].is_string());
    let slow = task_id(&running);
    task_notice(&mut client, parent, slow).await;

    let code = client
        .tool_failure(
            ToolCaller::Thread(parent),
            "agentz_subthread_start",
            json!({"task": "hello", "mode": "block"}),
        )
        .await;
    assert_eq!(code, "invalid_request");
}

#[tokio::test(flavor = "multi_thread")]
async fn delegate_task_questions_wake_the_parent_to_answer_them() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, parent) = delegating_parent(&server).await;

    // A task that asks while its parent is idle wakes it, saying how to answer.
    let delegated = client
        .tool(
            parent,
            "agentz_subthread_start",
            json!({"task": "question"}),
        )
        .await;
    let asking = task_id(&delegated);
    let label = format!("Delegated task {} is blocked on a question", asking.0);
    client
        .wait_until(|client| {
            client
                .user_messages(parent)
                .iter()
                .any(|message| message.starts_with(&label))
        })
        .await;
    let listed = client
        .tool(
            parent,
            "agentz_thread_questions",
            json!({"action": "list", "threadId": asking.0}),
        )
        .await;
    let request_id = listed["requestIds"][0].as_u64().expect("a question");
    assert!(
        client
            .user_messages(parent)
            .iter()
            .any(|message| message.contains(&format!("requestId {request_id}")))
    );
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": asking.0}),
        )
        .await;
    assert_eq!(status["hasPendingQuestion"], json!(true), "{status}");
    let read = client
        .tool(
            parent,
            "agentz_thread_questions",
            json!({"action": "read", "threadId": asking.0, "requestId": request_id}),
        )
        .await;
    assert_eq!(read["message"], json!("How should I port the icon picker?"));
    assert_eq!(read["questions"][0]["field"], json!("question_0"), "{read}");
    assert_eq!(
        read["questions"][0]["otherField"],
        json!("question_0_custom")
    );
    let code = client
        .tool_failure(
            ToolCaller::Thread(parent),
            "agentz_thread_questions",
            json!({"action": "respond", "threadId": asking.0, "requestId": request_id,
                   "answers": {"nonsense": "x"}}),
        )
        .await;
    assert_eq!(code, "invalid_request");
    client
        .tool(
            parent,
            "agentz_thread_questions",
            json!({"action": "respond", "threadId": asking.0, "requestId": request_id,
                   "answers": {"question_0": "Port it as is"}}),
        )
        .await;
    let notice = task_notice(&mut client, parent, asking).await;
    assert!(notice.contains("Port it as is"), "{notice}");
    let code = client
        .tool_failure(
            ToolCaller::Thread(parent),
            "agentz_thread_questions",
            json!({"action": "read", "threadId": asking.0, "requestId": request_id}),
        )
        .await;
    assert_eq!(code, "request_not_found");

    // A wait ends on the question and tells it itself.
    let waited = client
        .tool(
            parent,
            "agentz_subthread_start",
            json!({"task": "question", "mode": "wait"}),
        )
        .await;
    assert_eq!(waited["hasPendingQuestion"], json!(true), "{waited}");
    assert_eq!(waited["waitTimedOut"], json!(false));
    assert_eq!(waited["status"], json!("waiting"));
    let blocked = task_id(&waited);
    let listed = client
        .tool(
            parent,
            "agentz_thread_questions",
            json!({"action": "list", "threadId": blocked.0}),
        )
        .await;
    let request_id = listed["requestIds"][0].as_u64().expect("a question");
    client
        .tool(
            parent,
            "agentz_thread_questions",
            json!({"action": "respond", "threadId": blocked.0, "requestId": request_id,
                   "answers": {"question_0": "Design round first (Recommended)"}}),
        )
        .await;
    task_notice(&mut client, parent, blocked).await;
    let woken = format!("Delegated task {} is blocked on a question", blocked.0);
    assert!(
        !client
            .user_messages(parent)
            .iter()
            .any(|message| message.starts_with(&woken))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn handoff_positions_read_one_item_back() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, reader) = delegating_parent(&server).await;
    let project_id = client
        .project_thread(reader)
        .map(|thread| thread.project_id)
        .expect("the reader's project");
    let thread_id = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread_id).await;
    prompt_and_wait(&mut client, thread_id, "hello").await;
    let read = client
        .tool(
            reader,
            "agentz_thread_read",
            json!({"threadId": thread_id.0, "position": 1}),
        )
        .await;
    let items = read["items"].as_array().expect("items");
    assert_eq!(items.len(), 1, "{read}");
    assert_eq!(items[0]["position"], json!(1));
    assert_eq!(items[0]["text"], json!("Echo: hello"));
    let code = client
        .tool_failure(
            ToolCaller::Thread(reader),
            "agentz_thread_read",
            json!({"threadId": thread_id.0, "position": 99}),
        )
        .await;
    assert_eq!(code, "invalid_request");
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_delegate_tasks_to_subthreads() {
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
    client.wait_until_ready(parent).await;
    client
        .ok(Request::SetConfigOption {
            connection: ConnectionId::Thread(parent),
            config_id: acp::SessionConfigId::new("mode"),
            value: acp::SessionConfigOptionValue::value_id("plan"),
        })
        .await;
    client
        .wait_until(|client| {
            config_value(client.thread(ConnectionId::Thread(parent)), "mode").as_deref()
                == Some("plan")
        })
        .await;

    // It returns at once, and the parent is told of its end with its result, which ends the
    // parent's turn rather than waiting.
    let delegated = client
        .tool(
            parent,
            "agentz_subthread_start",
            json!({"task": "hello", "title": "Helper"}),
        )
        .await;
    let helper = task_id(&delegated);
    assert_eq!(delegated["status"], json!("running"), "{delegated}");
    assert_eq!(delegated["title"], json!("Helper"));
    assert_eq!(delegated["canDelegate"], json!(false));
    assert!(delegated["note"].is_string(), "{delegated}");
    let notice = task_notice(&mut client, parent, helper).await;
    assert!(
        notice.starts_with(&format!("Delegated task {} (Helper) [completed", helper.0)),
        "{notice}"
    );
    assert!(notice.ends_with("]:\nEcho: hello"), "{notice}");
    let parent_view = client.thread(ConnectionId::Thread(parent));
    let notice_index = parent_view
        .entries()
        .iter()
        .position(|entry| matches!(entry, Entry::UserMessage(text) if *text == notice))
        .expect("the notice's entry");
    assert!(parent_view.is_task_notice(notice_index));
    assert_eq!(parent_view.announced_tasks(notice_index), [helper]);
    client
        .wait_until(|client| client.task(helper).is_some_and(|task| task.delivered))
        .await;
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": helper.0}),
        )
        .await;
    assert_eq!(status["status"], json!("completed"));
    assert_eq!(status["workState"], json!("result_available"));
    assert_eq!(status["summary"], json!("Echo: hello"));
    let helper_thread = client.project_thread(helper).expect("the subthread");
    assert_eq!(
        helper_thread.created_by,
        Some(ThreadCreator::Thread(parent))
    );
    // The child keeps the parent's mode.
    client.subscribe_thread(ConnectionId::Thread(helper)).await;
    assert_eq!(client.user_messages(helper), ["hello"]);
    assert_eq!(
        config_value(client.thread(ConnectionId::Thread(helper)), "mode").as_deref(),
        Some("plan")
    );
    // Subthreads aren't in the thread list. The user can message one, as t3code's
    // subagents: its agent answers, and the task keeps its result, its parent not told.
    let list = client.tool(parent, "agentz_thread_list", json!({})).await;
    assert_eq!(thread_ids(&list), vec![parent.0]);
    client
        .request(Request::Prompt {
            connection: ConnectionId::Thread(helper),
            prompt: PromptPart::text("more"),
            message_id: None,
        })
        .await
        .expect("the user messages the subthread");
    client
        .wait_until(|client| {
            client
                .thread(ConnectionId::Thread(helper))
                .entries()
                .iter()
                .any(|entry| matches!(entry, Entry::AgentMessage(text) if text.contains("Echo: more")))
                && !client.thread(ConnectionId::Thread(helper)).is_working()
        })
        .await;
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": helper.0}),
        )
        .await;
    assert_eq!(status["status"], json!("completed"));
    assert_eq!(status["summary"], json!("Echo: hello"));
    assert!(
        !client
            .user_messages(parent)
            .iter()
            .any(|message| message.contains("Echo: more"))
    );
    // Other agents still go through the task's tools.
    let code = client
        .tool_failure(
            ToolCaller::Thread(parent),
            "agentz_thread_send",
            json!({"threadId": helper.0, "message": "more"}),
        )
        .await;
    assert_eq!(code, "thread_not_sendable");

    // More work for an ended task runs it again, and the parent is told of its new end.
    let sent = client
        .tool(
            parent,
            "agentz_subthread_send",
            json!({"threadId": helper.0, "message": "again"}),
        )
        .await;
    assert_eq!(sent["delivery"], json!("started"), "{sent}");
    assert_eq!(sent["status"], json!("running"));
    client
        .wait_until(|client| {
            client.user_messages(parent).iter().any(|message| {
                message.starts_with(&format!("Delegated task {} (Helper)", helper.0))
                    && message.ends_with("Echo: again")
            })
        })
        .await;
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": helper.0}),
        )
        .await;
    assert_eq!(status["summary"], json!("Echo: again"));

    // A task's end is announced to the parent, as sent by the task.
    let started = client
        .tool(parent, "agentz_subthread_start", json!({"task": "slow"}))
        .await;
    let slow = task_id(&started);
    assert_eq!(started["status"], json!("running"), "{started}");
    let retried = client
        .tool(
            parent,
            "agentz_subthread_start",
            json!({"task": "slow", "clientRequestId": "once"}),
        )
        .await;
    let again = client
        .tool(
            parent,
            "agentz_subthread_start",
            json!({"task": "slow", "clientRequestId": "once"}),
        )
        .await;
    assert_eq!(retried["threadId"], again["threadId"]);
    let once = task_id(&retried);
    let announced = task_notice(&mut client, parent, slow).await;
    // It isn't the user's, so the app doesn't show it.
    let parent_view = client.thread(ConnectionId::Thread(parent));
    let announcement_index = parent_view
        .entries()
        .iter()
        .position(|entry| matches!(entry, Entry::UserMessage(text) if *text == announced))
        .expect("the announcement's entry");
    assert!(parent_view.is_task_notice(announcement_index));
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": slow.0}),
        )
        .await;
    assert_eq!(status["status"], json!("completed"));
    assert_eq!(status["summary"], json!("One two three four five"));
    client
        .wait_until(|client| client.task(once).is_some_and(|task| task.delivered))
        .await;

    // Cancelling ends the task without telling the parent.
    let cancelled = task_id(
        &client
            .tool(parent, "agentz_subthread_start", json!({"task": "slow"}))
            .await,
    );
    let cancel = client
        .tool(
            parent,
            "agentz_subthread_cancel",
            json!({"threadId": cancelled.0, "reason": "Not needed"}),
        )
        .await;
    assert_eq!(cancel["status"], json!("cancel_requested"));
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": cancelled.0}),
        )
        .await;
    assert_eq!(status["status"], json!("cancelled"));
    assert_eq!(status["summary"], json!("Not needed"));
    let cancel = client
        .tool(
            parent,
            "agentz_subthread_cancel",
            json!({"threadId": cancelled.0}),
        )
        .await;
    assert_eq!(cancel["status"], json!("cancelled"));

    // Several start together, each with the shared instructions after its own task, and a
    // retry finds them.
    let batch = json!({
        "tasks": [{"task": "hello", "title": "First"}, {"task": "hello", "title": "Second"}],
        "instructions": "Be brief.",
        "clientRequestId": "batch",
    });
    let started = client
        .tool(parent, "agentz_subthread_start_many", batch.clone())
        .await;
    let batch_tasks: Vec<ThreadId> = started["tasks"]
        .as_array()
        .expect("the tasks")
        .iter()
        .map(task_id)
        .collect();
    assert_eq!(batch_tasks.len(), 2, "{started}");
    assert_eq!(started["tasks"][0]["title"], json!("First"));
    assert_eq!(started["tasks"][1]["title"], json!("Second"));
    let first = batch_tasks[0];
    client.subscribe_thread(ConnectionId::Thread(first)).await;
    client
        .wait_until(move |client| client.user_messages(first) == ["hello\n\nBe brief."])
        .await;
    let retried = client
        .tool(parent, "agentz_subthread_start_many", batch)
        .await;
    assert_eq!(
        retried["tasks"][0]["threadId"],
        started["tasks"][0]["threadId"]
    );
    assert_eq!(
        retried["tasks"][1]["threadId"],
        started["tasks"][1]["threadId"]
    );
    for task in &batch_tasks {
        task_notice(&mut client, parent, *task).await;
    }
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": batch_tasks[1].0}),
        )
        .await;
    assert_eq!(status["summary"], json!("Echo: hello\n\nBe brief."));

    // A task delegates only when its parent let it.
    let code = client
        .tool_failure(
            ToolCaller::Thread(slow),
            "agentz_subthread_start",
            json!({"task": "hello"}),
        )
        .await;
    assert_eq!(code, "parent_not_active");
    let denied = task_id(
        &client
            .tool(parent, "agentz_subthread_start", json!({"task": "slow"}))
            .await,
    );
    let code = client
        .tool_failure(
            ToolCaller::Thread(denied),
            "agentz_subthread_start",
            json!({"task": "hello"}),
        )
        .await;
    assert_eq!(code, "capability_denied");
    client
        .tool(
            parent,
            "agentz_subthread_cancel",
            json!({"threadId": denied.0}),
        )
        .await;

    // A task that delegates ends only once its own task has ended and it has heard.
    let outer = task_id(
        &client
            .tool(
                parent,
                "agentz_subthread_start",
                json!({"task": "slow", "canDelegate": true}),
            )
            .await,
    );
    client.wait_until_ready(outer).await;
    let inner = task_id(
        &client
            .tool(outer, "agentz_subthread_start", json!({"task": "hello"}))
            .await,
    );
    client
        .wait_until(|client| {
            client
                .task(outer)
                .is_some_and(|task| task.outcome.is_some())
        })
        .await;
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": outer.0}),
        )
        .await;
    assert_eq!(status["status"], json!("completed"));
    let summary = status["summary"].as_str().expect("the outer task's result");
    assert!(
        summary.starts_with(&format!("Echo: Delegated task {} (", inner.0))
            && summary.contains(") [completed, ")
            && summary.ends_with("]:\nEcho: hello"),
        "{summary}"
    );
    assert_eq!(client.task(inner).map(|task| task.delivered), Some(true));

    // The policy.
    let code = client
        .tool_failure(
            ToolCaller::Thread(parent),
            "agentz_subthread_status",
            json!({"threadId": inner.0}),
        )
        .await;
    assert_eq!(code, "task_not_found");
    let code = client
        .tool_failure(
            ToolCaller::Directory(server.project_dir.path().into()),
            "agentz_subthread_start",
            json!({"task": "hello"}),
        )
        .await;
    assert_eq!(code, "capability_denied");
    let code = client
        .tool_failure(
            ToolCaller::Thread(helper),
            "agentz_subthread_start",
            json!({"task": "hello"}),
        )
        .await;
    assert_eq!(code, "parent_not_active");

    // Deleting the parent deletes its subthreads.
    client.ok(Request::DeleteThread(parent)).await;
    client
        .wait_until(|client| client.project_thread(helper).is_none())
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn subthread_permission_requests_block_the_parent() {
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
    let child = task_id(
        &client
            .tool(
                parent,
                "agentz_subthread_start",
                json!({"task": "permission"}),
            )
            .await,
    );
    let connection = ConnectionId::Thread(child);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            !client
                .thread(connection)
                .state
                .permission_requests
                .is_empty()
                && client.projects.as_ref().is_some_and(|projects| {
                    projects::ProjectStore::from_snapshot(projects.clone())
                        .is_thread_or_subthread_blocked(parent)
                })
        })
        .await;
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": child.0}),
        )
        .await;
    assert_eq!(status["status"], json!("waiting"));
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
        .wait_until(|client| {
            client
                .task(child)
                .is_some_and(|task| task.outcome.is_some())
        })
        .await;
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": child.0}),
        )
        .await;
    assert_eq!(status["status"], json!("completed"));
}

/// A task's question shows in its status, and its end still reaches the parent. Waiting for
/// one's own task answers at once, as its end is announced.
#[tokio::test(flavor = "multi_thread")]
async fn a_tasks_question_shows_in_its_status() {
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
    client.wait_until_ready(parent).await;

    let asked = client
        .tool(
            parent,
            "agentz_subthread_start",
            json!({"task": "question"}),
        )
        .await;
    let child = task_id(&asked);
    let waited = client
        .tool(
            parent,
            "agentz_thread_wait",
            json!({"threadId": child.0, "timeoutMs": 60_000}),
        )
        .await;
    assert_eq!(waited["threadId"], json!(child.0), "{waited}");
    assert!(waited["note"].is_string(), "{waited}");

    let connection = ConnectionId::Thread(child);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| !client.thread(connection).elicitations().is_empty())
        .await;
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": child.0}),
        )
        .await;
    assert_eq!(status["status"], json!("waiting"));
    assert_eq!(status["threadStatus"], json!("waiting_for_input"));
    assert_eq!(status["hasPendingQuestion"], json!(true));
    assert_eq!(client.task(child).map(|task| task.delivered), Some(false));
    let elicitation = client
        .thread(connection)
        .elicitations()
        .first()
        .expect("the task asked")
        .clone();
    client
        .ok(Request::RespondToElicitation {
            connection,
            elicitation: elicitation.id,
            action: acp::ElicitationAction::Decline,
        })
        .await;
    client
        .wait_until(|client| {
            // Its end's notice, not the one that woke the parent to its question.
            let ended = format!("Delegated task {} (", child.0);
            client
                .user_messages(parent)
                .iter()
                .any(|message| message.starts_with(&ended))
        })
        .await;
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": child.0}),
        )
        .await;
    assert_eq!(status["status"], json!("completed"));
    assert_eq!(status["hasPendingQuestion"], json!(false));
}
