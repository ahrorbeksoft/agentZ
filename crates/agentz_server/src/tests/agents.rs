//! How the server sets agents up: custom agents, ACP v2, and the MCP servers and agentZ
//! tools every session gets.

use super::*;

/// Custom agents are added, changed and removed while the server runs. Saving starts the agent
/// once: its name fills a blank one, its version shows, and one that doesn't start says why.
#[tokio::test(flavor = "multi_thread")]
async fn custom_agents_are_saved_after_they_start() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let Some(mut mock) = mock_agent() else {
        return;
    };
    let mut client = server.connect().await;
    let session = async |client: &mut TestClient| match client.ok(Request::SubscribeSession).await {
        Response::Session(session) => session,
        response => panic!("unexpected response: {response:?}"),
    };
    let save = |agent_id: Option<&AgentId>, name: &str, command: &AgentCommand| {
        Request::SaveCustomAgent(CustomAgentChange {
            agent_id: agent_id.cloned(),
            name: name.to_string(),
            command: command.clone(),
        })
    };

    mock.env.insert("TOKEN".into(), "secret".into());
    let Response::CustomAgentSaved(agent_id) = client.ok(save(None, " ", &mock)).await else {
        panic!("expected a saved agent");
    };
    assert_eq!(agent_id, AgentId::new("custom-mock-agent"));
    let snapshot = session(&mut client).await;
    let listing = snapshot.registry.agent(&agent_id).expect("listed");
    assert_eq!(listing.name().as_ref(), "Mock Agent");
    assert_eq!(listing.version().as_ref(), "1.2.3");
    let command = listing.custom_command.clone().expect("a custom agent");
    assert_eq!(command.path, mock.path);
    assert!(
        command.env.is_empty(),
        "the environment is the agent's settings'"
    );
    assert_eq!(
        snapshot.agent_settings[&agent_id].env.get("TOKEN"),
        Some(&"secret".to_string())
    );
    let stored = crate::load_custom_agents(server.data_dir.path()).expect("custom.json");
    assert_eq!(stored[&agent_id].name.as_ref(), "Mock Agent");

    // Two installed agents by one name would look the same in pickers.
    let taken = client
        .request(save(None, "mock", &mock))
        .await
        .expect_err("the name is taken");
    assert!(
        taken.message.contains("already called mock"),
        "{}",
        taken.message
    );

    let broken = AgentCommand {
        path: "/bin/sh".into(),
        args: vec![
            "-c".into(),
            "echo 'no such column: project_id' >&2; exit 3".into(),
        ],
        env: Default::default(),
        env_remove: Vec::new(),
    };
    let failed = client
        .request(save(None, "Broken", &broken))
        .await
        .expect_err("it doesn't start");
    assert!(
        failed.message.starts_with("It didn't start"),
        "{}",
        failed.message
    );
    assert!(
        failed.message.contains("no such column: project_id"),
        "{}",
        failed.message
    );

    // Its id stays, since threads keep it.
    let Response::CustomAgentSaved(renamed) =
        client.ok(save(Some(&agent_id), "Renamed", &mock)).await
    else {
        panic!("expected a saved agent");
    };
    assert_eq!(renamed, agent_id);
    let snapshot = session(&mut client).await;
    assert_eq!(
        snapshot
            .registry
            .agent(&agent_id)
            .map(|agent| agent.name().to_string()),
        Some("Renamed".to_string())
    );

    client
        .ok(Request::RemoveCustomAgent(agent_id.clone()))
        .await;
    let snapshot = session(&mut client).await;
    assert!(snapshot.registry.agent(&agent_id).is_none());
    assert!(snapshot.registry.agent(&AgentId::new("mock")).is_some());
    let stored = crate::load_custom_agents(server.data_dir.path()).expect("custom.json");
    assert!(!stored.contains_key(&agent_id));
}

