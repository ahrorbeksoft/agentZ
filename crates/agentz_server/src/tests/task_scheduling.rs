//! Where and when tasks run: the agent and model a task inherits, the effort it names, and the
//! subthread limit.

use super::*;

/// A task that names no agent or model runs on its parent's agent and model. A `role` from an
/// agent that still passes one is ignored, and agents aren't told of roles.
#[tokio::test(flavor = "multi_thread")]
async fn a_task_runs_on_its_parents_agent_and_model() {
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
            config_id: acp::SessionConfigId::new("model"),
            value: acp::SessionConfigOptionValue::value_id("haiku"),
        })
        .await;
    client
        .wait_until(|client| {
            config_value(client.thread(ConnectionId::Thread(parent)), "model").as_deref()
                == Some("haiku")
        })
        .await;

    let capabilities = client
        .tool(parent, "orchestrator_capabilities", json!({}))
        .await;
    assert!(capabilities.get("roles").is_none(), "{capabilities}");

    let delegated = client
        .tool(
            parent,
            "delegate_task",
            json!({"task": "hello", "role": "review"}),
        )
        .await;
    let task = task_id(&delegated);
    assert!(delegated.get("role").is_none(), "{delegated}");
    client.wait_until_ready(task).await;
    assert_eq!(
        client
            .project_thread(task)
            .and_then(|thread| thread.agent_id.clone())
            .as_deref(),
        Some("mock")
    );
    assert_eq!(
        config_value(client.thread(ConnectionId::Thread(task)), "model").as_deref(),
        Some("haiku")
    );
}

/// A task or thread runs at the effort it names, by id or name, where its agent offers it,
/// a queued task once it starts too; agents see each agent's efforts, and an effort it lacks
/// fails naming those it has.
#[tokio::test(flavor = "multi_thread")]
async fn a_task_runs_at_the_effort_it_names() {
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

    let capabilities = client
        .tool(parent, "orchestrator_capabilities", json!({}))
        .await;
    assert_eq!(
        capabilities["agents"][0]["efforts"],
        json!([
            {"id": "low", "name": "Low"},
            {"id": "medium", "name": "Medium"},
            {"id": "high", "name": "High"},
        ]),
        "{capabilities}"
    );

    client.ok(Request::SetSubthreadLimit(Some(1))).await;
    let running = task_id(
        &client
            .tool(parent, "delegate_task", json!({"task": "running"}))
            .await,
    );
    let queued = task_id(
        &client
            .tool(
                parent,
                "delegate_task",
                json!({"task": "settings", "effort": "High"}),
            )
            .await,
    );
    assert_eq!(
        client
            .task(queued)
            .and_then(|task| task.queued.clone())
            .and_then(|queued| queued.effort),
        Some(("effort".to_string(), "high".to_string()))
    );
    client
        .tool(parent, "task_cancel", json!({"taskId": running.0}))
        .await;
    task_notice(&mut client, parent, queued).await;
    let status = client
        .tool(parent, "task_status", json!({"taskId": queued.0}))
        .await;
    assert_eq!(
        status["summary"],
        json!("Settings: sonnet high"),
        "{status}"
    );

    let delegated = client
        .tool(
            parent,
            "delegate_tasks",
            json!({"tasks": [{"task": "settings", "effort": "low"}]}),
        )
        .await;
    let task = task_id(&delegated["tasks"][0]);
    task_notice(&mut client, parent, task).await;
    let status = client
        .tool(parent, "task_status", json!({"taskId": task.0}))
        .await;
    assert_eq!(status["summary"], json!("Settings: sonnet low"), "{status}");

    let launched = client
        .tool(parent, "agentz_thread_launch", json!({"effort": "high"}))
        .await;
    let thread = ThreadId(launched["threadId"].as_u64().expect("a thread id"));
    client.wait_until_ready(thread).await;
    client
        .wait_until(|client| {
            config_value(client.thread(ConnectionId::Thread(thread)), "effort").as_deref()
                == Some("high")
        })
        .await;

    let result = client
        .call_tool(
            ToolCaller::Thread(parent),
            "delegate_task",
            json!({"task": "hello", "effort": "max"}),
        )
        .await;
    assert!(result.is_error);
    assert_eq!(result.value["code"], json!("effort_unavailable"));
    assert_eq!(
        result.value["message"],
        json!("mock has no effort max. Its efforts: low, medium, high.")
    );
}

