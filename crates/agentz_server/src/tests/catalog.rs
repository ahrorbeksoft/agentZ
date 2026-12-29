//! The setup catalog's tools: `agentz_tool_search`, `agentz_tool_call` and the actions they
//! name — the credential they take, the cards they raise for the user, and what they refuse.

use agentz_protocol::thread::SetupAnswer;

use super::*;

mod activity;
mod always_allowed;
mod app_calls;
mod asked_secrets;
mod interactive;
mod mappings;
mod reverts;

/// A server whose agents get agentZ's tools: the mock agent and an agent-control descriptor
/// (its bridge and socket are never used: the calls here run as the session's own).
fn catalog_server() -> Option<TestServer> {
    catalog_server_with(tempfile::tempdir().expect("temp dir"), mock_agent()?)
}

fn catalog_server_with(data_dir: tempfile::TempDir, command: AgentCommand) -> Option<TestServer> {
    let control = crate::AgentControl {
        executable: PathBuf::from("/bin/false"),
        socket: data_dir.path().join("server.sock"),
    };
    TestServer::start_with_control(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        Some(control),
    )
}

/// The credential the thread's agent holds, once it has one.
async fn tool_token(server: &TestServer, thread_id: ThreadId) -> ToolCaller {
    for _ in 0..100 {
        if let Some(token) = server
            .handle
            .on_server(move |server| server.tool_token(thread_id))
            .await
        {
            return ToolCaller::Session(token);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the thread's agent never held a credential");
}

/// Sends `Request::CallTool` and returns its id, for calls a card's answer holds.
async fn call_started(
    client: &mut TestClient,
    caller: ToolCaller,
    name: &str,
    arguments: Value,
) -> u64 {
    let id = client.next_id;
    client.next_id += 1;
    write_message(
        &mut client.writer,
        &ClientMessage::Request {
            id,
            request: Request::CallTool {
                caller,
                name: name.into(),
                arguments,
            },
        },
    )
    .await
    .expect("request");
    id
}

/// The response of a call sent with [`call_started`], reading events until it comes.
async fn call_answered(client: &mut TestClient, id: u64) -> ToolResult {
    tokio::time::timeout(TIMEOUT, async {
        loop {
            match client.next_message().await {
                ServerMessage::Response { id: answer, result } if answer == id => {
                    match result.expect("the call's response") {
                        Response::ToolResult(result) => return result,
                        response => panic!("unexpected response: {response:?}"),
                    }
                }
                ServerMessage::Event(event) => client.apply(event),
                message => panic!("unexpected message: {message:?}"),
            }
        }
    })
    .await
    .expect("the call was answered")
}

/// Follows the machine's threads, whose statuses the sidebar shows.
async fn follow_threads(client: &mut TestClient) {
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
}

/// The one open card on the thread, once there is one.
async fn wait_for_card(client: &mut TestClient, connection: ConnectionId) -> u64 {
    client
        .wait_until(|client| {
            client
                .thread(connection)
                .state
                .setup_cards
                .iter()
                .any(|card| card.outcome.is_none())
        })
        .await;
    client
        .thread(connection)
        .state
        .setup_cards
        .iter()
        .find(|card| card.outcome.is_none())
        .expect("an open card")
        .id
}

/// `agentz_tool_search` finds the catalog's tools by name and description tokens, never returns
/// the wrappers themselves, and keeps its answer to 10 tools and its byte budget.
#[tokio::test(flavor = "multi_thread")]
async fn tool_search_finds_the_catalogs_tools() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;

    let found = client
        .call_tool(
            caller.clone(),
            "agentz_tool_search",
            json!({"query": "install agent"}),
        )
        .await;
    assert!(!found.is_error, "{}", found.value);
    let tools = found.value["tools"].as_array().expect("tools");
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert!(names.contains(&"agentz_agent_install"), "{names:?}");
    assert!(names.contains(&"agentz_agent_list"), "{names:?}");
    assert!(
        !names.contains(&"agentz_tool_search") && !names.contains(&"agentz_tool_call"),
        "{names:?}"
    );
    for tool in tools {
        assert!(tool["inputSchema"].is_object(), "{tool}");
    }

    // Its answer is capped and within budget however much matches.
    let found = client
        .call_tool(
            caller.clone(),
            "agentz_tool_search",
            json!({"query": "agentz"}),
        )
        .await;
    let tools = found.value["tools"].as_array().expect("tools");
    assert!(tools.len() <= 10);
    assert!(serde_json::to_string(&found.value).expect("JSON").len() <= 8_000);

    // The query is required, with the schema for the failure.
    let failure = client
        .call_tool(caller.clone(), "agentz_tool_search", json!({}))
        .await;
    assert!(failure.is_error);
    assert_eq!(failure.value["code"], json!("invalid_request"));
    assert!(failure.value["inputSchema"].is_object());
}

/// Reads answer any caller; a change takes the session's credential and a top-level thread —
/// a tokenless call and a delegated task's credential are both refused, by name and through
/// `agentz_tool_call`.
#[tokio::test(flavor = "multi_thread")]
async fn changes_take_the_sessions_credential_and_a_top_level_thread() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let create = json!({"name": "the-skill", "description": "What it does", "body": "Do it"});

    // Reads answer a caller with no credential.
    let skills = client.tool(thread_id, "agentz_skill_list", json!({})).await;
    assert_eq!(skills["skills"], json!([]));
    // A change doesn't, by the action's name or through the wrapper.
    for name in ["agentz_skill_create", "agentz_tool_call"] {
        let arguments = if name == "agentz_tool_call" {
            json!({"name": "agentz_skill_create", "arguments": create})
        } else {
            create.clone()
        };
        assert_eq!(
            client
                .tool_failure(ToolCaller::Thread(thread_id), name, arguments)
                .await,
            "capability_denied"
        );
    }
    // With it, the change runs.
    let created = client
        .call_tool(caller.clone(), "agentz_skill_create", create.clone())
        .await;
    assert!(!created.is_error, "{}", created.value);
    assert_eq!(created.value["created"], json!("the-skill"));

    // A delegated task's own credential changes nothing: only top-level threads do.
    let delegated = client
        .tool(
            thread_id,
            "delegate_task",
            json!({"task": "a delegated task"}),
        )
        .await;
    let task_id = task_id(&delegated);
    let task_caller = tool_token(&server, task_id).await;
    let denied = client
        .call_tool(task_caller, "agentz_skill_create", create)
        .await;
    assert!(denied.is_error);
    assert_eq!(denied.value["code"], json!("capability_denied"));
    assert!(
        denied.value["message"]
            .as_str()
            .unwrap_or_default()
            .contains("top-level"),
        "{}",
        denied.value["message"]
    );
}

