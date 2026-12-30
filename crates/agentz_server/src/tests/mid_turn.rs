//! What the user does while a turn runs (`design/composer-subthreads`, topic 4 A): picks
//! another agent for the next message, or steers a queued message into the running one, past a
//! call of agentZ's own tools that only waits.

use super::*;

fn next_agent(client: &TestClient, thread_id: ThreadId) -> Option<projects::NextAgent> {
    client
        .project_thread(thread_id)
        .and_then(|thread| thread.next_agent.clone())
}

fn switch_request(
    thread_id: ThreadId,
    account: AccountId,
    config_options: projects::ConfigValueChoices,
) -> Request {
    Request::SwitchAgent {
        thread_id,
        agent_id: AgentId::new("mock"),
        account: AccountChoice::Account(account),
        config_options,
    }
}

/// Another agent or account picked while the turn runs answers from the next message: the
/// turn goes on with the one it started on, the thread switches as it ends, and the message
/// queued meanwhile goes to the new one with what it hasn't seen. The model and effort picked
/// with it open its session. Picking the running one again drops the switch.
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_picked_while_the_turn_runs_answers_the_next_message() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client.start_waiting_turn(thread_id).await;
    let Response::AccountAdded(work) = client.ok(Request::AddAccount(AgentId::new("mock"))).await
    else {
        panic!("expected an account");
    };
    client.ok(switch_request(thread_id, work, Vec::new())).await;
    client
        .wait_until(|client| next_agent(client, thread_id).is_some())
        .await;
    assert_eq!(
        next_agent(&client, thread_id).map(|next| next.account),
        Some(Some(work))
    );
    let account = |client: &TestClient| client.project_thread(thread_id).map(|t| t.account);
    assert_eq!(account(&client), Some(Some(AccountId(1))));
    assert!(client.thread(connection).is_working());

    // The running one again: no switch.
    client
        .ok(switch_request(thread_id, AccountId(1), Vec::new()))
        .await;
    client
        .wait_until(|client| next_agent(client, thread_id).is_none())
        .await;

    let choices = vec![
        ("model".to_string(), "haiku".into()),
        ("effort".to_string(), "low".into()),
    ];
    client
        .ok(switch_request(thread_id, work, choices.clone()))
        .await;
    client
        .wait_until(|client| next_agent(client, thread_id).is_some())
        .await;
    assert_eq!(
        next_agent(&client, thread_id).map(|next| next.config_options),
        Some(choices)
    );
    client.queue(thread_id, "settings").await;
    client.answer_permission(thread_id).await;
    client
        .wait_until(|client| account(client) == Some(Some(work)))
        .await;
    assert!(next_agent(&client, thread_id).is_none());
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread).ends_with("Settings: haiku low")
        })
        .await;
}

/// A queued message steered in with Enter-again still goes to the agent whose turn it stops,
/// even after another was picked for the next message. The messages still queued behind it go
/// to the new agent once the steered message's turn has ended.
#[tokio::test(flavor = "multi_thread")]
async fn a_steered_queued_message_stays_with_the_running_agent() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client.start_waiting_turn(thread_id).await;
    let Response::AccountAdded(work) = client.ok(Request::AddAccount(AgentId::new("mock"))).await
    else {
        panic!("expected an account");
    };
    client.ok(switch_request(thread_id, work, Vec::new())).await;
    client
        .wait_until(|client| next_agent(client, thread_id).is_some())
        .await;
    client.queue(thread_id, "steered").await;
    client.queue(thread_id, "queued").await;
    client
        .wait_until(|client| client.queued_texts(thread_id).len() == 2)
        .await;
    let steered = client.thread(connection).state.queued_messages[0].id;
    client
        .ok(Request::SteerQueuedMessage {
            connection,
            id: steered,
        })
        .await;

    client
        .wait_until(|client| {
            client.user_messages(thread_id) == ["permission", "steered", "queued"]
                && !client.thread(connection).is_working()
        })
        .await;
    let turns = &client.thread(connection).state.finished_turns;
    assert!(turns.len() >= 2, "{turns:?}");
    let (last, before) = turns.split_last().expect("turns");
    assert!(
        before.iter().all(|turn| {
            turn.agent
                .as_ref()
                .is_some_and(|agent| agent.account == Some(AccountId(1)))
        }),
        "the turns before the switch: {turns:?}"
    );
    assert_eq!(
        last.agent.as_ref().and_then(|agent| agent.account),
        Some(work),
        "the queued message after the steered one: {turns:?}"
    );
    assert_eq!(
        client
            .project_thread(thread_id)
            .map(|thread| thread.account),
        Some(Some(work))
    );
}

