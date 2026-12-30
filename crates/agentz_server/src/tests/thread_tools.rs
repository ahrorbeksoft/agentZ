//! Agents managing their project's threads with agentZ's tools: listing, reading,
//! launching, queueing and interrupting them.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn agents_manage_the_threads_of_their_project() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let other_project_dir = tempfile::tempdir().expect("temp dir");
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let orchestrator = client.create_thread_in(project_id).await;
    let other_project = client.add_project(other_project_dir.path()).await;
    let elsewhere = client.create_thread_in(other_project).await;
    let connection = ConnectionId::Thread(orchestrator);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| !client.thread(connection).config_options().is_empty())
        .await;

    let capabilities = client
        .tool(orchestrator, "agentz_agent_capabilities", json!({}))
        .await;
    assert_eq!(capabilities["currentThreadId"], json!(orchestrator.0));
    assert_eq!(capabilities["agentId"], json!("mock"));
    assert_eq!(capabilities["agents"][0]["agentId"], json!("mock"));

    // A launched thread runs its prompt with the chosen model, and is marked as the agent's.
    let launched = client
        .tool(
            orchestrator,
            "agentz_thread_launch",
            json!({"prompt": "hello", "title": "Worker", "model": "Haiku"}),
        )
        .await;
    let worker = ThreadId(launched["threadId"].as_u64().expect("a thread id"));
    assert_eq!(launched["createdBy"], json!("agent"));
    assert_eq!(launched["createdByThreadId"], json!(orchestrator.0));
    assert_eq!(launched["model"], json!("haiku"));
    let waited = client
        .tool(
            orchestrator,
            "agentz_thread_wait",
            json!({"threadId": worker.0}),
        )
        .await;
    assert_eq!(waited["timedOut"], json!(false));
    assert_eq!(waited["status"], json!("idle"));
    assert_eq!(waited["lastAgentMessage"], json!("Echo: hello"));
    client
        .wait_until(|client| {
            client.project_thread(worker).is_some_and(|thread| {
                thread.created_by == Some(ThreadCreator::Thread(orchestrator))
                    && thread.title == "Worker"
                    && thread.has_custom_title
            })
        })
        .await;
    let worker_connection = ConnectionId::Thread(worker);
    client.subscribe_thread(worker_connection).await;
    let worker_view = client.thread(worker_connection);
    assert_eq!(
        worker_view.state.prompts_from_agents,
        vec![(0, ThreadCreator::Thread(orchestrator))]
    );
    assert_eq!(worker_view.model_name().as_deref(), Some("Haiku"));

    let read = client
        .tool(
            orchestrator,
            "agentz_thread_read",
            json!({"threadId": worker.0}),
        )
        .await;
    assert_eq!(read["thread"]["title"], json!("Worker"));
    assert_eq!(read["items"][0]["type"], json!("user_message"));
    assert_eq!(read["items"][0]["createdBy"], json!("agent"));
    assert_eq!(read["items"][1]["text"], json!("Echo: hello"));
    assert_eq!(read["hasMore"], json!(false));
    let rest = client
        .tool(
            orchestrator,
            "agentz_thread_read",
            json!({"threadId": worker.0, "afterPosition": 0, "view": "activity"}),
        )
        .await;
    assert_eq!(rest["items"][0]["position"], json!(1));
    assert_eq!(rest["items"][1]["type"], json!("tool_call"));

    let list = client
        .tool(orchestrator, "agentz_thread_list", json!({}))
        .await;
    assert_eq!(thread_ids(&list), vec![worker.0, orchestrator.0]);
    assert_eq!(list["total"], json!(2));

    // Retrying with the same request id doesn't launch another thread.
    let first = client
        .tool(
            orchestrator,
            "agentz_thread_launch",
            json!({"clientRequestId": "retry-1"}),
        )
        .await;
    let retried = client
        .tool(
            orchestrator,
            "agentz_thread_launch",
            json!({"clientRequestId": "retry-1"}),
        )
        .await;
    assert_eq!(first["threadId"], retried["threadId"]);
    let list = client
        .tool(orchestrator, "agentz_thread_list", json!({"limit": 2}))
        .await;
    assert_eq!(list["total"], json!(3));
    assert_eq!(list["nextCursor"], json!(2));

    client
        .tool(
            orchestrator,
            "agentz_thread_update",
            json!({"threadId": worker.0, "title": "Renamed"}),
        )
        .await;
    let pinned = client
        .tool(
            orchestrator,
            "agentz_thread_organize",
            json!({"threadId": worker.0, "action": "pin"}),
        )
        .await;
    assert_eq!(pinned["pinned"], json!(true));
    let organized = client
        .tool(
            orchestrator,
            "agentz_thread_organize",
            json!({"threadId": worker.0, "action": "archive"}),
        )
        .await;
    assert_eq!(
        (&organized["pinned"], &organized["state"]),
        (&json!(false), &json!("archived")),
        "archiving unpins"
    );
    let archived = client
        .tool(
            orchestrator,
            "agentz_thread_list",
            json!({"state": "archived"}),
        )
        .await;
    assert_eq!(thread_ids(&archived), vec![worker.0]);
    assert_eq!(archived["threads"][0]["title"], json!("Renamed"));

    // The CLI run in a project's folder manages that project, as nobody's thread.
    let subdirectory = server.project_dir.path().join("src");
    std::fs::create_dir_all(&subdirectory).expect("create a folder");
    let result = client
        .call_tool(
            ToolCaller::Directory(subdirectory),
            "agentz_thread_list",
            json!({}),
        )
        .await;
    assert!(!result.is_error, "{}", result.value);
    assert_eq!(result.value["currentThreadId"], Value::Null);
    assert_eq!(result.value["total"], json!(2));

    // The policy. Naming a project keeps a thread id to that project's threads.
    let code = client
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_read",
            json!({"threadId": elsewhere.0, "project": project_id.0}),
        )
        .await;
    assert_eq!(code, "thread_not_found");
    let code = client
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_send",
            json!({"threadId": orchestrator.0, "message": "hi me"}),
        )
        .await;
    assert_eq!(code, "thread_not_sendable");
    let code = client
        .tool_failure(
            ToolCaller::Session("forged".into()),
            "agentz_thread_list",
            json!({}),
        )
        .await;
    assert_eq!(code, "capability_denied");
    let code = client
        .tool_failure(
            ToolCaller::Directory(other_project_dir.path().parent().expect("a parent").into()),
            "agentz_thread_list",
            json!({}),
        )
        .await;
    assert_eq!(code, "capability_denied");
    let code = client
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_launch",
            json!({"model": "gpt-9"}),
        )
        .await;
    assert_eq!(code, "model_unavailable");
    let code = client
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_delete",
            json!({}),
        )
        .await;
    assert_eq!(code, "invalid_request");
}

