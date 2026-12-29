//! How the server sets agents up: custom agents, ACP v2, and the MCP servers and agentZ
//! tools every session gets.

use agentz_protocol::agents::{InstallState, RegistrySnapshot};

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
    let listing = snapshot
        .registry
        .as_ref()
        .and_then(|registry| registry.agent(&agent_id))
        .expect("listed");
    assert_eq!(listing.name().as_ref(), "Mock Agent");
    assert_eq!(listing.version().as_ref(), "1.2.3");
    let command = listing.custom_command.clone().expect("a custom agent");
    assert_eq!(command.path, mock.path);
    assert_eq!(command.env, mock.env);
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
            .as_ref()
            .and_then(|registry| registry.agent(&agent_id))
            .map(|agent| agent.name().to_string()),
        Some("Renamed".to_string())
    );

    client
        .ok(Request::RemoveCustomAgent(agent_id.clone()))
        .await;
    let snapshot = session(&mut client).await;
    let registry = snapshot.registry.expect("the registry");
    assert!(registry.agent(&agent_id).is_none());
    assert!(registry.agent(&AgentId::new("mock")).is_some());
    let stored = crate::load_custom_agents(server.data_dir.path()).expect("custom.json");
    assert!(!stored.contains_key(&agent_id));
}

/// The form's variables are kept on the agent's command with its own, so its sessions get
/// both; one an earlier save left in the agent's settings moves there, and a removed one goes.
#[tokio::test(flavor = "multi_thread")]
async fn a_custom_agents_form_variables_reach_its_sessions() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command
        .env
        .insert("http_proxy".into(), "http://127.0.0.1:9".into());
    let Some(server) = TestServer::start_with_control(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
        mock_accounts(),
        None,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let agent_id = AgentId::new("mock");
    let settings_env =
        async |client: &mut TestClient| match client.ok(Request::SubscribeSession).await {
            Response::Session(session) => session
                .agent_settings
                .get(&agent_id)
                .map(|settings| settings.env.clone())
                .unwrap_or_default(),
            response => panic!("unexpected response: {response:?}"),
        };
    let left = BTreeMap::from([("HTTP_PROXY".to_string(), "http://127.0.0.1:8".to_string())]);
    client
        .ok(Request::UpdateAgentSettings {
            agent_id: agent_id.clone(),
            account: None,
            change: AgentSettingsChange::SetEnv(left.clone()),
        })
        .await;
    assert_eq!(settings_env(&mut client).await, left);

    // The form sends the variables of both places, on every save.
    let mut with_both = command.clone();
    with_both.env.extend(left);
    for (saved, has_added) in [(&with_both, true), (&with_both, true), (&command, false)] {
        client
            .ok(Request::SaveCustomAgent(CustomAgentChange {
                agent_id: Some(agent_id.clone()),
                name: "Mock".into(),
                command: saved.clone(),
            }))
            .await;
        assert!(settings_env(&mut client).await.is_empty());
        let thread_id = client.create_thread(&server).await;
        let connection = ConnectionId::Thread(thread_id);
        client.subscribe_thread(connection).await;
        client.prompt_and_wait(thread_id, "proxy").await;
        let answer = agent_text(client.thread(connection));
        assert!(answer.contains("http://127.0.0.1:9"), "{answer}");
        assert_eq!(answer.contains("http://127.0.0.1:8"), has_added, "{answer}");
    }
}

