//! A thread's agent updated while it runs: it restarts on the new version once the thread is
//! idle, in the session it had, with the update marked in its conversation.

use super::*;

/// Saving the custom agent as a new version (as an update installs one) leaves a thread whose
/// turn runs alone; once its turn ends, its agent starts again on the new version, loads its
/// session, and the conversation marks the update after what came before.
#[tokio::test(flavor = "multi_thread")]
async fn an_updated_agent_restarts_once_its_thread_is_idle() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history = history_dir.path().join("history.json");
    command.args.push(history.to_string_lossy().into_owned());
    let Some(server) = TestServer::start_with_config(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
        mock_accounts(),
        None,
        |config| {
            if let Some(mock) = config.custom_agents.get_mut(&AgentId::new("mock")) {
                mock.info = Some(acp::Implementation::new("mock-agent", "1.2.3"));
            }
        },
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client.prompt_and_wait(thread_id, "hello").await;
    let agent_version = |client: &TestClient| {
        client
            .thread(connection)
            .state
            .agent_info
            .as_ref()
            .map(|info| info.version.clone())
    };
    assert_eq!(agent_version(&client).as_deref(), Some("1.2.3"));

    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("running"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            client.thread(connection).entries().iter().any(
                |entry| matches!(entry, Entry::ToolCall(tool_call) if tool_call.title == "sleep 60"),
            )
        })
        .await;
    // The new version, as `agentInfo` names it.
    let updated = AgentCommand {
        path: "/usr/bin/env".into(),
        args: [
            "MOCK_AGENT_VERSION=2.0.0".to_string(),
            command.path.to_string_lossy().into_owned(),
        ]
        .into_iter()
        .chain(command.args.iter().cloned())
        .collect(),
        env: Default::default(),
        env_remove: Vec::new(),
    };
    client
        .ok(Request::SaveCustomAgent(CustomAgentChange {
            agent_id: Some(AgentId::new("mock")),
            name: "Mock".into(),
            command: updated,
        }))
        .await;
    client.ok(Request::SubscribeSession).await;
    let thread = client.thread(connection);
    assert!(thread.is_working(), "a running turn isn't cut short");
    assert!(thread.state.agent_updates.is_empty());

    client.ok(Request::Cancel(connection)).await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            agent_version(client).as_deref() == Some("2.0.0")
                && thread.state.status == ConnectionStatus::Ready
        })
        .await;
    let thread = client.thread(connection);
    assert_eq!(thread.session_restore(), Some(SessionRestore::Loaded));
    let entries = thread.entries().len();
    assert_eq!(
        thread.state.agent_updates,
        [agentz_protocol::thread::AgentUpdate {
            entry: entries,
            agent_id: "mock".into(),
            name: "Mock".into(),
            version: "2.0.0".into(),
        }]
    );
    assert_eq!(client.user_messages(thread_id), ["hello", "running"]);

    // It goes on in its session, and isn't restarted again.
    client.prompt_and_wait(thread_id, "next").await;
    let thread = client.thread(connection);
    assert_eq!(
        client.user_messages(thread_id),
        ["hello", "running", "next"]
    );
    assert_eq!(agent_text(thread).matches("Echo: hello").count(), 1);
    assert_eq!(thread.state.agent_updates.len(), 1);
}