/// An agent with several accounts is listed with each one's models, and a launched thread or
/// delegated task runs on the account asked for, its model checked against that account's.
#[tokio::test(flavor = "multi_thread")]
async fn agents_launch_threads_on_an_account() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let orchestrator = client.create_thread_in(project_id).await;
    client.wait_until_ready(orchestrator).await;
    client
        .wait_until(|client| {
            client
                .accounts("mock")
                .account(AccountId(1))
                .is_some_and(|account| !account.settings.known_config_options.is_empty())
        })
        .await;

    // With one account, there's none to choose.
    let capabilities = client
        .tool(orchestrator, "agentz_agent_capabilities", json!({}))
        .await;
    assert_eq!(capabilities["agents"][0]["accounts"], Value::Null);

    // The mock offers fewer models in a home whose settings name them, as a plan can.
    let Response::AccountAdded(side) = client.ok(Request::AddAccount(mock.clone())).await else {
        panic!("expected an account");
    };
    client
        .ok(Request::UpdateAccount {
            agent_id: mock.clone(),
            account: Some(side),
            change: AccountChange::Rename(Some("Side".into())),
        })
        .await;
    let home = server
        .data_dir
        .path()
        .join("accounts/mock")
        .join(side.to_string());
    std::fs::write(home.join(".mock/settings.json"), r#"{"models": ["haiku"]}"#).expect("write");
    let Response::ThreadCreated(first) = client
        .ok(Request::CreateThread {
            project_id,
            agent_id: mock.clone(),
            workspace: Default::default(),
            account: AccountChoice::Account(side),

            config_options: Vec::new(),
        })
        .await
    else {
        panic!("expected a thread");
    };
    client.wait_until_ready(first).await;
    client
        .wait_until(|client| {
            client.events.iter().any(|event| match event {
                Event::Accounts(update) => update
                    .changed
                    .get(&mock)
                    .and_then(|accounts| accounts.account(side))
                    .is_some_and(|account| !account.settings.known_config_options.is_empty()),
                _ => false,
            })
        })
        .await;

    let capabilities = client
        .tool(orchestrator, "agentz_agent_capabilities", json!({}))
        .await;
    let accounts = capabilities["agents"][0]["accounts"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let model_ids = |entry: &Value| {
        entry["models"]
            .as_array()
            .map(|models| models.iter().map(|model| model["id"].clone()).collect())
            .unwrap_or_default()
    };
    // An account offering what the agent's entry does says sameAsAgent instead.
    assert_eq!(accounts[0]["sameAsAgent"], json!(true));
    let listed: Vec<(Value, Value, Value, Vec<Value>)> = accounts
        .iter()
        .map(|account| {
            let models = if account["sameAsAgent"] == json!(true) {
                model_ids(&capabilities["agents"][0])
            } else {
                model_ids(account)
            };
            (
                account["account"].clone(),
                account["name"].clone(),
                account["isDefault"].clone(),
                models,
            )
        })
        .collect();
    assert_eq!(
        listed,
        vec![
            (
                json!("1"),
                Value::Null,
                json!(true),
                vec![json!("opus"), json!("sonnet"), json!("haiku")]
            ),
            (
                json!(side.to_string()),
                json!("Side"),
                json!(false),
                vec![json!("haiku")]
            ),
        ]
    );

    // Shared's model choices, the app's, leave its hidden models out for each account that
    // follows them, and an account that keeps its own follows those
    // (`design/model-visibility`, topic 15 C).
    let hiding = |model: &str| ModelPreferences {
        hidden: [model.to_string()].into(),
        ..ModelPreferences::default()
    };
    client
        .ok(Request::SetModelPreferences(BTreeMap::from([(
            mock.clone(),
            hiding("opus"),
        )])))
        .await;
    client
        .ok(Request::UpdateAgentSettings {
            agent_id: mock.clone(),
            account: Some(side),
            change: AgentSettingsChange::SetModels(Some(hiding("haiku"))),
        })
        .await;
    let capabilities = client
        .tool(orchestrator, "agentz_agent_capabilities", json!({}))
        .await;
    let shown: Vec<Vec<Value>> = capabilities["agents"][0]["accounts"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|account| {
            if account["sameAsAgent"] == json!(true) {
                model_ids(&capabilities["agents"][0])
            } else {
                model_ids(account)
            }
        })
        .collect();
    assert_eq!(shown, vec![vec![json!("sonnet"), json!("haiku")], vec![]]);
    client
        .ok(Request::UpdateAgentSettings {
            agent_id: mock.clone(),
            account: Some(side),
            change: AgentSettingsChange::SetModels(None),
        })
        .await;
    client
        .ok(Request::SetModelPreferences(BTreeMap::new()))
        .await;
    // The model is checked against the account's own.
    let code = client
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_launch",
            json!({"account": "side", "model": "opus"}),
        )
        .await;
    assert_eq!(code, "model_unavailable");
    let code = client
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_launch",
            json!({"account": "nobody"}),
        )
        .await;
    assert_eq!(code, "account_unavailable");

    let launched = client
        .tool(
            orchestrator,
            "agentz_thread_launch",
            json!({"account": side.to_string(), "model": "Haiku"}),
        )
        .await;
    let on_side = ThreadId(launched["threadId"].as_u64().expect("a thread id"));
    assert_eq!(launched["model"], json!("haiku"));
    let launched = client
        .tool(orchestrator, "agentz_thread_launch", json!({}))
        .await;
    let on_default = ThreadId(launched["threadId"].as_u64().expect("a thread id"));

    // A task on another account doesn't take its parent's model when the account lacks it.
    let delegated = client
        .tool(
            orchestrator,
            "agentz_subthread_start",
            json!({"task": "hello", "account": side.0}),
        )
        .await;
    let task = task_id(&delegated);
    client.wait_until_ready(task).await;
    assert_eq!(
        config_value(client.thread(ConnectionId::Thread(task)), "model").as_deref(),
        Some("haiku")
    );
    client
        .wait_until(|client| {
            [on_side, on_default, task].map(|thread_id| {
                client
                    .project_thread(thread_id)
                    .map(|thread| thread.account)
            }) == [Some(Some(side)), Some(Some(AccountId(1))), Some(Some(side))]
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_queue_restart_and_interrupt_turns() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let orchestrator = client.create_thread_in(project_id).await;
    let worker = client.create_thread_in(project_id).await;

    let sent = client
        .tool(
            orchestrator,
            "agentz_thread_send",
            json!({"threadId": worker.0, "message": "slow"}),
        )
        .await;
    assert_eq!(sent["delivery"], json!("started"));
    let sent = client
        .tool(
            orchestrator,
            "agentz_thread_send",
            json!({"threadId": worker.0, "message": "second"}),
        )
        .await;
    assert_eq!(sent["delivery"], json!("queued"));
    let timed_out = client
        .tool(
            orchestrator,
            "agentz_thread_wait",
            json!({"threadId": worker.0, "timeoutMs": 50}),
        )
        .await;
    assert_eq!(timed_out["timedOut"], json!(true));
    let waited = client
        .tool(
            orchestrator,
            "agentz_thread_wait",
            json!({"threadId": worker.0}),
        )
        .await;
    assert_eq!(waited["lastAgentMessage"], json!("Echo: second"));

    let connection = ConnectionId::Thread(worker);
    client.subscribe_thread(connection).await;
    let entries = client.thread(connection).entries().to_vec();
    assert_eq!(entries[0], Entry::UserMessage("slow".into()));
    assert_eq!(
        entries[1],
        Entry::AgentMessage("One two three four five".into())
    );
    assert_eq!(entries[2], Entry::UserMessage("second".into()));
    assert_eq!(client.thread(connection).state.prompts_from_agents.len(), 2);
    assert!(client.thread(connection).state.task_notices.is_empty());

    client
        .tool(
            orchestrator,
            "agentz_thread_send",
            json!({"threadId": worker.0, "message": "slow"}),
        )
        .await;
    let sent = client
        .tool(
            orchestrator,
            "agentz_thread_send",
            json!({"threadId": worker.0, "message": "instead", "mode": "restart"}),
        )
        .await;
    assert_eq!(sent["delivery"], json!("restarted"));
    let waited = client
        .tool(
            orchestrator,
            "agentz_thread_wait",
            json!({"threadId": worker.0}),
        )
        .await;
    assert_eq!(waited["lastAgentMessage"], json!("Echo: instead"));

    client
        .tool(
            orchestrator,
            "agentz_thread_send",
            json!({"threadId": worker.0, "message": "slow"}),
        )
        .await;
    client
        .tool(
            orchestrator,
            "agentz_thread_send",
            json!({"threadId": worker.0, "message": "dropped"}),
        )
        .await;
    let interrupted = client
        .tool(
            orchestrator,
            "agentz_thread_interrupt",
            json!({"threadId": worker.0}),
        )
        .await;
    assert_eq!(interrupted["status"], json!("interrupt_requested"));
    assert_eq!(interrupted["droppedQueuedMessages"], json!(1));
    let waited = client
        .tool(
            orchestrator,
            "agentz_thread_wait",
            json!({"threadId": worker.0}),
        )
        .await;
    assert_eq!(waited["status"], json!("idle"));
    let interrupted = client
        .tool(
            orchestrator,
            "agentz_thread_interrupt",
            json!({"threadId": worker.0}),
        )
        .await;
    assert_eq!(interrupted["status"], json!("no_active_run"));
}

/// A page of long-titled threads stays within what an MCP client shows, and its cursor
/// resumes at the first thread it left out: paging lists every thread once, in order.
#[tokio::test(flavor = "multi_thread")]
async fn thread_list_pages_fit_an_mcp_result() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let title: String = "A long title, über lang "
        .chars()
        .cycle()
        .take(500)
        .collect();
    let mut created = Vec::new();
    for _ in 0..60 {
        let thread_id = client.create_thread_in(project_id).await;
        client
            .ok(Request::RenameThread {
                thread_id,
                title: title.clone(),
            })
            .await;
        created.push(thread_id.0);
    }
    created.reverse();

    let caller = ToolCaller::Directory(server.project_dir.path().to_path_buf());
    let mut listed = Vec::new();
    let mut pages = 0;
    let mut cursor = json!(0);
    while !cursor.is_null() {
        let result = client
            .call_tool(
                caller.clone(),
                "agentz_thread_list",
                json!({"limit": 100, "cursor": cursor}),
            )
            .await;
        assert!(!result.is_error, "{}", result.value);
        let page = result.value.clone();
        let shown = crate::mcp_tools::call_result(result);
        let text = shown["content"][0]["text"].as_str().expect("the text");
        assert!(text.len() <= 30_000, "a page of {} bytes", text.len());
        assert_eq!(page["total"], json!(60));
        listed.extend(thread_ids(&page));
        pages += 1;
        cursor = page["nextCursor"].clone();
    }
    assert!(pages > 1, "the size cut the page");
    assert_eq!(listed, created);
}