/// agentZ's skills are linked into every account's skills folder, the External one's included,
/// except where the agent has a skill of its own by that name, and the links follow as skills
/// and accounts come and go.
/// agentZ's MCP servers go to every session that's opened, but those turned off, and remote
/// ones only to agents that take them. Each agent's settings keep what it takes.
#[tokio::test(flavor = "multi_thread")]
async fn mcp_servers_go_to_every_session() {
    use agentz_protocol::mcp_servers::{McpServer, McpTransport};

    for takes_http in [false, true] {
        let Some(mut command) = mock_agent() else {
            return;
        };
        if takes_http {
            command.env.insert("MOCK_MCP_HTTP".into(), "1".into());
        }
        let Some(server) = TestServer::start_with_agent(
            tempfile::tempdir().expect("temp dir"),
            tempfile::tempdir().expect("temp dir"),
            command,
        ) else {
            return;
        };
        let mut client = server.connect().await;
        client.ok(Request::SubscribeSession).await;
        let local = || McpTransport::Local {
            command: "true".into(),
            args: vec!["--stdio".into()],
            env: vec![("TOKEN".into(), "secret".into())],
        };
        for (name, transport) in [
            ("github", local()),
            (
                "linear",
                McpTransport::Remote {
                    url: "https://mcp.linear.app/mcp".into(),
                    headers: vec![("Authorization".into(), "Bearer key".into())],
                },
            ),
            ("postgres", local()),
        ] {
            client
                .ok(Request::SaveMcpServer {
                    replacing: None,
                    server: McpServer {
                        name: name.into(),
                        enabled: true,
                        transport,
                        kept_off: Vec::new(),
                    },
                })
                .await;
        }
        client
            .ok(Request::SetMcpServerEnabled {
                name: "postgres".into(),
                enabled: false,
            })
            .await;
        client
            .wait_until(|client| {
                client.events.iter().rev().find_map(|event| match event {
                    Event::McpServers(servers) => Some(
                        servers
                            .iter()
                            .map(|server| (server.name.as_str(), server.enabled))
                            .collect::<Vec<_>>(),
                    ),
                    _ => None,
                }) == Some(vec![
                    ("agentz", true),
                    ("github", true),
                    ("linear", true),
                    ("postgres", false),
                ])
            })
            .await;
        let error = client
            .request(Request::SaveMcpServer {
                replacing: None,
                server: McpServer {
                    name: "github".into(),
                    enabled: true,
                    transport: local(),
                    kept_off: Vec::new(),
                },
            })
            .await
            .expect_err("a second github");
        assert_eq!(error.message, "A server named \"github\" already exists.");

        let thread_id = client.create_thread(&server).await;
        let connection = ConnectionId::Thread(thread_id);
        client.subscribe_thread(connection).await;
        client
            .ok(Request::Prompt {
                connection,
                prompt: PromptPart::text("mcp-servers"),
            })
            .await;
        let expected = if takes_http {
            "MCP servers: github, linear (http)"
        } else {
            "MCP servers: github"
        };
        client
            .wait_until(|client| {
                let thread = client.thread(connection);
                !thread.is_working() && agent_text(thread) == expected
            })
            .await;
        client
            .wait_until(|client| {
                client.events.iter().rev().find_map(|event| match event {
                    Event::AgentSettings(settings) => Some(
                        settings
                            .get(&AgentId::new("mock"))
                            .and_then(|settings| settings.mcp_capabilities.as_ref())
                            .is_some_and(|capabilities| capabilities.http == takes_http),
                    ),
                    _ => None,
                }) == Some(true)
            })
            .await;
        if takes_http {
            continue;
        }

        // Kept off the thread's account, a server doesn't reach its new sessions.
        client
            .ok(Request::SetMcpServerKeptOff {
                name: "github".into(),
                kept_off: vec![agentz_protocol::accounts::AgentAccount {
                    agent_id: AgentId::new("mock"),
                    account: Some(AccountId(1)),
                }],
            })
            .await;
        let thread_id = client.create_thread(&server).await;
        let connection = ConnectionId::Thread(thread_id);
        client.subscribe_thread(connection).await;
        client
            .ok(Request::Prompt {
                connection,
                prompt: PromptPart::text("mcp-servers"),
            })
            .await;
        client
            .wait_until(|client| {
                let thread = client.thread(connection);
                !thread.is_working() && agent_text(thread) == "MCP servers: none"
            })
            .await;
    }
}