/// A parent can hand a hundred tasks to subthreads in one call, which run a few at a time and
/// all come back to it. The app is sent only the threads that change as they do.
#[tokio::test(flavor = "multi_thread")]
async fn a_parent_runs_a_hundred_subthreads() {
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
    client.ok(Request::SetSubthreadLimit(Some(16))).await;

    let tasks: Vec<Value> = (0..100)
        .map(|index| json!({"task": "hello", "title": format!("Part {index}")}))
        .collect();
    let delegated = client
        .tool(parent, "delegate_tasks", json!({"tasks": tasks}))
        .await;
    let started: Vec<ThreadId> = delegated["tasks"]
        .as_array()
        .expect("the tasks")
        .iter()
        .map(task_id)
        .collect();
    assert_eq!(started.len(), 100, "{delegated}");
    for task in &started {
        client
            .wait_until(|client| client.task(*task).is_some_and(|task| task.delivered))
            .await;
    }
    let announced = |client: &TestClient| -> usize {
        client
            .thread(ConnectionId::Thread(parent))
            .state
            .announced_tasks
            .iter()
            .map(|(_, tasks)| tasks.len())
            .sum()
    };
    client.wait_until(|client| announced(client) == 100).await;
    assert!(started.iter().all(|task| {
        client
            .task(*task)
            .and_then(|task| task.outcome.as_ref())
            .is_some_and(|outcome| outcome.end == projects::TaskEnd::Completed)
    }));
}

/// A thread runs as many tasks at once as the limit allows; the rest wait their turn, in
/// order, and start as others end or the limit rises.
#[tokio::test(flavor = "multi_thread")]
async fn tasks_over_the_subthread_limit_wait_their_turn() {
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
    client.ok(Request::SetSubthreadLimit(Some(1))).await;

    let running = task_id(
        &client
            .tool(parent, "delegate_task", json!({"task": "running"}))
            .await,
    );
    let queued = client
        .tool(
            parent,
            "delegate_task",
            json!({"task": "hello", "title": "Later"}),
        )
        .await;
    let later = task_id(&queued);
    assert_eq!(queued["status"], json!("queued"), "{queued}");
    assert_eq!(queued["workState"], json!("waiting_to_start"));
    assert_eq!(queued["title"], json!("Later"));
    let cancelled = task_id(
        &client
            .tool(parent, "delegate_task", json!({"task": "hello"}))
            .await,
    );
    client
        .wait_until(|client| {
            [later, cancelled]
                .iter()
                .all(|task| client.task(*task).is_some_and(|task| task.queued.is_some()))
        })
        .await;

    // Work sent to a queued task goes after its own prompt, once it starts.
    let sent = client
        .tool(
            parent,
            "task_send",
            json!({"taskId": later.0, "message": "next"}),
        )
        .await;
    assert_eq!(sent["delivery"], json!("queued"), "{sent}");

    // A queued task cancelled never starts.
    let cancel = client
        .tool(parent, "task_cancel", json!({"taskId": cancelled.0}))
        .await;
    assert_eq!(cancel["status"], json!("cancel_requested"));
    let status = client
        .tool(parent, "task_status", json!({"taskId": cancelled.0}))
        .await;
    assert_eq!(status["status"], json!("cancelled"));
    assert_eq!(
        client.task(cancelled).map(|task| task.queued.is_none()),
        Some(true)
    );

    // A higher limit starts the next.
    client.ok(Request::SetSubthreadLimit(Some(2))).await;
    task_notice(&mut client, parent, later).await;
    let status = client
        .tool(parent, "task_status", json!({"taskId": later.0}))
        .await;
    assert_eq!(status["status"], json!("completed"));
    assert_eq!(status["summary"], json!("Echo: next"));
    let connection = ConnectionId::Thread(later);
    client.subscribe_thread(connection).await;
    assert_eq!(
        client.user_messages(later),
        vec!["hello".to_string(), "next".to_string()]
    );
    assert_eq!(
        client.task(running).map(|task| task.outcome.is_none()),
        Some(true)
    );
    client
        .tool(parent, "task_cancel", json!({"taskId": running.0}))
        .await;
}

