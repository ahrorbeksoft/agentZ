//! Updates whose new server doesn't take over.

use super::*;

/// An update whose new server doesn't start leaves the old one running with what waited in it:
/// a message another thread's agent queued behind a turn still goes once the turn ends.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_handoff_keeps_agents_queued_messages() {
    let Some(data_dir) = start_with_the_mock(serde_json::json!({})) else {
        return;
    };
    let project_dir = tempfile::tempdir().expect("temp dir");
    let socket = data_dir.path().join("server.sock");
    let (connection, mut events) = connect_app(&socket).await.expect("connects");
    let (sender, _) = open_thread(&connection, project_dir.path()).await;
    let (thread, mut view) = open_thread(&connection, project_dir.path()).await;
    let (ConnectionId::Thread(sender), ConnectionId::Thread(target)) = (sender, thread) else {
        panic!("expected threads");
    };
    prompt(&connection, thread, "permission").await;
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.state.permission_requests.is_empty()
    })
    .await;
    let response = connection
        .request(Request::CallTool {
            caller: ToolCaller::Thread(sender),
            name: "agentz_thread_send".into(),
            arguments: serde_json::json!({
                "threadId": target.0, "message": "after the turn", "mode": "queue",
            }),
        })
        .await
        .expect("queues");
    assert!(
        matches!(&response, Response::ToolResult(result) if !result.is_error),
        "{response:?}"
    );

    connection
        .request(Request::HandOff {
            stop_running_turns: false,
            executable: Some("/bin/false".into()),
        })
        .await
        .expect_err("the new server doesn't start");
    let tool_call_id = view.state.permission_requests[0].tool_call_id.clone();
    connection
        .request(Request::RespondToPermission {
            connection: thread,
            tool_call_id,
            option_id: acp::PermissionOptionId::new("allow"),
        })
        .await
        .expect("answers");
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.is_working() && agent_text(view).ends_with("Echo: after the turn")
    })
    .await;
    shut_down(connection, &socket).await;
}
