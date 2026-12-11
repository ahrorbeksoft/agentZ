//! What can't change while a turn runs: the thread's agent. A switch is between turns again,
//! in a subthread as in any other thread.

use super::*;

/// Switching to another account is refused while the turn runs, and works once it has ended.
#[tokio::test(flavor = "multi_thread")]
async fn switching_agents_is_between_turns() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread_id).await;
    client.start_waiting_turn(thread_id).await;
    let Response::AccountAdded(work) = client.ok(Request::AddAccount(AgentId::new("mock"))).await
    else {
        panic!("expected an account");
    };
    let switch = || Request::SwitchAgent {
        thread_id,
        agent_id: AgentId::new("mock"),
        account: AccountChoice::Account(work),
    };

    let error = client
        .request(switch())
        .await
        .expect_err("the turn is running");
    assert!(
        error.message.contains("stop it or wait"),
        "{}",
        error.message
    );
    let account = |client: &TestClient| {
        client
            .project_thread(thread_id)
            .map(|thread| thread.account)
    };
    assert_eq!(account(&client), Some(Some(AccountId(1))));

    client.answer_permission(thread_id).await;
    client
        .wait_until(|client| !client.thread(ConnectionId::Thread(thread_id)).is_working())
        .await;
    client.ok(switch()).await;
    client
        .wait_until(|client| account(client) == Some(Some(work)))
        .await;
}

/// A delegated subthread switches agents as any thread does: not while its turn runs, and
/// once it has ended.
#[tokio::test(flavor = "multi_thread")]
async fn a_subthread_switches_agents_between_turns() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;
    let delegated = client
        .tool(parent, "delegate_task", json!({"task": "permission"}))
        .await;
    let child = ThreadId(delegated["taskId"].as_u64().expect("taskId"));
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
    let switch = || Request::SwitchAgent {
        thread_id: child,
        agent_id: AgentId::new("mock"),
        account: AccountChoice::Account(work),
    };

    let error = client
        .request(switch())
        .await
        .expect_err("the subthread's turn is running");
    assert!(
        error.message.contains("stop it or wait"),
        "{}",
        error.message
    );

    client.answer_permission(child).await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    client.ok(switch()).await;
    client
        .wait_until(|client| {
            client.project_thread(child).map(|thread| thread.account) == Some(Some(work))
        })
        .await;
}