/// With no limit, every task starts at once: the one waiting starts as the limit goes, and
/// none delegated after waits.
#[tokio::test(flavor = "multi_thread")]
async fn with_no_limit_every_task_starts_at_once() {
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
    client.ok(Request::SetSubthreadLimit(Some(1))).await;

    let mut tasks = Vec::new();
    for _ in 0..2 {
        let delegated = client
            .tool(parent, "delegate_task", json!({"task": "running"}))
            .await;
        tasks.push(task_id(&delegated));
    }
    client
        .wait_until(|client| client.task(tasks[1]).is_some_and(|task| task.is_queued()))
        .await;

    client.ok(Request::SetSubthreadLimit(None)).await;
    client
        .wait_until(|client| {
            client
                .task(tasks[1])
                .is_some_and(|task| !task.is_queued() && task.started_at.is_some())
        })
        .await;
    for _ in 0..4 {
        let delegated = client
            .tool(parent, "delegate_task", json!({"task": "running"}))
            .await;
        assert_eq!(delegated["status"], json!("running"), "{delegated}");
        tasks.push(task_id(&delegated));
    }
    assert!(tasks.iter().all(|task| {
        client
            .task(*task)
            .is_some_and(|task| task.outcome.is_none() && !task.is_queued())
    }));
    client
        .ok(Request::CancelWithSubthreads(ConnectionId::Thread(parent)))
        .await;
}

/// Stop with its subthreads (the box ticked) stops the parent's turn, the running subthreads
/// and the queued ones, which never start; the parent isn't told. Stop alone leaves them.
#[tokio::test(flavor = "multi_thread")]
async fn stopping_a_parent_with_its_subthreads_stops_them_all() {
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
    client.ok(Request::SetSubthreadLimit(Some(1))).await;

    let running = task_id(
        &client
            .tool(parent, "delegate_task", json!({"task": "running"}))
            .await,
    );
    let queued = task_id(
        &client
            .tool(parent, "delegate_task", json!({"task": "hello"}))
            .await,
    );
    client
        .wait_until(|client| client.task(queued).is_some_and(|task| task.is_queued()))
        .await;

    let connection = ConnectionId::Thread(parent);
    let run_a_turn = async |client: &mut TestClient| {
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
    };
    run_a_turn(&mut client).await;
    client.ok(Request::Cancel(connection)).await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    assert_eq!(
        client.task(running).map(|task| task.outcome.is_none()),
        Some(true)
    );
    assert_eq!(client.task(queued).map(|task| task.is_queued()), Some(true));

    run_a_turn(&mut client).await;
    client.ok(Request::CancelWithSubthreads(connection)).await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    for task in [running, queued] {
        client
            .wait_until(|client| {
                client.task(task).is_some_and(|task| {
                    task.outcome
                        .as_ref()
                        .is_some_and(|outcome| outcome.end == projects::TaskEnd::Cancelled)
                        && task.delivered
                        && task.queued.is_none()
                })
            })
            .await;
    }
    let status = client
        .tool(parent, "task_status", json!({"taskId": queued.0}))
        .await;
    assert_eq!(status["status"], json!("cancelled"), "{status}");
    // The queued one never started.
    assert_eq!(
        client.task(queued).map(|task| task.started_at.is_none()),
        Some(true)
    );
}