/// agentZ's skills are linked into every account's skills folder, the External one's included,
/// except where the agent has a skill of its own by that name, and the links follow as skills
/// and accounts come and go.
/// agentZ's MCP servers go to every session that's opened, but those turned off, and remote
/// ones only to agents that take them. Each agent's settings keep what it takes.
/// A custom agent given an ACP Registry agent's id stands in for it: listed once, installed,
/// so a launch doesn't find the registry's copy and call it not installed.
#[tokio::test(flavor = "multi_thread")]
async fn a_custom_agent_replaces_the_registry_agent_with_its_id() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let registry_dir = data_dir.path().join("agents").join("registry");
    std::fs::create_dir_all(&registry_dir).expect("registry folder");
    let npx_agent = |id: &str, name: &str| {
        json!({
            "id": id, "name": name, "version": "1.0.0", "description": "from the registry",
            "distribution": { "npx": { "package": format!("{id}@1.0.0") } }
        })
    };
    let index = json!({
        "version": "1.0.0",
        "agents": [npx_agent("mock", "Registry Mock"), npx_agent("other-agent", "Other")],
        "extensions": []
    });
    std::fs::write(registry_dir.join("registry.json"), index.to_string()).expect("index");
    let Some(server) = TestServer::start_with(data_dir, tempfile::tempdir().expect("temp dir"))
    else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected the session");
    };
    let loaded =
        |registry: &RegistrySnapshot| registry.agent(&AgentId::new("other-agent")).is_some();
    let session_registry = session.registry.expect("the registry");
    let registry = if loaded(&session_registry) {
        session_registry
    } else {
        client
            .wait_until(|client| {
                client
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::Registry(registry) if loaded(registry)))
            })
            .await;
        client
            .events
            .iter()
            .rev()
            .find_map(|event| match event {
                Event::Registry(registry) => Some(registry.clone()),
                _ => None,
            })
            .expect("the loaded registry")
    };

    let mocks: Vec<_> = registry
        .agents()
        .iter()
        .filter(|agent| agent.id() == &AgentId::new("mock"))
        .collect();
    assert_eq!(mocks.len(), 1, "listed once: {mocks:#?}");
    assert_eq!(mocks[0].name().as_ref(), "Mock");
    assert!(mocks[0].custom_command.is_some());
    assert!(matches!(
        registry.install_state(&AgentId::new("mock")),
        InstallState::Installed { .. }
    ));
}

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
                    oauth: None,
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
                        sign_in: None,
                        missing_environment: Vec::new(),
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
                    sign_in: None,
                    missing_environment: Vec::new(),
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
                message_id: None,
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
                message_id: None,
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
    // The command ends with its call, along with what it started.
    let marker = server.project_dir.path().join("went-on");
    let command = format!("(sleep 1; touch '{}') & wait", marker.display());
    let cancelled = format!(
        "mcp-cancel agentz_command_run {}",
        json!({ "command": command })
    );
    assert_eq!(
        prompt_for_answer(&mut client, connection, &cancelled).await,
        "MCP: error -32800"
    );
    tokio::time::sleep(Duration::from_millis(2_000)).await;
    assert!(!marker.exists(), "the cancelled command went on");
    // One that takes long says it's still at work, or Claude Code gives up on it.
    let progress = prompt_for_answer(
        &mut client,
        connection,
        r#"mcp-progress agentz_command_run {"command": "sleep 0.5"}"#,
    )
    .await;
    let count: usize = progress
        .strip_prefix("MCP: progress ")
        .and_then(|count| count.parse().ok())
        .expect("a count");
    assert!(count > 1, "{progress}");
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
            message_id: None,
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
            message_id: None,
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

/// A new thread's session opens on its account's defaults, for an agent that takes them with
/// `session/new`, in the order the agent listed its options to an earlier thread.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_session_takes_the_defaults_in_the_agents_order() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let notes_dir = tempfile::tempdir().expect("temp dir");
    let notes = notes_dir.path().join("options");
    command.env.insert(
        "MOCK_SESSION_OPTIONS".into(),
        notes.to_string_lossy().into_owned(),
    );
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let first = client.create_thread_in(project_id).await;
    client.wait_until_ready(first).await;
    client
        .wait_until(|client| {
            client
                .accounts("mock")
                .account(AccountId(1))
                .is_some_and(|account| !account.settings.known_config_options.is_empty())
        })
        .await;
    for (config_id, value) in [("effort", "high"), ("model", "opus")] {
        client
            .ok(Request::UpdateAgentSettings {
                agent_id: AgentId::new("mock"),
                account: Some(AccountId(1)),
                change: AgentSettingsChange::SetDefaultConfigOption {
                    config_id: config_id.into(),
                    value: Some(acp::SessionConfigOptionValue::value_id(value.to_string())),
                },
            })
            .await;
    }

    let second = client.create_thread_in(project_id).await;
    client.wait_until_ready(second).await;
    client
        .wait_until(|client| {
            let thread = client.thread(ConnectionId::Thread(second));
            config_value(thread, "effort").as_deref() == Some("high")
        })
        .await;
    assert_eq!(
        std::fs::read_to_string(&notes).expect("the settings it took"),
        "new model=opus\nnew effort=high\n"
    );
}

/// A client that has the registry from before sends its hash, and the session leaves the
/// registry out while it's that copy.
#[tokio::test(flavor = "multi_thread")]
async fn a_known_registry_is_left_out_of_the_session() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(first) = client.ok(Request::SubscribeSession).await else {
        panic!("expected the session");
    };
    let registry = first.registry.expect("the registry");
    let resubscribe = |registry_hash| Request::ResubscribeSession {
        registry_hash: Some(registry_hash),
        projects: None,
    };
    let Response::Session(again) = client.ok(resubscribe(registry.content_hash())).await else {
        panic!("expected the session");
    };
    assert_eq!(again.registry, None);
    let Response::Session(changed) = client.ok(resubscribe(registry.content_hash() ^ 1)).await
    else {
        panic!("expected the session");
    };
    assert_eq!(changed.registry, Some(registry));
}