/// The wrapper's `arguments` are checked against the action's schema: a missing field names it
/// and carries the schema, and secret-looking values and `{"ask": true}` secret fields are
/// refused, without repeating the secret.
#[tokio::test(flavor = "multi_thread")]
async fn arguments_are_checked_and_secrets_refused() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;

    let failure = client
        .call_tool(
            caller.clone(),
            "agentz_tool_call",
            json!({"name": "agentz_skill_create", "arguments": {"name": "the-skill"}}),
        )
        .await;
    assert!(failure.is_error);
    assert_eq!(failure.value["code"], json!("invalid_request"));
    assert!(
        failure.value["message"]
            .as_str()
            .unwrap_or_default()
            .contains("description is required"),
        "{}",
        failure.value["message"]
    );
    assert!(failure.value["inputSchema"].is_object());

    // A key-shaped value in a secret-named field, and a secret field asking for a card.
    for arguments in [
        json!({"name": "the-skill", "description": "d", "body": "b",
               "apiKey": "sk-0123456789abcdef0123456789"}),
        json!({"name": "the-skill", "description": "d", "body": "b",
               "token": {"ask": true}}),
    ] {
        let failure = client
            .call_tool(
                caller.clone(),
                "agentz_tool_call",
                json!({"name": "agentz_skill_create", "arguments": arguments}),
            )
            .await;
        assert!(failure.is_error, "{}", failure.value);
        assert_eq!(failure.value["code"], json!("capability_denied"));
        assert!(
            failure.value["message"]
                .as_str()
                .unwrap_or_default()
                .contains("Settings"),
            "{}",
            failure.value["message"]
        );
        assert!(
            !failure.value.to_string().contains("0123456789"),
            "{}",
            failure.value
        );
    }

    // The wrappers can't name themselves.
    let failure = client
        .call_tool(
            caller.clone(),
            "agentz_tool_call",
            json!({"name": "agentz_tool_search", "arguments": {"query": "x"}}),
        )
        .await;
    assert!(failure.is_error);
    assert_eq!(failure.value["code"], json!("invalid_request"));
}

