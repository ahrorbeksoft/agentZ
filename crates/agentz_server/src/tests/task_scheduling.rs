//! Where and when tasks run: the agent and model a task inherits, the effort it names, and the
//! subthread limit.

use super::*;

/// A task that names no agent or model runs on its parent's agent and model.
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

    let delegated = client
        .tool(parent, "agentz_subthread_start", json!({"task": "hello"}))
        .await;
    let task = task_id(&delegated);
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

/// A task or thread runs at the effort it names, by id or name, where its agent offers it;
/// agents see each agent's efforts, and an effort it lacks fails naming those it has.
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
        .tool(parent, "agentz_agent_capabilities", json!({}))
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

    let task = task_id(
        &client
            .tool(
                parent,
                "agentz_subthread_start",
                json!({"task": "settings", "effort": "High"}),
            )
            .await,
    );
    task_notice(&mut client, parent, task).await;
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": task.0}),
        )
        .await;
    assert_eq!(
        status["summary"],
        json!("Settings: sonnet high"),
        "{status}"
    );

    let delegated = client
        .tool(
            parent,
            "agentz_subthread_start_many",
            json!({"tasks": [{"task": "settings", "effort": "low"}]}),
        )
        .await;
    let task = task_id(&delegated["tasks"][0]);
    task_notice(&mut client, parent, task).await;
    let status = client
        .tool(
            parent,
            "agentz_subthread_status",
            json!({"threadId": task.0}),
        )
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
            "agentz_subthread_start",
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

/// A thread that runs at most `limit` tasks at once, and the client that calls its tools.
async fn parent_with_limit(
    server: &TestServer,
    limit: Option<u32>,
) -> (TestClient, ThreadId, ConnectionId) {
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;
    client.ok(Request::SetSubthreadLimit(limit)).await;
    (client, parent, ConnectionId::Thread(parent))
}

fn subthreads(client: &TestClient, parent: ThreadId) -> Vec<ThreadId> {
    client
        .projects
        .iter()
        .flat_map(|projects| &projects.threads)
        .filter(|thread| thread.parent() == Some(parent))
        .map(|thread| thread.id)
        .collect()
}

/// A task over the limit isn't started: its error names the limit and what runs, by itself or
/// in its place among several, of which the first that fit start. Once there's room, a retry
/// starts what's left.
#[tokio::test(flavor = "multi_thread")]
async fn a_task_over_the_subthread_limit_fails_saying_what_runs() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, parent, connection) = parent_with_limit(&server, Some(2)).await;
    let build = task_id(
        &client
            .tool(
                parent,
                "agentz_subthread_start",
                json!({"task": "running", "title": "Long build"}),
            )
            .await,
    );
    let batch = json!({
        "tasks": [
            {"task": "running"},
            {"task": "running", "title": "Over"},
            {"task": "running", "title": "Over too"},
        ],
        "clientRequestId": "batch",
    });
    let started = client
        .tool(parent, "agentz_subthread_start_many", batch.clone())
        .await;
    let fits = task_id(&started["tasks"][0]);
    let error = &started["tasks"][1]["error"];
    assert_eq!(error["code"], json!("subthread_limit_reached"), "{started}");
    let message = error["message"].as_str().expect("a message");
    let running = format!(
        "allows (2). Running: task {} (Long build), task {} (running). ",
        build.0, fits.0
    );
    assert!(message.contains(&running), "{message}");
    assert_eq!(
        started["tasks"][2]["error"]["code"],
        json!("subthread_limit_reached"),
        "{started}"
    );

    let refused = client
        .call_tool(
            ToolCaller::Thread(parent),
            "agentz_subthread_start",
            json!({"task": "hello"}),
        )
        .await;
    assert!(refused.is_error);
    assert_eq!(refused.value["code"], json!("subthread_limit_reached"));
    assert_eq!(refused.value["message"], json!(message));
    client
        .wait_until(|client| client.task(fits).is_some())
        .await;
    assert_eq!(subthreads(&client, parent), [build, fits]);

    client
        .tool(
            parent,
            "agentz_subthread_cancel",
            json!({"threadId": build.0}),
        )
        .await;
    let retried = client
        .tool(parent, "agentz_subthread_start_many", batch)
        .await;
    assert_eq!(task_id(&retried["tasks"][0]), fits, "{retried}");
    assert_eq!(retried["tasks"][1]["title"], json!("Over"), "{retried}");
    assert!(retried["tasks"][2]["error"].is_object(), "{retried}");
    client.ok(Request::CancelWithSubthreads(connection)).await;
}