/// Retrying a send with its `clientRequestId` sends nothing more, but the same id with another
/// message, or to another thread, is refused rather than answered as if it was sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_id_reused_for_another_message_is_refused() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let sender = client.create_thread(&server).await;
    let worker = client.create_thread(&server).await;
    let other = client.create_thread(&server).await;
    let send = |thread: ThreadId, message: &str| json!({"threadId": thread.0, "message": message, "clientRequestId": "send-1"});
    let first = client
        .tool(sender, "agentz_thread_send", send(worker, "hello"))
        .await;
    let retried = client
        .tool(sender, "agentz_thread_send", send(worker, "hello"))
        .await;
    assert_eq!(first, retried);
    for arguments in [send(worker, "something else"), send(other, "hello")] {
        let code = client
            .tool_failure(ToolCaller::Thread(sender), "agentz_thread_send", arguments)
            .await;
        assert_eq!(code, "invalid_request");
    }
}

/// A call tried again with its `clientRequestId` while the first still makes its worktree waits
/// for that one, rather than starting a second thread or task on the same prompt.
#[tokio::test(flavor = "multi_thread")]
async fn a_retry_waits_for_the_call_still_at_work() {
    use std::os::unix::fs::PermissionsExt as _;

    let Some(server) = TestServer::start() else {
        return;
    };
    let repository = server.project_dir.path();
    git(repository, &["init", "-q", "-b", "main"]).await;
    git(repository, &["config", "user.name", "Test"]).await;
    git(repository, &["config", "user.email", "test@example.com"]).await;
    std::fs::write(repository.join("README.md"), "one\n").expect("a file");
    git(repository, &["add", "."]).await;
    git(repository, &["commit", "-q", "-m", "first"]).await;
    // Checking the worktree out takes a while.
    let hook = repository.join(".git/hooks/post-checkout");
    std::fs::create_dir_all(repository.join(".git/hooks")).expect("hooks folder");
    std::fs::write(&hook, "#!/bin/sh\nsleep 0.5\n").expect("hook");
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).expect("chmod");

    let mut client = server.connect().await;
    let thread = client.create_thread(&server).await;
    client.wait_until_ready(thread).await;
    let mut retrying = server.connect().await;
    for (tool, arguments, id) in [
        (
            "agentz_thread_launch",
            json!({"clientRequestId": "one", "workspaceStrategy": {"type": "worktree"}}),
            "threadId",
        ),
        (
            "agentz_subthread_start",
            json!({
                "clientRequestId": "one",
                "task": "hello",
                "workspaceStrategy": {"type": "worktree"},
            }),
            "threadId",
        ),
    ] {
        let (first, retried) = tokio::join!(
            client.tool(thread, tool, arguments.clone()),
            retrying.tool(thread, tool, arguments.clone()),
        );
        assert!(first[id].is_u64(), "{first}");
        assert_eq!(first[id], retried[id], "{tool}");
    }
    let worktrees = git(repository, &["worktree", "list", "--porcelain"]).await;
    assert_eq!(
        worktrees.matches("worktree ").count(),
        3,
        "the checkout and one for each: {worktrees}"
    );
}