/// `Asks` actions raise the user's card, which waits for an approval as a permission does:
/// `Allow` runs the change, the call waiting on the card gets its answer, and the card folds to
/// the outcome.
#[tokio::test(flavor = "multi_thread")]
async fn the_cards_allow_runs_the_change() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    client
        .call_tool(
            caller.clone(),
            "agentz_skill_create",
            json!({"name": "the-skill", "description": "d", "body": "b"}),
        )
        .await;

    let mut user = server.connect().await;
    follow_threads(&mut user).await;
    let connection = ConnectionId::Thread(thread_id);
    user.subscribe_thread(connection).await;
    let id = call_started(
        &mut client,
        caller.clone(),
        "agentz_tool_call",
        json!({"name": "agentz_skill_delete", "arguments": {"name": "the-skill"}}),
    )
    .await;
    let card_id = wait_for_card(&mut user, connection).await;
    let is_pending_approval = move |client: &TestClient| {
        client.projects.as_ref().is_some_and(|projects| {
            projects.blocked_threads.contains(&thread_id)
                && !projects.awaiting_input_threads.contains(&thread_id)
        })
    };
    user.wait_until(is_pending_approval).await;
    // Agents read the same of it.
    let read = user
        .call_tool(
            caller.clone(),
            "agentz_thread_read",
            json!({"threadId": thread_id.0}),
        )
        .await;
    let read = &read.value["thread"];
    assert_eq!(read["status"], json!("waiting_for_approval"), "{read}");
    assert_eq!(read["pendingApprovalCount"], json!(1), "{read}");
    user.ok(Request::AnswerSetupCard {
        thread_id,
        id: card_id,
        answer: SetupAnswer::Allow,
    })
    .await;
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);
    assert_eq!(result.value["deleted"], json!("the-skill"));
    user.wait_until(move |client| !is_pending_approval(client))
        .await;
    user.wait_until(|client| {
        client
            .thread(connection)
            .state
            .setup_cards
            .iter()
            .any(|card| card.outcome.as_deref() == Some("You allowed it"))
    })
    .await;
    let skills = client
        .call_tool(caller.clone(), "agentz_skill_list", json!({}))
        .await;
    assert_eq!(skills.value["skills"], json!([]));
}

