//! What the user does while a turn runs (`design/composer-subthreads`, topics 2 to 4): a
//! message steered into it or queued behind it, a queued message edited in its place, and
//! another agent picked for the next message.

use super::*;

/// The composer's Steer goes into the turn for an agent that takes messages mid-turn (ACP v2),
/// and joins the queue for one that doesn't.
#[tokio::test(flavor = "multi_thread")]
async fn a_steered_message_goes_into_the_turn_or_the_queue() {
    for v2 in [true, false] {
        let Some(mut command) = mock_agent() else {
            return;
        };
        if v2 {
            command.env.insert("MOCK_ACP_V2".into(), "1".into());
        }
        let Some(server) = TestServer::start_with_agent(
            tempfile::tempdir().expect("temp dir"),
            tempfile::tempdir().expect("temp dir"),
            command,
        ) else {
            return;
        };
        let mut client = server.connect().await;
        client.ok(Request::SetAcpV2(v2)).await;
        let project_id = client.add_project(server.project_dir.path()).await;
        let thread_id = client.create_thread_in(project_id).await;
        let connection = ConnectionId::Thread(thread_id);
        client.wait_until_ready(thread_id).await;
        client.start_waiting_turn(thread_id).await;
        client
            .ok(Request::SteerMessage {
                connection,
                prompt: PromptPart::text("use tabs"),
            })
            .await;
        let state = &client.thread(connection).state;
        if v2 {
            assert!(state.queued_messages.is_empty());
            assert_eq!(state.steering_messages.len(), 1);
        } else {
            assert_eq!(client.queued_texts(thread_id), ["use tabs"]);
            assert!(state.steering_messages.is_empty());
        }
        client.answer_permission(thread_id).await;
        client
            .wait_until(|client| {
                client.user_messages(thread_id) == ["permission", "use tabs"]
                    && !client.thread(connection).is_working()
            })
            .await;
    }
}

/// An edited queued message keeps its place in the queue (t3code's queued run edit), and one
/// that has gone can't be edited.
#[tokio::test(flavor = "multi_thread")]
async fn an_edited_queued_message_keeps_its_place() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client.start_waiting_turn(thread_id).await;
    client.queue(thread_id, "first").await;
    client.queue(thread_id, "second").await;
    client
        .wait_until(|client| client.queued_texts(thread_id).len() == 2)
        .await;
    let first = client.thread(connection).state.queued_messages[0].id;
    client
        .ok(Request::UpdateQueuedMessage {
            connection,
            id: first,
            prompt: PromptPart::text("first, edited"),
        })
        .await;
    assert_eq!(client.queued_texts(thread_id), ["first, edited", "second"]);
    assert_eq!(client.thread(connection).state.queued_messages[0].id, first);

    client.answer_permission(thread_id).await;
    client
        .wait_until(|client| client.queued_texts(thread_id).len() < 2)
        .await;
    let error = client
        .request(Request::UpdateQueuedMessage {
            connection,
            id: first,
            prompt: PromptPart::text("too late"),
        })
        .await
        .expect_err("it was sent");
    assert!(error.message.contains("already sent"), "{}", error.message);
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
    let switch = |account, config_options| Request::SwitchAgent {
        thread_id,
        agent_id: AgentId::new("mock"),
        account: AccountChoice::Account(account),
        config_options,
    };
    let next_agent = |client: &TestClient| {
        client
            .project_thread(thread_id)
            .and_then(|thread| thread.next_agent.clone())
    };
    client.ok(switch(work, Vec::new())).await;
    client
        .wait_until(|client| next_agent(client).is_some())
        .await;
    assert_eq!(
        next_agent(&client).map(|next| next.account),
        Some(Some(work))
    );
    let account = |client: &TestClient| client.project_thread(thread_id).map(|t| t.account);
    assert_eq!(account(&client), Some(Some(AccountId(1))));
    assert!(client.thread(connection).is_working());

    // The running one again: no switch.
    client.ok(switch(AccountId(1), Vec::new())).await;
    client
        .wait_until(|client| next_agent(client).is_none())
        .await;

    let choices = vec![
        ("model".to_string(), "haiku".to_string()),
        ("effort".to_string(), "low".to_string()),
    ];
    client.ok(switch(work, choices.clone())).await;
    client
        .wait_until(|client| next_agent(client).is_some())
        .await;
    assert_eq!(
        next_agent(&client).map(|next| next.config_options),
        Some(choices)
    );
    client.queue(thread_id, "settings").await;
    client.answer_permission(thread_id).await;
    client
        .wait_until(|client| account(client) == Some(Some(work)))
        .await;
    assert!(next_agent(&client).is_none());
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread).ends_with("Settings: haiku low")
        })
        .await;
}