/// A page of a thread's long messages stays under what agents take in one answer, and reading
/// on from it leaves nothing out.
#[tokio::test(flavor = "multi_thread")]
async fn long_messages_are_read_over_more_pages() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let thread = client.create_thread(&server).await;
    client.wait_until_ready(thread).await;
    for letter in ["a", "b", "c"] {
        client.prompt_and_wait(thread, &letter.repeat(25_000)).await;
    }

    let mut texts = Vec::new();
    let mut pages = 0;
    let mut after = Value::Null;
    loop {
        let page = client
            .tool(
                thread,
                "agentz_thread_read",
                json!({
                    "threadId": thread.0,
                    "maxCharsPerItem": 50_000,
                    "afterPosition": after,
                }),
            )
            .await;
        assert!(
            page.to_string().len() < 70_000,
            "{}",
            page.to_string().len()
        );
        texts.extend(
            page["items"]
                .as_array()
                .expect("items")
                .iter()
                .map(|item| item["text"].as_str().expect("text").to_string()),
        );
        pages += 1;
        if page["hasMore"] == json!(false) {
            break;
        }
        after = page["nextPosition"].clone();
    }
    assert!(pages > 1, "the size cut the page");
    let sent: Vec<String> = ["a", "b", "c"]
        .iter()
        .flat_map(|letter| {
            let text = letter.repeat(25_000);
            [text.clone(), format!("Echo: {text}")]
        })
        .collect();
    assert_eq!(texts.len(), sent.len());
    assert!(texts == sent, "the messages, whole and in order");
}