/// A declined card folds, refuses a retry of the same tool on the same target at once, and
/// stands until the thread's next real user message.
#[tokio::test(flavor = "multi_thread")]
async fn a_declined_card_refuses_a_retry_until_the_user_speaks() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    client
        .call_tool(
            caller.clone(),
            "agentz_skill_create",
            json!({"name": "the-skill", "description": "d", "body": "b"}),
        )
        .await;
    client
        .call_tool(
            caller.clone(),
            "agentz_skill_create",
            json!({"name": "other-skill", "description": "d", "body": "b"}),
        )
        .await;

    let mut user = server.connect().await;
    let connection = ConnectionId::Thread(thread_id);
    user.subscribe_thread(connection).await;
    let id = call_started(
        &mut client,
        caller.clone(),
        "agentz_skill_delete",
        json!({"name": "the-skill"}),
    )
    .await;
    let card_id = wait_for_card(&mut user, connection).await;
    user.ok(Request::AnswerSetupCard {
        thread_id,
        id: card_id,
        answer: SetupAnswer::Deny,
    })
    .await;
    let result = call_answered(&mut client, id).await;
    assert!(result.is_error);
    assert_eq!(result.value["code"], json!("user_declined"));

    // A retry is refused without another card; the same tool on another target isn't.
    let id = call_started(
        &mut client,
        caller.clone(),
        "agentz_skill_delete",
        json!({"name": "the-skill"}),
    )
    .await;
    let result = call_answered(&mut client, id).await;
    assert!(result.is_error);
    assert_eq!(result.value["code"], json!("user_declined"));
    assert_eq!(
        user.thread(connection).state.setup_cards.len(),
        1,
        "no second card"
    );
    let id = call_started(
        &mut client,
        caller.clone(),
        "agentz_skill_delete",
        json!({"name": "other-skill"}),
    )
    .await;
    wait_for_card(&mut user, connection).await;
    // The declined target's folded card and the new one are both there.
    assert_eq!(user.thread(connection).state.setup_cards.len(), 2);
    let open_card = wait_for_card(&mut user, connection).await;
    user.ok(Request::AnswerSetupCard {
        thread_id,
        id: open_card,
        answer: SetupAnswer::NotNow,
    })
    .await;
    call_answered(&mut client, id).await;

    // The user speaking releases the refusal.
    user.ok(Request::Prompt {
        connection,
        prompt: PromptPart::text("go ahead and delete it"),
        message_id: None,
    })
    .await;
    let id = call_started(
        &mut client,
        caller.clone(),
        "agentz_skill_delete",
        json!({"name": "the-skill"}),
    )
    .await;
    let card_id = wait_for_card(&mut user, connection).await;
    user.ok(Request::AnswerSetupCard {
        thread_id,
        id: card_id,
        answer: SetupAnswer::Allow,
    })
    .await;
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);
    assert_eq!(result.value["deleted"], json!("the-skill"));
}

/// A call stops waiting on its card after the wait is up: it gets `waiting_for_user`, and a
/// later answer's result reaches the thread as a task notice, which starts its next turn.
#[tokio::test(flavor = "multi_thread")]
async fn an_unanswered_card_times_the_call_out_then_wakes_the_thread() {
    let Some(server) = catalog_server() else {
        return;
    };
    server
        .handle
        .on_server(|server| {
            server.set_setup_times(Duration::from_millis(100), Duration::from_secs(60));
        })
        .await;
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    client
        .call_tool(
            caller.clone(),
            "agentz_skill_create",
            json!({"name": "the-skill", "description": "d", "body": "b"}),
        )
        .await;

    let mut user = server.connect().await;
    let connection = ConnectionId::Thread(thread_id);
    user.subscribe_thread(connection).await;
    let id = call_started(
        &mut client,
        caller.clone(),
        "agentz_skill_delete",
        json!({"name": "the-skill"}),
    )
    .await;
    let card_id = wait_for_card(&mut user, connection).await;
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);
    assert_eq!(result.value["status"], json!("waiting_for_user"));
    assert_eq!(result.value["cardId"], json!(card_id));

    // The card outlives the call: answering it runs the change and tells the thread.
    user.ok(Request::AnswerSetupCard {
        thread_id,
        id: card_id,
        answer: SetupAnswer::Allow,
    })
    .await;
    user.wait_until(|client| {
        client
            .thread(connection)
            .entries
            .iter()
            .enumerate()
            .any(|(index, entry)| {
                matches!(entry, Entry::UserMessage(text)
                    if text.contains("The card you were waiting on")
                        && client.thread(connection).is_task_notice(index))
            })
    })
    .await;
    // The notice woke the mock, whose echo of it ended the turn it started.
    user.wait_until(|client| {
        client.thread(connection).entries.iter().any(|entry| {
            matches!(entry, Entry::AgentMessage(text)
                    if text.contains("The card you were waiting on"))
        })
    })
    .await;
    let skills = client
        .call_tool(caller.clone(), "agentz_skill_list", json!({}))
        .await;
    assert_eq!(skills.value["skills"], json!([]));
}