/// A delegated subthread switches agents as any thread does: the running turn finishes with
/// the agent it started on, and the next message goes to the one picked meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_delegated_subthread_picked_mid_turn_switches_the_same_way() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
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
            !client
                .thread(connection)
                .state
                .permission_requests
                .is_empty()
        })
        .await;
    let Response::AccountAdded(work) = client.ok(Request::AddAccount(AgentId::new("mock"))).await
    else {
        panic!("expected an account");
    };

    client.ok(switch_request(child, work, Vec::new())).await;
    client
        .wait_until(|client| next_agent(client, child).is_some())
        .await;
    assert_eq!(
        client.project_thread(child).map(|thread| thread.account),
        Some(Some(AccountId(1)))
    );
    client.queue(child, "next").await;
    client.answer_permission(child).await;
    client
        .wait_until(|client| {
            client.project_thread(child).map(|thread| thread.account) == Some(Some(work))
        })
        .await;
    assert!(next_agent(&client, child).is_none());
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread).contains("Echo: next")
        })
        .await;
}

/// An agent takes a message in once its step's calls return, so one that only waits for another
/// thread gives way to it: the message waited as long as the call did, up to an hour. One the
/// agent keeps for the turn's end, as Claude does a slash command, doesn't end each wait it
/// starts again, which had it ask for the same wait over and over.
#[tokio::test(flavor = "multi_thread")]
async fn a_steered_message_ends_the_turns_wait_for_a_thread() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_ACP_V2".into(), "1".into());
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
    client.ok(Request::SubscribeSession).await;
    client.ok(Request::SetAcpV2(true)).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let busy = client.create_thread_in(project_id).await;
    client.wait_until_ready(busy).await;
    client.start_waiting_turn(busy).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    let wait = format!(
        "mcp-reported 5 agentz_thread_wait {{\"threadId\": {}}}",
        busy.0
    );
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text(&wait),
            message_id: None,
        })
        .await;
    let answers = |client: &TestClient| -> Vec<String> {
        client
            .thread(connection)
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                Entry::AgentMessage(text) if text.starts_with("MCP: ") => Some(text.to_string()),
                _ => None,
            })
            .collect()
    };
    tokio::time::timeout(
        Duration::from_millis(700),
        client.wait_until(|client| !answers(client).is_empty()),
    )
    .await
    .expect_err("it waits for the busy thread");

    steer(&mut client, thread_id, "next").await;
    tokio::time::timeout(
        Duration::from_secs(10),
        client.wait_until(|client| answers(client).len() == 3),
    )
    .await
    .expect("the waits end while the other thread works on");
    tokio::time::timeout(
        Duration::from_millis(1500),
        client.wait_until(|client| answers(client).len() > 3),
    )
    .await
    .expect_err("the message, still not taken in, ends no more waits");

    steer(&mut client, thread_id, "again").await;
    tokio::time::timeout(
        Duration::from_secs(10),
        client.wait_until(|client| {
            client.user_messages(thread_id) == [wait.as_str(), "next", "again"]
                && !client.thread(connection).is_working()
        }),
    )
    .await
    .expect("another message ends them again");
    let answers = answers(&client);
    assert_eq!(answers.len(), 5);
    for answer in answers {
        assert!(answer.contains("\"timedOut\":true"), "{answer}");
    }
    assert!(client.thread(ConnectionId::Thread(busy)).is_working());
}

/// Queues a message and steers it into the thread's turn.
async fn steer(client: &mut TestClient, thread_id: ThreadId, text: &str) {
    client.queue(thread_id, text).await;
    client
        .wait_until(|client| client.queued_texts(thread_id).len() == 1)
        .await;
    let connection = ConnectionId::Thread(thread_id);
    let id = client.thread(connection).state.queued_messages[0].id;
    client
        .ok(Request::SteerQueuedMessage { connection, id })
        .await;
}