/// Reading, waiting for or mentioning a thread whose agent isn't running takes what's kept of
/// it: each started the agent and waited for its session, and left it running for half an hour.
/// The helper that has its agent idle that long is built only where this runs.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_is_read_without_starting_its_agent() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let idle = client.create_thread(&server).await;
    prompt_and_wait(&mut client, idle, "max-tokens").await;
    prompt_and_wait(&mut client, idle, "hello").await;
    let reader = client.create_thread(&server).await;
    client
        .ok(Request::UnsubscribeThread(ConnectionId::Thread(idle)))
        .await;
    let is_running = async || {
        let agent = server
            .handle
            .on_server(move |server| server.agent_pid(idle));
        agent.await.is_some()
    };
    server
        .handle
        .on_server(move |server| server.idle_for(idle, Duration::from_secs(31 * 60)))
        .await;
    let deadline = tokio::time::Instant::now() + TIMEOUT;
    while is_running().await {
        assert!(tokio::time::Instant::now() < deadline, "its agent stops");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let read = client
        .tool(reader, "agentz_thread_read", json!({"threadId": idle.0}))
        .await;
    assert_eq!(read["items"][0]["createdBy"], json!("user"));
    assert_eq!(read["items"][3]["text"], json!("Echo: hello"));
    assert_eq!(read["thread"]["itemCount"], json!(5));
    let waited = client
        .tool(reader, "agentz_thread_wait", json!({"threadId": idle.0}))
        .await;
    assert_eq!(waited["lastAgentMessage"], json!("Echo: hello"));
    assert_eq!(waited["timedOut"], json!(false));

    let Response::Conversation { text, .. } = client.ok(Request::MentionedThread(idle)).await
    else {
        panic!("expected the conversation");
    };
    assert!(text.contains("Echo: hello"), "{text}");
    // How each turn ended is told too, as of a running thread.
    assert!(text.contains("status=\"truncated\""), "{text}");
    let connection = ConnectionId::Thread(reader);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: vec![PromptPart::Text("next".into()), PromptPart::Thread(idle)],
            message_id: None,
        })
        .await;
    let mention = format!("[with agentz://thread/{}]", idle.0);
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread).contains(&mention)
        })
        .await;
    assert!(!is_running().await, "its agent wasn't started");
}