/// A card its thread's user can't see any more is dropped, and its action never runs: the same
/// ask gets a card they see, rather than being told to wait for that one. The conversation
/// started over without it (an edited message), or the thread was archived, which hears nothing
/// of it either: that would start a turn in a thread put away.
#[tokio::test(flavor = "multi_thread")]
async fn a_card_nobody_sees_any_more_is_dropped() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    let mut user = server.connect().await;
    user.subscribe_thread(connection).await;
    user.wait_until_ready(thread_id).await;
    user.prompt_and_wait(thread_id, "hello").await;
    let ask = async |client: &mut TestClient, user: &mut TestClient| {
        let caller = tool_token(&server, thread_id).await;
        client
            .call_tool(
                caller.clone(),
                "agentz_skill_create",
                json!({"name": "the-skill", "description": "d", "body": "b"}),
            )
            .await;
        let id = call_started(
            client,
            caller,
            "agentz_skill_delete",
            json!({"name": "the-skill"}),
        )
        .await;
        (id, wait_for_card(user, connection).await)
    };
    let (call, first) = ask(&mut client, &mut user).await;
    user.ok(Request::EditMessage {
        thread_id,
        entry: 0,
        prompt: PromptPart::text("hello again"),
        put_files_back: false,
    })
    .await;
    user.wait_until(|user| {
        user.user_messages(thread_id) == ["hello again"] && !user.thread(connection).is_working()
    })
    .await;
    assert!(user.thread(connection).state.setup_cards.is_empty());
    let result = call_answered(&mut client, call).await;
    assert!(result.is_error, "{}", result.value);
    user.request(Request::AnswerSetupCard {
        thread_id,
        id: first,
        answer: SetupAnswer::Allow,
    })
    .await
    .expect_err("the card is gone");

    let (call, second) = ask(&mut client, &mut user).await;
    assert_ne!(first, second);
    user.ok(Request::ArchiveThread(thread_id)).await;
    let result = call_answered(&mut client, call).await;
    assert!(result.is_error, "{}", result.value);
    user.wait_until(|user| {
        let cards = &user.thread(connection).state.setup_cards;
        cards[0].outcome.as_deref() == Some("Not answered")
    })
    .await;
    assert_eq!(user.user_messages(thread_id), ["hello again"]);
    let caller = tool_token(&server, thread_id).await;
    let skills = client
        .call_tool(caller, "agentz_skill_list", json!({}))
        .await;
    assert_eq!(skills.value["skills"].as_array().map(Vec::len), Some(1));
}

