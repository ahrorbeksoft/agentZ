//! What threads ask in a mode that approves everything, allowed without the user.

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
    let Some(server) = TestServer::start() else {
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