/// agentZ's own server is listed with the user's, on at first, and its switch keeps it out of
/// sessions started afterwards, though it can't be configured or removed.
#[tokio::test(flavor = "multi_thread")]
async fn agentz_server_is_switched_off_in_its_list() {
    use agentz_protocol::mcp_servers::{AGENTZ_SERVER_NAME, McpServer};

    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let control = crate::AgentControl {
        executable: PathBuf::from("/bin/true"),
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
    expect_mcp_servers(&mut client, &server, "MCP servers: agentz").await;

    let error = client
        .request(Request::DeleteMcpServer(AGENTZ_SERVER_NAME.into()))
        .await
        .expect_err("agentz can't be removed");
    assert_eq!(error.message, "agentZ's own server can't be removed.");
    client
        .ok(Request::SetMcpServerEnabled {
            name: AGENTZ_SERVER_NAME.into(),
            enabled: false,
        })
        .await;
    client
        .wait_until(|client| {
            client.events.iter().rev().find_map(|event| match event {
                Event::McpServers(servers) => Some(servers.clone()),
                _ => None,
            }) == Some(vec![McpServer {
                enabled: false,
                ..McpServer::agentz()
            }])
        })
        .await;
    expect_mcp_servers(&mut client, &server, "MCP servers: none").await;
    let saved = std::fs::read_to_string(server.data_dir.path().join("mcp-servers.json"))
        .expect("mcp-servers.json is written");
    assert!(saved.contains("\"enabled\": false") || saved.contains("\"enabled\":false"));
}

/// An agent that takes MCP servers on its ACP connection gets agentZ's tools there, in place of
/// the bridge: its calls are the thread's, failures come back as tool errors, and a call it
/// cancels is answered as cancelled.
#[tokio::test(flavor = "multi_thread")]
async fn agents_call_tools_on_their_acp_connection() {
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
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;

    assert_eq!(
        prompt_for_answer(&mut client, connection, "mcp-servers").await,
        "MCP servers: agentz (acp)"
    );
    let capabilities = prompt_for_answer(&mut client, connection, "mcp").await;
    let capabilities: Value =
        serde_json::from_str(capabilities.strip_prefix("MCP: ").expect("a tool result"))
            .expect("JSON");
    assert_eq!(capabilities["currentThreadId"], json!(thread_id.0));
    let failure = prompt_for_answer(
        &mut client,
        connection,
        r#"mcp agentz_thread_read {"threadId": 999}"#,
    )
    .await;
    let failure: Value =
        serde_json::from_str(failure.strip_prefix("MCP: ").expect("a tool result")).expect("JSON");
    assert_eq!(failure["code"], json!("thread_not_found"));
    assert_eq!(
        prompt_for_answer(
            &mut client,
            connection,
            r#"mcp-cancel agentz_command_run {"command": "sleep 5"}"#,
        )
        .await,
        "MCP: error -32800"
    );
}

/// Sends the prompt and waits for the agent's answer to it.
async fn prompt_for_answer(
    client: &mut TestClient,
    connection: ConnectionId,
    prompt: &str,
) -> String {
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text(prompt),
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
    match client.thread(connection).entries() {
        [.., Entry::AgentMessage(answer)] => answer.to_string(),
        entries => panic!("no answer: {entries:?}"),
    }
}

/// Starts a thread and has the mock agent name the MCP servers its session got.
async fn expect_mcp_servers(client: &mut TestClient, server: &TestServer, expected: &str) {
    let thread_id = client.create_thread(server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("mcp-servers"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == expected
        })
        .await;
}

/// ACP v2 is experimental: agents are asked for it only once it's on, and the server keeps the
/// setting.
#[tokio::test(flavor = "multi_thread")]
async fn agents_are_asked_for_acp_v2_only_once_it_is_on() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_ACP_V2".into(), "1".into());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    // The mock takes messages into its turn only on v2.
    let on_v1 = client.create_thread_in(project_id).await;
    client.wait_until_ready(on_v1).await;
    assert!(
        !client
            .thread(ConnectionId::Thread(on_v1))
            .state
            .supports_steering
    );

    client.ok(Request::SetAcpV2(true)).await;
    let on_v2 = client.create_thread_in(project_id).await;
    client.wait_until_ready(on_v2).await;
    assert!(
        client
            .thread(ConnectionId::Thread(on_v2))
            .state
            .supports_steering
    );
    let kept = std::fs::read_to_string(server.data_dir.path().join("acp-v2.json"))
        .expect("the setting is kept");
    assert_eq!(kept.trim(), "true");
}