/// The catalog's callers resolve to the session's thread: the mock agent's calls on its
/// MCP-over-ACP connection hold the credential and change agentZ.
#[tokio::test(flavor = "multi_thread")]
async fn agents_reach_the_catalog_on_their_acp_connection() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_MCP_ACP".into(), "1".into());
    let data_dir = tempfile::tempdir().expect("temp dir");
    let control = crate::AgentControl {
        // Never run: the agent takes the tools on its ACP connection.
        executable: PathBuf::from("/bin/false"),
        socket: data_dir.path().join("server.sock"),
    };
    let Some(server) = TestServer::start_with_control(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        Some(control),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;

    let found = prompt_answer(
        &mut client,
        connection,
        r#"mcp agentz_tool_search {"query": "skill"}"#,
    )
    .await;
    let found: Value = serde_json::from_str(&found).expect("a tool result");
    let names: Vec<&str> = found["tools"]
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter_map(|tool| tool["name"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert!(names.contains(&"agentz_skill_list"), "{names:?}");

    let created = prompt_answer(
        &mut client,
        connection,
        r#"mcp agentz_tool_call {"name": "agentz_skill_create", "arguments": {"name": "mock-made", "description": "What it does", "body": "Do it"}}"#,
    )
    .await;
    let created: Value = serde_json::from_str(&created).expect("a tool result");
    assert_eq!(created["created"], json!("mock-made"), "{created}");

    let listed = prompt_answer(&mut client, connection, "mcp agentz_skill_list").await;
    let listed: Value = serde_json::from_str(&listed).expect("a tool result");
    assert!(
        listed["skills"]
            .as_array()
            .is_some_and(|skills| skills.iter().any(|skill| skill["name"] == "mock-made")),
        "{listed}"
    );
}

/// Sends the prompt and waits for the agent's answer to it, with the `MCP: ` prefix off.
async fn prompt_answer(client: &mut TestClient, connection: ConnectionId, prompt: &str) -> String {
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text(prompt),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && matches!(
                    thread.entries(),
                    [.., Entry::UserMessage(sent), Entry::AgentMessage(_)] if sent == prompt
                )
        })
        .await;
    let answer = client
        .thread(connection)
        .entries()
        .last()
        .and_then(|entry| match entry {
            Entry::AgentMessage(answer) => Some(answer.clone()),
            _ => None,
        })
        .expect("an answer");
    answer
        .strip_prefix("MCP: ")
        .unwrap_or_else(|| panic!("not a tool result: {answer}"))
        .to_string()
}

/// Removing a workspace through the catalog answers how the removal went: allowed, a linked
/// worktree goes and the call says so, rather than failing on the removal's own response.
#[tokio::test(flavor = "multi_thread")]
async fn removing_a_workspace_answers_removed() {
    let Some(server) = catalog_server() else {
        return;
    };
    let repository = server.project_dir.path();
    make_repository(repository, &[("README.md", "one\n")]).await;
    let outside = tempfile::tempdir().expect("tempdir");
    let linked = outside.path().join("linked");
    git(
        repository,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "linked",
            &linked.to_string_lossy(),
        ],
    )
    .await;

    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let mut user = server.connect().await;
    let connection = ConnectionId::Thread(thread_id);
    user.subscribe_thread(connection).await;
    let id = call_started(
        &mut client,
        caller,
        "agentz_workspace_remove",
        json!({"path": linked.to_string_lossy()}),
    )
    .await;
    let card_id = wait_for_card(&mut user, connection).await;
    user.ok(Request::AnswerSetupCard {
        thread_id,
        id: card_id,
        answer: SetupAnswer::Allow,
    })
    .await;
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);
    assert_eq!(result.value["removed"], json!(true));
    assert!(!linked.exists());
}

/// A message another thread's agent edited is marked as that agent's, so a card's "You asked"
/// quotes the user's own last one.
#[tokio::test(flavor = "multi_thread")]
async fn a_card_quotes_the_user_and_not_an_agents_edit() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let editor = client.create_thread(&server).await;
    let caller = tool_token(&server, editor).await;
    client
        .call_tool(
            caller.clone(),
            "agentz_skill_create",
            json!({"name": "the-skill", "description": "d", "body": "b"}),
        )
        .await;
    let edited = client.create_thread(&server).await;
    client.wait_until_ready(edited).await;
    client.prompt_and_wait(edited, "hello").await;
    client.prompt_and_wait(edited, "second").await;
    let connection = ConnectionId::Thread(edited);
    let entry = client
        .thread(connection)
        .entries()
        .iter()
        .position(|entry| matches!(entry, Entry::UserMessage(text) if text == "second"))
        .expect("the message");

    let mut asking = server.connect().await;
    let result = asking
        .call_tool(
            caller,
            "agentz_thread_edit",
            json!({"threadId": edited.0, "entry": entry, "prompt": "third"}),
        )
        .await;
    assert!(!result.is_error, "{}", result.value);
    client
        .wait_until(|client| {
            client.user_messages(edited) == ["hello", "third"]
                && !client.thread(connection).is_working()
                && client.thread(connection).prompt_sender(entry)
                    == Some(ThreadCreator::Thread(editor))
        })
        .await;

    let caller = tool_token(&server, edited).await;
    call_started(
        &mut asking,
        caller,
        "agentz_skill_delete",
        json!({"name": "the-skill"}),
    )
    .await;
    wait_for_card(&mut client, connection).await;
    let cards = &client.thread(connection).state.setup_cards;
    assert_eq!(cards.last().expect("the card").because, "hello");
}

