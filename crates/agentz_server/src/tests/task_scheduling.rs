//! Where and when tasks run: the agents, models and accounts roles pick, and the
//! subthread limit.

use super::*;

/// A task delegated by role runs on the user's picks for it, on the account of the pick's
/// agent with the most to spare: not one used up. A role whose picks can't run says why, and
/// the agents see the picks.
#[tokio::test(flavor = "multi_thread")]
async fn a_roles_task_runs_on_the_users_picks() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs();
    let read = |used_percent: u32| {
        json!({
            "status": {"windows": [{
                "label": "5-hour",
                "used_percent": used_percent,
                "resets_at": {"secs_since_epoch": now + 3600, "nanos_since_epoch": 0},
                "length": {"secs": 5 * 3600, "nanos": 0},
            }]},
            "read_at": {"secs_since_epoch": now, "nanos_since_epoch": 0},
        })
    };
    let agents = data_dir.path().join("agents");
    std::fs::create_dir_all(&agents).expect("create agents");
    std::fs::write(
        agents.join("accounts.json"),
        json!({"mock": {
            "accounts": [
                {"id": 1, "logged_in": true, "status": read(100)},
                {"id": 2, "logged_in": true, "status": read(20)},
            ],
            "last_id": 2,
        }})
        .to_string(),
    )
    .expect("write accounts.json");
    account_home(data_dir.path(), AccountId(1));
    account_home(data_dir.path(), AccountId(2));
    let Some(server) = TestServer::start_with(data_dir, tempfile::tempdir().expect("temp dir"))
    else {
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
    let pick = |agent: &str| agentz_protocol::subthread_roles::RolePick {
        agent: AgentId::new(agent),
        accounts: None,
        model: None,
        effort: None,
    };
    client
        .ok(Request::SetSubthreadRoles(
            agentz_protocol::subthread_roles::SubthreadRoles {
                implementation: vec![pick("mock")],
                review: vec![pick("missing")],
                ..Default::default()
            },
        ))
        .await;

    let capabilities = client
        .tool(parent, "orchestrator_capabilities", json!({}))
        .await;
    assert_eq!(
        capabilities["roles"]["picks"]["implementation"][0]["agentId"],
        json!("mock"),
        "{capabilities}"
    );
    assert_eq!(capabilities["roles"]["picks"]["research"], json!([]));

    let delegated = client
        .tool(
            parent,
            "delegate_task",
            json!({"task": "hello", "role": "worker"}),
        )
        .await;
    let worker = task_id(&delegated);
    assert_eq!(
        client
            .project_thread(worker)
            .and_then(|thread| thread.account),
        Some(AccountId(2)),
        "the account with usage to spare, not the one used up"
    );
    assert_eq!(
        client
            .task(worker)
            .and_then(|task| task.role.clone())
            .as_deref(),
        // Asked for by the role's earlier name, which still works.
        Some("implementation")
    );

    let code = client
        .tool_failure(
            ToolCaller::Thread(parent),
            "delegate_task",
            json!({"task": "hello", "role": "reviewer"}),
        )
        .await;
    assert_eq!(code, "role_unavailable");
    // Named by the agent, the task runs as it says.
    let named = client
        .tool(
            parent,
            "delegate_task",
            json!({"task": "hello", "role": "reviewer", "agentId": "mock", "account": "1"}),
        )
        .await;
    assert_eq!(
        client
            .project_thread(task_id(&named))
            .and_then(|thread| thread.account),
        Some(AccountId(1))
    );
}

/// A role's pick may keep to some of its agent's accounts. With the switch for usage on, the
/// one with the most to spare runs the task; off, the first in order with usage left does.
#[tokio::test(flavor = "multi_thread")]
async fn a_roles_task_takes_the_most_usage_or_the_first_with_some() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs();
    let read = |used_percent: u32| {
        json!({
            "status": {"windows": [{
                "label": "5-hour",
                "used_percent": used_percent,
                "resets_at": {"secs_since_epoch": now + 3600, "nanos_since_epoch": 0},
                "length": {"secs": 5 * 3600, "nanos": 0},
            }]},
            "read_at": {"secs_since_epoch": now, "nanos_since_epoch": 0},
        })
    };
    let agents = data_dir.path().join("agents");
    std::fs::create_dir_all(&agents).expect("create agents");
    std::fs::write(
        agents.join("accounts.json"),
        json!({"mock": {
            "accounts": [
                {"id": 1, "logged_in": true, "status": read(100)},
                {"id": 2, "logged_in": true, "status": read(60)},
                {"id": 3, "logged_in": true, "status": read(10)},
            ],
            "last_id": 3,
        }})
        .to_string(),
    )
    .expect("write accounts.json");
    for id in 1..=3 {
        account_home(data_dir.path(), AccountId(id));
    }
    let Some(server) = TestServer::start_with(data_dir, tempfile::tempdir().expect("temp dir"))
    else {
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
    let chosen = vec![Some(AccountId(1)), Some(AccountId(2)), Some(AccountId(3))];
    for (by_usage, expected, why) in [
        (
            true,
            AccountId(3),
            "the most to spare, not the External account, which isn't chosen",
        ),
        (
            false,
            AccountId(2),
            "the first in order with usage left, past the used-up one",
        ),
    ] {
        client
            .ok(Request::SetSubthreadRoles(
                agentz_protocol::subthread_roles::SubthreadRoles {
                    implementation: vec![agentz_protocol::subthread_roles::RolePick {
                        agent: AgentId::new("mock"),
                        accounts: Some(chosen.clone()),
                        model: None,
                        effort: None,
                    }],
                    by_usage,
                    ..Default::default()
                },
            ))
            .await;
        let delegated = client
            .tool(
                parent,
                "delegate_task",
                json!({"task": "hello", "role": "worker"}),
            )
            .await;
        assert_eq!(
            client
                .project_thread(task_id(&delegated))
                .and_then(|thread| thread.account),
            Some(expected),
            "{why}"
        );
    }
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
    client.ok(Request::SetSubthreadLimit(16)).await;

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
    client.ok(Request::SetSubthreadLimit(1)).await;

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
    client.ok(Request::SetSubthreadLimit(2)).await;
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
