//! A thread's agent updated while it runs: it restarts on the new version once the thread is
//! idle, in the session it had, with the update marked in its conversation.

use super::*;

/// A server whose mock agent is version 1.2.3 and loads its sessions, with the agent's command.
fn start_on_the_first_version() -> Option<(TestServer, AgentCommand)> {
    let mut command = mock_agent()?;
    let data_dir = tempfile::tempdir().expect("temp dir");
    let history = data_dir.path().join("history.json");
    command.args.push(history.to_string_lossy().into_owned());
    let server = TestServer::start_with_config(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
        mock_accounts(),
        None,
        |config| {
            if let Some(mock) = config.custom_agents.get_mut(&AgentId::new("mock")) {
                mock.info = Some(acp::Implementation::new("mock-agent", "1.2.3"));
            }
        },
    )?;
    Some((server, command))
}

/// Saves the custom agent as version 2.0.0, as `agentInfo` names it.
async fn save_the_new_version(client: &mut TestClient, command: &AgentCommand) {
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
}

/// Saving the custom agent as a new version (as an update installs one) leaves a thread whose
/// turn runs alone; once its turn ends, its agent starts again on the new version, loads its
/// session, and the conversation marks the update after what came before.
#[tokio::test(flavor = "multi_thread")]
async fn an_updated_agent_restarts_once_its_thread_is_idle() {
    let Some((server, command)) = start_on_the_first_version() else {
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
    save_the_new_version(&mut client, &command).await;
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

/// A command a turn left running, of which nothing on ACP v1 tells, isn't ended for a new
/// version: the agent it would end with waits for it, and restarts once it's over.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn an_updated_agent_waits_for_the_command_it_left_running() {
    let Some((server, command)) = start_on_the_first_version() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client
        .prompt_and_wait(thread_id, "leave-running exec sleep 600")
        .await;
    let left: u32 = agent_text(client.thread(connection))
        .trim_start_matches("Left running: ")
        .trim_end_matches('.')
        .parse()
        .expect("its id");
    let agent = server
        .handle
        .on_server(move |server| server.agent_pid(thread_id))
        .await;
    assert!(agent.is_some());

    save_the_new_version(&mut client, &command).await;
    // Past the moment what a stopped agent left would be ended.
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(left_running::runs(left));
    let kept = server
        .handle
        .on_server(move |server| server.agent_pid(thread_id))
        .await;
    assert_eq!(kept, agent);

    // SAFETY: ends the process this test had the agent start.
    unsafe { libc::kill(left as libc::pid_t, libc::SIGKILL) };
    eventually("the command ends", || !left_running::runs(left)).await;
    server
        .handle
        .on_server(|server| server.look_for_commands_now())
        .await;
    client
        .wait_until(|client| {
            let updates = &client.thread(connection).state.agent_updates;
            updates.iter().any(|update| &*update.version == "2.0.0")
        })
        .await;
}