/// The user can edit their message again after an agent did, and it's theirs then; one an
/// agent sent stays as sent.
#[tokio::test(flavor = "multi_thread")]
async fn the_user_edits_a_message_an_agent_edited() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let editor = client.create_thread(&server).await;
    let edited = client.create_thread(&server).await;
    client.wait_until_ready(edited).await;
    client.prompt_and_wait(edited, "hello").await;
    let connection = ConnectionId::Thread(edited);
    let mut asking = server.connect().await;
    let mut change = async |tool: &str, arguments: serde_json::Value, last: &str| {
        let caller = tool_token(&server, editor).await;
        let result = asking.call_tool(caller, tool, arguments).await;
        assert!(!result.is_error, "{}", result.value);
        client
            .wait_until(|client| {
                let thread = client.thread(connection);
                client
                    .user_messages(edited)
                    .last()
                    .is_some_and(|text| text == last)
                    && !thread.is_working()
            })
            .await;
    };
    change(
        "agentz_thread_edit",
        json!({"threadId": edited.0, "entry": 0, "prompt": "by the agent"}),
        "by the agent",
    )
    .await;
    change(
        "agentz_thread_send",
        json!({"threadId": edited.0, "message": "sent by the agent"}),
        "sent by the agent",
    )
    .await;
    // In a fork the message is as much theirs, and the one an agent sent as little.
    let end = client.thread(connection).entries().len();
    let Response::ThreadCreated(fork) = client
        .ok(Request::ForkThread {
            thread_id: edited,
            entry: end - 1,
        })
        .await
    else {
        panic!("expected a thread");
    };
    let forked = ConnectionId::Thread(fork);
    client.subscribe_thread(forked).await;
    client
        .wait_until(|client| client.user_messages(fork).len() == 2)
        .await;
    let edit_in = |thread_id, entry, text: &str| Request::EditMessage {
        thread_id,
        entry,
        prompt: PromptPart::text(text),
        put_files_back: false,
    };
    let edit = |entry, text: &str| edit_in(edited, entry, text);
    let sent = client
        .thread(connection)
        .entries()
        .iter()
        .rposition(|entry| matches!(entry, Entry::UserMessage(_)))
        .expect("the sent message");
    let refused = client.request(edit(sent, "no")).await;
    assert!(refused.is_err(), "{refused:?}");

    let refused = client.request(edit_in(fork, sent, "no")).await;
    assert!(refused.is_err(), "{refused:?}");
    client.ok(edit_in(fork, 0, "mine in the fork")).await;
    client
        .wait_until(|client| {
            client.user_messages(fork) == ["mine in the fork"]
                && !client.thread(forked).is_working()
                && client.thread(forked).prompt_sender(0).is_none()
        })
        .await;

    client.ok(edit(0, "mine again")).await;
    client
        .wait_until(|client| {
            client.user_messages(edited) == ["mine again"]
                && !client.thread(connection).is_working()
                && client.thread(connection).prompt_sender(0).is_none()
        })
        .await;
}