/// Calls made together don't start more than the limit between them while their worktrees are
/// made, and nothing is made for the one that isn't started.
#[tokio::test(flavor = "multi_thread")]
async fn a_task_whose_worktree_is_being_made_counts_toward_the_limit() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let repository = server.project_dir.path();
    git(repository, &["init", "-q", "-b", "main"]).await;
    git(repository, &["config", "user.name", "Test"]).await;
    git(repository, &["config", "user.email", "test@example.com"]).await;
    git(
        repository,
        &["commit", "-q", "--allow-empty", "-m", "first"],
    )
    .await;
    let (mut client, parent, connection) = parent_with_limit(&server, Some(1)).await;
    let mut other = server.connect().await;
    let delegate = |branch: &str| {
        json!({
            "task": "running",
            "workspaceStrategy": {"type": "worktree", "branch": branch},
        })
    };
    let (one, two) = futures::join!(
        client.call_tool(
            ToolCaller::Thread(parent),
            "agentz_subthread_start",
            delegate("one")
        ),
        other.call_tool(
            ToolCaller::Thread(parent),
            "agentz_subthread_start",
            delegate("two")
        ),
    );
    let (started, refused) = match one.is_error {
        true => (two, one),
        false => (one, two),
    };
    assert!(!started.is_error, "{}", started.value);
    assert_eq!(
        refused.value["code"],
        json!("subthread_limit_reached"),
        "{}",
        refused.value
    );
    let task = task_id(&started.value);
    client
        .wait_until(|client| client.task(task).is_some())
        .await;
    assert_eq!(subthreads(&client, parent), [task]);
    let worktrees = git(repository, &["worktree", "list", "--porcelain"]).await;
    let made = worktrees
        .lines()
        .filter(|line| line.starts_with("worktree "))
        .count();
    // The project's own checkout is the other.
    assert_eq!(made, 2, "{worktrees}");
    client.ok(Request::CancelWithSubthreads(connection)).await;
}

/// With no limit, every task starts, more of them than the limit there is by default.
#[tokio::test(flavor = "multi_thread")]
async fn with_no_limit_every_task_starts() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, parent, connection) = parent_with_limit(&server, None).await;
    let count = agentz_protocol::DEFAULT_SUBTHREAD_LIMIT as usize + 1;
    let tasks = vec![json!({"task": "running"}); count];
    let started = client
        .tool(
            parent,
            "agentz_subthread_start_many",
            json!({"tasks": tasks}),
        )
        .await;
    for index in 0..count {
        assert_eq!(
            started["tasks"][index]["status"],
            json!("running"),
            "{started}"
        );
    }
    client.ok(Request::CancelWithSubthreads(connection)).await;
}

/// Stop with its subthreads (the box ticked) stops the parent's turn and the subthreads at
/// work; the parent isn't told. Stop alone leaves them.
#[tokio::test(flavor = "multi_thread")]
async fn stopping_a_parent_with_its_subthreads_stops_them_all() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, parent, connection) = parent_with_limit(&server, None).await;
    let started = client
        .tool(
            parent,
            "agentz_subthread_start_many",
            json!({"tasks": [{"task": "running"}, {"task": "running"}]}),
        )
        .await;
    let tasks = [task_id(&started["tasks"][0]), task_id(&started["tasks"][1])];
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
    for task in tasks {
        assert_eq!(
            client.task(task).map(|task| task.outcome.is_none()),
            Some(true)
        );
    }

    run_a_turn(&mut client).await;
    client.ok(Request::CancelWithSubthreads(connection)).await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    for task in tasks {
        client
            .wait_until(|client| {
                client.task(task).is_some_and(|task| {
                    task.outcome
                        .as_ref()
                        .is_some_and(|outcome| outcome.end == projects::TaskEnd::Cancelled)
                        && task.delivered
                })
            })
            .await;
    }
}
