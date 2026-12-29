//! Reverting a thread's changes and undoing that through the catalog.

use agentz_protocol::thread::SetupKind;

use super::*;

/// Runs the tool, allowing its card, and returns what it answered.
async fn allowed(
    client: &mut TestClient,
    user: &mut TestClient,
    (thread_id, caller): (ThreadId, ToolCaller),
    name: &str,
    arguments: Value,
) -> (ToolResult, String) {
    let id = call_started(client, caller, name, arguments).await;
    let connection = ConnectionId::Thread(thread_id);
    let card_id = wait_for_card(user, connection).await;
    let summary = user
        .thread(connection)
        .state
        .setup_cards
        .iter()
        .find(|card| card.id == card_id)
        .and_then(|card| match &card.kind {
            SetupKind::Confirm { title, .. } => Some(title.clone()),
            _ => None,
        })
        .expect("the card's title");
    user.ok(Request::AnswerSetupCard {
        thread_id,
        id: card_id,
        answer: SetupAnswer::Allow,
    })
    .await;
    (call_answered(client, id).await, summary)
}

/// A revert and its undo answer that they worked: an agent told they failed tries again, which
/// reverts the turn before too and drops the first one's undo.
#[tokio::test(flavor = "multi_thread")]
async fn a_revert_and_its_undo_answer_that_they_worked() {
    let Some(server) = catalog_server() else {
        return;
    };
    make_repository(server.project_dir.path(), &[]).await;
    let mut client = server.connect().await;
    follow_threads(&mut client).await;
    let caller_thread = client.create_thread(&server).await;
    let caller = tool_token(&server, caller_thread).await;
    let project_id = client
        .project_thread(caller_thread)
        .map(|thread| thread.project_id)
        .expect("its project");
    let Response::ThreadCreated(thread_id) = client
        .ok(Request::CreateThread {
            project_id,
            agent_id: AgentId::new("mock"),
            workspace: WorkspaceChoice::New {
                kind: WorkspaceKind::Worktree,
                base: None,
                branch: Some("reverted".into()),
            },
            account: Default::default(),
            config_options: Vec::new(),
        })
        .await
    else {
        panic!("expected a thread");
    };
    client.wait_until_ready(thread_id).await;
    client.prompt_and_wait(thread_id, "write a.txt hi").await;
    client.prompt_and_wait(thread_id, "write b.txt bye").await;
    let worktree = client
        .project_thread(thread_id)
        .and_then(|thread| thread.workspace.clone())
        .expect("the thread works in a worktree");

    let mut user = server.connect().await;
    user.subscribe_thread(ConnectionId::Thread(caller_thread))
        .await;
    let (reverted, summary) = allowed(
        &mut client,
        &mut user,
        (caller_thread, caller.clone()),
        "agentz_thread_restore",
        json!({"threadId": thread_id.0, "scope": "latest_turn"}),
    )
    .await;
    assert!(!reverted.is_error, "{}", reverted.value);
    assert!(reverted.value["activityId"].is_u64(), "{}", reverted.value);
    assert!(summary.contains("latest turn"), "{summary}");
    assert!(worktree.join("a.txt").exists());
    assert!(!worktree.join("b.txt").exists());

    let undone = client
        .call_tool(
            caller,
            "agentz_thread_undo_revert",
            json!({"threadId": thread_id.0}),
        )
        .await;
    assert!(!undone.is_error, "{}", undone.value);
    assert!(worktree.join("b.txt").exists());
}
