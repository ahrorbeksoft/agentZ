//! What threads ask in a mode that approves everything, allowed without the user, and turns that
//! stop at an action Claude Code blocked by itself.

use super::*;

/// A client that hears of the projects, whose threads say how they stand.
async fn connect_to_session(server: &TestServer) -> TestClient {
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected the session");
    };
    client.projects = Some(session.projects);
    client
}

/// Approve everything in Bypass permissions holds for a running thread at once: what it asks
/// there is allowed, and the thread never waits for an approval.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_in_bypass_is_allowed_with_nothing_to_answer() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    // As a Claude Agent whose Claude Code runs behind the proxy, which refuses dangerous deletes.
    command.env.insert(
        agent_thread::REMOVAL_CHECK_VARIABLE.into(),
        "approve-in-bypass.json".into(),
    );
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = connect_to_session(&server).await;
    let thread_id = client.create_thread(&server).await;
    client.wait_until_ready(thread_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.ok(Request::SetApproveInBypass(true)).await;
    client
        .ok(Request::SetConfigOption {
            connection,
            config_id: acp::SessionConfigId::new("mode"),
            value: acp::SessionConfigOptionValue::value_id("bypassPermissions"),
        })
        .await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("run-tests"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            assert!(thread.state.permission_requests.is_empty());
            let projects = client.projects.as_ref().expect("the projects");
            assert!(projects.blocked_threads.is_empty());
            !thread.is_working()
                && thread.entries().iter().any(
                    |entry| matches!(entry, Entry::AgentMessage(text) if text.ends_with("Ran: allow-once")),
                )
        })
        .await;
}

/// A tool call as Claude Agent reports it, then blocked by Claude Code.
fn blocked_call() -> String {
    let calls = json!([
        {"toolCallId": "deploy", "title": "deploy", "status": "pending",
         "_meta": {"claudeCode": {"toolName": "Bash"}}},
        {"sessionUpdate": "tool_call_update", "toolCallId": "deploy", "status": "failed",
         "content": [{"type": "content", "content": {
             "type": "text", "text": "Permission denied: Deploys to production"}}],
         "_meta": {"claudeCode": {"toolName": "Bash", "toolResponse": {
             "decisionReasonType": "classifier"}}}},
    ]);
    format!("tool-call {calls}")
}

/// A thread whose turn ended on a blocked action is marked until its next turn. A delegated
/// task isn't: its parent gets the reason with its result.
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_stopped_at_a_block_marks_its_thread() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = connect_to_session(&server).await;
    let thread_id = client.create_thread(&server).await;
    client.wait_until_ready(thread_id).await;
    let stopped = |client: &TestClient, thread_id| {
        client
            .project_thread(thread_id)
            .filter(|thread| thread.completed_at.is_some())
            .map(|thread| thread.stopped_at_block)
    };
    client.prompt_and_wait(thread_id, &blocked_call()).await;
    client
        .wait_until(|client| stopped(client, thread_id) == Some(true))
        .await;
    client.prompt_and_wait(thread_id, "hello").await;
    client
        .wait_until(|client| stopped(client, thread_id) == Some(false))
        .await;

    let started = client
        .tool(
            thread_id,
            "agentz_subthread_start",
            json!({"task": blocked_call()}),
        )
        .await;
    let task = task_id(&started);
    client
        .wait_until(|client| client.task(task).is_some_and(|task| task.outcome.is_some()))
        .await;
    let outcome = client.task(task).and_then(|task| task.outcome.clone());
    let summary = outcome.and_then(|outcome| outcome.summary);
    assert!(
        summary.as_deref().is_some_and(
            |summary| summary.ends_with("Claude Code blocked Bash: Deploys to production")
        ),
        "{summary:?}"
    );
    assert!(
        client
            .project_thread(task)
            .is_some_and(|thread| !thread.stopped_at_block)
    );
}

/// A thread keeps the mode it was in before Plan while it's in Plan, for whichever app leaves
/// it.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_in_plan_mode_keeps_the_mode_before_it() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = connect_to_session(&server).await;
    let thread_id = client.create_thread(&server).await;
    client.wait_until_ready(thread_id).await;
    for (mode, before_plan) in [("plan", Some("default")), ("default", None)] {
        client
            .ok(Request::SetConfigOption {
                connection: ConnectionId::Thread(thread_id),
                config_id: acp::SessionConfigId::new("mode"),
                value: acp::SessionConfigOptionValue::value_id(mode),
            })
            .await;
        client
            .wait_until(|client| {
                client
                    .project_thread(thread_id)
                    .is_some_and(|thread| thread.mode_before_plan.as_deref() == before_plan)
            })
            .await;
    }
}
