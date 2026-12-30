//! Schema/handler parity: real catalog calls through `call_tool` — a project renamed by
//! its number, a custom agent's command as a string, server-kept settings, a local cleanup
//! rule, innocuous environment entries, the app's setting write, an added account's id, a
//! bad copy source and the safe MCP projection.

use agentz_protocol::accounts::AgentAccount;
use agentz_protocol::mcp_servers::{McpServer, McpTransport};
use agentz_protocol::setup::{AppCall, SharedCall};

use super::app_calls::{app_result, next_app_call, peers, the_app};
use super::*;

/// `agentz_project_rename` takes the project's number, not its path.
#[tokio::test(flavor = "multi_thread")]
async fn a_project_renames_by_its_number() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let project_id = session
        .projects
        .projects
        .first()
        .map(|project| project.id)
        .expect("the thread's project");

    let renamed = client
        .call_tool(
            caller.clone(),
            "agentz_project_rename",
            json!({"project": project_id.0, "name": "Renamed Project"}),
        )
        .await;
    assert!(!renamed.is_error, "{}", renamed.value);
    assert_eq!(renamed.value["renamed"], json!("Renamed Project"));
    assert!(renamed.value["activityId"].is_u64());

    // A text id and an unknown number are refused, not silently ignored.
    for arguments in [
        json!({"project": "one", "name": "x"}),
        json!({"project": 9999, "name": "x"}),
    ] {
        let failure = client
            .call_tool(caller.clone(), "agentz_project_rename", arguments)
            .await;
        assert!(failure.is_error, "{}", failure.value);
    }
}

/// An account used for a year has thousands of sessions, which filled the agent's context:
/// they come a page at a time, the newest first, and by title.
#[tokio::test(flavor = "multi_thread")]
async fn an_agents_sessions_list_a_page_at_a_time() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let sessions: Vec<Value> = (1..=9)
        .map(|day| {
            json!({"sessionId": format!("s{day}"), "cwd": "/tmp", "title": format!("Day {day}"),
                   "updatedAt": format!("2026-05-0{day}T10:00:00Z")})
        })
        .collect();
    let sessions_file = data_dir.path().join("sessions.json");
    std::fs::write(&sessions_file, json!(sessions).to_string()).expect("writing sessions");
    command.env.insert(
        "MOCK_SESSIONS_FILE".into(),
        sessions_file.to_string_lossy().into_owned(),
    );
    let server = catalog_server_with(data_dir, command).expect("the server starts");
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let list = async |client: &mut TestClient, more: Value| {
        let mut arguments = json!({"agentId": "mock", "account": 1});
        for (key, value) in more.as_object().expect("arguments") {
            arguments[key] = value.clone();
        }
        let listed = client
            .call_tool(caller.clone(), "agentz_agent_sessions_list", arguments)
            .await;
        assert!(!listed.is_error, "{}", listed.value);
        let ids: Vec<String> = listed.value["sessions"]
            .as_array()
            .expect("sessions")
            .iter()
            .filter_map(|session| session["sessionId"].as_str().map(str::to_string))
            .collect();
        (ids, listed.value["nextCursor"].clone())
    };
    assert_eq!(
        list(&mut client, json!({"limit": 2})).await,
        (vec!["s9".to_string(), "s8".to_string()], json!(2))
    );
    assert_eq!(
        list(&mut client, json!({"limit": 2, "cursor": 8})).await,
        (vec!["s1".to_string()], Value::Null)
    );
    assert_eq!(
        list(&mut client, json!({"titleContains": "day 4"})).await,
        (vec!["s4".to_string()], Value::Null)
    );
}

/// `agentz_agent_custom_save`'s `command` is a plain string; the saved agent lists.
#[tokio::test(flavor = "multi_thread")]
async fn a_custom_agent_saves_a_string_command() {
    let Some(server) = catalog_server() else {
        return;
    };
    let Some(mock) = mock_agent() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;

    // Saving probes the command, so it must be one that starts: the mock agent's.
    let saved = client
        .call_tool(
            caller.clone(),
            "agentz_agent_custom_save",
            json!({
                "name": "Helper Agent",
                "command": mock.path.to_string_lossy(),
                "args": mock.args,
            }),
        )
        .await;
    assert!(!saved.is_error, "{}", saved.value);
    let agent_id = saved.value["agentId"].as_str().expect("the agent's id");
    assert_eq!(saved.value["setting"], json!("Settings › Agents"));

    // Changed later, it keeps the arguments and variables the call doesn't name.
    for change in [
        json!({"env": {"FIRST": "1", "SECOND": "2"}}),
        json!({"env": {"SECOND": "3", "THIRD": "3"}}),
        json!({"name": "Renamed Agent"}),
    ] {
        let mut arguments = json!({
            "agentId": agent_id,
            "name": "Helper Agent",
            "command": mock.path.to_string_lossy(),
        });
        for (key, value) in change.as_object().expect("an object") {
            arguments[key] = value.clone();
        }
        let saved = client
            .call_tool(caller.clone(), "agentz_agent_custom_save", arguments)
            .await;
        assert!(!saved.is_error, "{}", saved.value);
    }
    let listed = client
        .call_tool(caller, "agentz_agent_list", json!({}))
        .await;
    let agents = listed.value["agents"].as_array().expect("agents");
    let agent = agents
        .iter()
        .find(|agent| agent["agentId"] == json!(agent_id))
        .expect("the custom agent");
    assert_eq!(agent["custom"], json!(true));
    assert_eq!(agent["name"], json!("Renamed Agent"));
    assert_eq!(agent["args"], json!(mock.args));
    assert_eq!(agent["env"], json!(["FIRST", "SECOND", "THIRD"]));
}

/// A change keeps the variables `custom.json` gives the agent's command, and a session gets
/// them and the ones it adds.
#[tokio::test(flavor = "multi_thread")]
async fn a_custom_agents_variables_reach_its_sessions() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command
        .env
        .insert("http_proxy".into(), "http://127.0.0.1:9".into());
    let data_dir = tempfile::tempdir().expect("temp dir");
    let control = crate::AgentControl {
        executable: PathBuf::from("/bin/false"),
        socket: data_dir.path().join("server.sock"),
    };
    let path = command.path.to_string_lossy().into_owned();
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
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let saved = client
        .call_tool(
            caller,
            "agentz_agent_custom_save",
            json!({"agentId": "mock", "name": "Mock", "command": path,
                   "env": {"HTTP_PROXY": "http://127.0.0.1:8"}}),
        )
        .await;
    assert!(!saved.is_error, "{}", saved.value);

    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client.prompt_and_wait(thread_id, "proxy").await;
    let answer = agent_text(client.thread(connection));
    assert!(
        answer.contains("http://127.0.0.1:8") && answer.contains("http://127.0.0.1:9"),
        "{answer}"
    );
}

/// Calls the server takes up together each add to what the one before left.
#[tokio::test(flavor = "multi_thread")]
async fn environment_changes_made_together_all_stay() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let names = ["FIRST", "SECOND", "THIRD"];
    // The server is busy while they arrive, so it finds all of them waiting.
    let (_, calls) = tokio::join!(
        server
            .handle
            .on_server(|_| std::thread::sleep(Duration::from_millis(500))),
        async {
            let mut calls = Vec::new();
            for name in names {
                let arguments = json!({"agentId": "mock", "account": 1, "add": {name: "1"}});
                calls.push(
                    call_started(&mut client, caller.clone(), "agentz_account_env", arguments)
                        .await,
                );
            }
            calls
        }
    );
    for id in calls {
        let result = call_answered(&mut client, id).await;
        assert!(!result.is_error, "{}", result.value);
    }
    client
        .wait_until(|client| {
            let accounts = client.accounts("mock");
            let own = accounts
                .account(AccountId(1))
                .map(|account| account.settings.clone())
                .unwrap_or_default();
            let env = accounts.with_shared(Some(AccountId(1)), own).env;
            names.iter().all(|name| env.contains_key(*name))
        })
        .await;
}

/// The server-kept settings read from the server itself, and `cleanup_rules` without a
/// scope writes this machine's rules — not Shared's.
#[tokio::test(flavor = "multi_thread")]
async fn server_settings_read_and_cleanup_stays_local() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;

    for key in [
        "thread_order",
        "terminal_shell",
        "title_generation",
        "cleanup_rules",
    ] {
        let read = client
            .call_tool(caller.clone(), "agentz_settings_get", json!({"key": key}))
            .await;
        assert!(!read.is_error, "{key}: {}", read.value);
        assert_eq!(read.value["key"], json!(key));
        assert!(read.value.get("value").is_some(), "{key}: {}", read.value);
    }

    let set = client
        .call_tool(
            caller.clone(),
            "agentz_storage_cleanup_rules",
            json!({"rules": {"archived": "never", "inactive_days": 30}}),
        )
        .await;
    assert!(!set.is_error, "{}", set.value);
    let read = client
        .call_tool(
            caller,
            "agentz_settings_get",
            json!({"key": "cleanup_rules"}),
        )
        .await;
    assert_eq!(read.value["value"]["inactive_days"], json!(30));
}

/// An innocuously-named environment entry writes fine; a secret-named key never does.
#[tokio::test(flavor = "multi_thread")]
async fn environment_entries_take_innocuous_names_only() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;

    let added = client
        .call_tool(
            caller.clone(),
            "agentz_account_env",
            json!({"agentId": "mock", "account": 1, "add": {"PLAIN_NOTE": "hello"}}),
        )
        .await;
    assert!(!added.is_error, "{}", added.value);

    let refused = client
        .call_tool(
            caller,
            "agentz_account_env",
            json!({"agentId": "mock", "account": 1, "add": {"MOCK_API_KEY": "hello"}}),
        )
        .await;
    assert!(refused.is_error);
    assert_eq!(refused.value["code"], json!("capability_denied"));
}

/// A variable added through an account that uses Shared's Environment joins the ones there,
/// for every account that uses it, and one with its own keeps to its own.
#[tokio::test(flavor = "multi_thread")]
async fn an_environment_entry_joins_the_ones_there() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let call = async |client: &mut TestClient, name: &str, arguments: Value| {
        let result = client.call_tool(caller.clone(), name, arguments).await;
        assert!(!result.is_error, "{name}: {}", result.value);
    };
    call(
        &mut client,
        "agentz_account_add",
        json!({"agentId": "mock"}),
    )
    .await;
    for arguments in [
        json!({"agentId": "mock", "scope": "shared", "add": {"FIRST": "1"}}),
        json!({"agentId": "mock", "account": 1, "add": {"SECOND": "2"}}),
        json!({"agentId": "mock", "account": 1, "add": {"THIRD": "3"}}),
    ] {
        call(&mut client, "agentz_account_env", arguments).await;
    }
    let runs_with = |client: &TestClient, account: u64| {
        let accounts = client.accounts("mock");
        let id = Some(AccountId(account));
        let own = accounts
            .account(AccountId(account))
            .map(|account| account.settings.clone())
            .unwrap_or_default();
        let env = accounts.with_shared(id, own).env;
        env.into_keys().collect::<Vec<_>>()
    };
    client
        .wait_until(|client| runs_with(client, 2) == ["FIRST", "SECOND", "THIRD"])
        .await;
    assert_eq!(runs_with(&client, 1), ["FIRST", "SECOND", "THIRD"]);

    call(
        &mut client,
        "agentz_account_use_shared",
        json!({"agentId": "mock", "account": 2, "section": "environment", "on": false}),
    )
    .await;
    call(
        &mut client,
        "agentz_account_env",
        json!({"agentId": "mock", "account": 2, "add": {"OWN": "4"}, "remove": ["FIRST"]}),
    )
    .await;
    client
        .wait_until(|client| runs_with(client, 2) == ["OWN", "SECOND", "THIRD"])
        .await;
    assert_eq!(runs_with(&client, 1), ["FIRST", "SECOND", "THIRD"]);
}

/// A switch among a thread's options takes on or off, and a list one of its choices, which a
/// refusal names.
#[tokio::test(flavor = "multi_thread")]
async fn a_threads_options_take_a_value_of_their_kind() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client.wait_until_ready(thread_id).await;
    let set = async |client: &mut TestClient, config_id: &str, value: Value| {
        client
            .call_tool(
                caller.clone(),
                "agentz_thread_config",
                json!({"threadId": thread_id.0, "configId": config_id, "value": value}),
            )
            .await
    };
    let result = set(&mut client, "fast", json!(true)).await;
    assert!(!result.is_error, "{}", result.value);
    client
        .wait_until(|client| {
            client
                .thread(connection)
                .state
                .config_options
                .iter()
                .any(|option| {
                    matches!(&option.kind, acp::SessionConfigKind::Boolean(fast)
                        if fast.current_value)
                })
        })
        .await;
    for (config_id, value, takes) in [
        ("fast", json!("quick"), "true or false"),
        ("effort", json!("huge"), "low, medium, high"),
        ("effort", json!(3), "low, medium, high"),
    ] {
        let refused = set(&mut client, config_id, value).await;
        assert!(refused.is_error, "{}", refused.value);
        let message = refused.value["message"].as_str().unwrap_or_default();
        assert!(message.contains(takes), "{message}");
    }
}

/// What a description says `null` does works, and only a color is kept as one.
#[tokio::test(flavor = "multi_thread")]
async fn null_resets_what_a_tool_says_it_does() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let project_id = session
        .projects
        .projects
        .first()
        .map(|project| project.id)
        .expect("the thread's project");
    let caller = tool_token(&server, thread_id).await;
    for (name, arguments) in [
        (
            "agentz_account_color",
            json!({"agentId": "mock", "account": 1, "color": null}),
        ),
        (
            "agentz_account_models",
            json!({"agentId": "mock", "account": 1, "models": null}),
        ),
        (
            "agentz_usage_model_price",
            json!({"model": "sonnet", "price": null}),
        ),
        ("agentz_machine_icon", json!({"icon": null})),
        (
            "agentz_project_icon",
            json!({"project": project_id.0, "icon": null}),
        ),
    ] {
        let result = client.call_tool(caller.clone(), name, arguments).await;
        assert!(!result.is_error, "{name}: {}", result.value);
    }
    assert_eq!(
        client
            .tool_failure(
                caller,
                "agentz_account_color",
                json!({"agentId": "mock", "account": 1, "color": "none"}),
            )
            .await,
        "invalid_request"
    );
}

/// Shared holds two of the server's settings; asking to set another for it changes nothing
/// here either.
#[tokio::test(flavor = "multi_thread")]
async fn a_machines_own_setting_isnt_set_for_shared() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let refused = client
        .call_tool(
            caller.clone(),
            "agentz_settings_set",
            json!({"key": "subthread_limit", "value": 3, "scope": "shared"}),
        )
        .await;
    assert!(refused.is_error, "{}", refused.value);
    let message = refused.value["message"].as_str().unwrap_or_default();
    assert!(message.contains("each machine's own"), "{message}");
    let read = client
        .call_tool(
            caller,
            "agentz_settings_get",
            json!({"key": "subthread_limit"}),
        )
        .await;
    assert_ne!(read.value["value"], json!(3));
}

/// An agent's read measures the storage by itself, with no page showing it.
#[tokio::test(flavor = "multi_thread")]
async fn storage_is_measured_for_an_agent_that_asks() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let log = server.data_dir.path().join("logs/server.log");
    std::fs::create_dir_all(log.parent().expect("the log's folder")).expect("a folder");
    std::fs::write(&log, "a line\n").expect("a log");
    let status = client
        .tool(thread_id, "agentz_storage_status", json!({}))
        .await;
    assert_eq!(status["measured"], json!(true), "{status}");
    assert_eq!(status["measuring"], json!(false), "{status}");
    assert_eq!(status["serverLog"], json!(7), "{status}");
    assert_eq!(status["checkouts"]["count"], json!(0), "{status}");
    assert_eq!(status["cleanupRules"]["archived"], json!("never"));
}

/// An app setting write goes to the app as the key and value, and the change logs where
/// it shows: the page the setting is on.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_setting_writes_through_the_app() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let mut app = the_app(&server, peers(Vec::new())).await;

    let id = call_started(
        &mut client,
        caller,
        "agentz_settings_set",
        json!({"key": "text_size", "value": 20}),
    )
    .await;
    let (call_id, call) = next_app_call(&mut app).await;
    let AppCall::SetSetting { key, value } = &call else {
        panic!("a SetSetting call: {call:?}");
    };
    assert_eq!(key, "text_size");
    assert_eq!(value, &json!(20));
    app.ok(Request::AppCallResult {
        call_id,
        result: app_result(json!({"key": "text_size", "value": 20})),
    })
    .await;
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);
    assert!(result.value["activityId"].is_u64());
    assert_eq!(result.value["setting"], json!("Settings › Appearance"));
}

/// `agentz_account_add` reports the new account's number and its agent.
#[tokio::test(flavor = "multi_thread")]
async fn an_added_account_reports_its_id() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;

    let added = client
        .call_tool(caller, "agentz_account_add", json!({"agentId": "mock"}))
        .await;
    assert!(!added.is_error, "{}", added.value);
    assert_eq!(added.value["agentId"], json!("mock"));
    assert_eq!(added.value["account"], json!(2));
    assert_eq!(added.value["setting"], json!("Settings › Agents › Mock"));
}

/// `from` must say where settings come from: "nothing" copies the agent's own files, a
/// bad source refuses and never silently resets.
#[tokio::test(flavor = "multi_thread")]
async fn copy_settings_refuses_a_source_it_doesnt_know() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;

    for from in [json!("backup"), json!("shared"), json!(99)] {
        let failure = client
            .call_tool(
                caller.clone(),
                "agentz_account_copy_settings",
                json!({"agentId": "mock", "account": 1, "from": from}),
            )
            .await;
        assert!(failure.is_error, "{}", failure.value);
    }
    let copied = client
        .call_tool(
            caller,
            "agentz_account_copy_settings",
            json!({"agentId": "mock", "account": 1, "from": "nothing"}),
        )
        .await;
    assert!(!copied.is_error, "{}", copied.value);
}

/// The MCP list shows env and header names only — never the values, args or more of a
/// URL than its host — for a local server, and the shared list is the app's own call.
#[tokio::test(flavor = "multi_thread")]
async fn mcp_lists_never_carry_secret_values() {
    let Some(server) = catalog_server() else {
        return;
    };
    server
        .handle
        .on_server(|server| {
            server.set_mcp_servers(vec![
                McpServer {
                    name: "local-one".to_string(),
                    enabled: true,
                    transport: McpTransport::Local {
                        command: "marker-mcp".to_string(),
                        args: vec!["--key=mark3r".to_string()],
                        env: vec![("ENV_MARK".to_string(), "mark3r".to_string())],
                    },
                    kept_off: Vec::new(),
                    sign_in: None,
                    missing_environment: Vec::new(),
                },
                McpServer {
                    name: "remote-one".to_string(),
                    enabled: true,
                    transport: McpTransport::Remote {
                        url: "https://user:mark3r@host.example/mcp?api_key=mark3r".to_string(),
                        headers: vec![("Authorization".to_string(), "mark3r".to_string())],
                        oauth: None,
                    },
                    kept_off: Vec::new(),
                    sign_in: None,
                    missing_environment: Vec::new(),
                },
            ]);
        })
        .await;
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;

    let listed = client
        .call_tool(caller.clone(), "agentz_mcp_server_list", json!({}))
        .await;
    assert!(!listed.is_error, "{}", listed.value);
    let text = listed.value.to_string();
    assert!(!text.contains("mark3r"), "{text}");
    assert!(!text.contains("api_key"), "{text}");
    assert!(!text.contains("user@"), "{text}");
    let servers = listed.value["servers"].as_array().expect("servers");
    let local = servers
        .iter()
        .find(|server| server["name"] == json!("local-one"))
        .expect("local-one");
    assert_eq!(local["transport"]["env"], json!(["ENV_MARK"]));
    assert!(local["transport"].get("args").is_none(), "{local}");
    let remote = servers
        .iter()
        .find(|server| server["name"] == json!("remote-one"))
        .expect("remote-one");
    assert_eq!(remote["transport"]["host"], json!("host.example"));
    assert_eq!(remote["transport"]["headers"], json!(["Authorization"]));

    // Shared's list is the app's own projected call, not the raw shared payload.
    let mut app = the_app(&server, peers(Vec::new())).await;
    let id = call_started(
        &mut client,
        caller,
        "agentz_mcp_server_list",
        json!({"scope": "shared"}),
    )
    .await;
    let (call_id, call) = next_app_call(&mut app).await;
    assert!(
        matches!(call, AppCall::Shared(SharedCall::ListMcpServers)),
        "{call:?}"
    );
    app.ok(Request::AppCallResult {
        call_id,
        result: app_result(json!({"mcpServers": []})),
    })
    .await;
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);
}

/// A remote read needs no credential — reads ask nothing — while the relayed target never
/// gets an app-bound action a second time.
#[tokio::test(flavor = "multi_thread")]
async fn remote_reads_need_no_token_and_relays_stop_at_app_work() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let mut app = the_app(
        &server,
        peers(vec![PeerMachine {
            name: "devbox".into(),
            id: None,
            host: None,
            online: true,
        }]),
    )
    .await;

    // Tokenless (Thread caller), still relayed: it's a read.
    let id = call_started(
        &mut client,
        ToolCaller::Thread(thread_id),
        "agentz_skill_list",
        json!({"machine": "devbox"}),
    )
    .await;
    let (call_id, call) = next_app_call(&mut app).await;
    assert!(
        matches!(&call, AppCall::Remote { machine, name, .. }
            if machine == "devbox" && name == "agentz_skill_list"),
        "{call:?}"
    );
    app.ok(Request::AppCallResult {
        call_id,
        result: app_result(json!({"skills": []})),
    })
    .await;
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);

    // An app-bound action relayed onward is refused where it lands.
    let error = app
        .request(Request::RunApprovedTool {
            name: "agentz_settings_set".into(),
            arguments: json!({"key": "text_size", "value": 20}),
        })
        .await
        .expect_err("an app action is never relayed to another machine");
    assert!(
        error.message.contains("app") || error.message.contains("never"),
        "{}",
        error.message
    );
}

/// An agent holds the thread's only credential: with two, a handoff could bring a dead one. One
/// started again keeps it, here one still starting as its account's exit changes, and one stopped
/// as another takes its place, here for an edited message, leaves none behind.
#[tokio::test(flavor = "multi_thread")]
async fn a_replaced_agents_credential_ends_with_it() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    client
        .subscribe_thread(ConnectionId::Thread(thread_id))
        .await;
    let first = tool_token(&server, thread_id).await;
    assert_ne!(
        client.thread(ConnectionId::Thread(thread_id)).status(),
        &ConnectionStatus::Ready,
        "it's still starting"
    );
    client
        .ok(Request::SetNetworkExit {
            agent_id: AgentId::new("mock"),
            account: AccountId(1),
            exit: Some(agentz_protocol::https_exit::ExitGrant {
                machine_id: "mac-id".into(),
                machine_name: "This Mac".into(),
                addresses: vec!["127.0.0.1:9".into()],
                username: "user".into(),
                password: "secret".into(),
            }),
        })
        .await;
    // Also that it's the thread's only one.
    assert_eq!(tool_token(&server, thread_id).await, first);
    client.wait_until_ready(thread_id).await;

    client.prompt_and_wait(thread_id, "hello").await;
    client
        .ok(Request::EditMessage {
            thread_id,
            entry: 0,
            prompt: PromptPart::text("hello again"),
            put_files_back: false,
        })
        .await;
    assert_ne!(tool_token(&server, thread_id).await, first);
}

/// An agent's edit of a server's environment touches only what it names, and never a secret,
/// which it couldn't give back.
#[tokio::test(flavor = "multi_thread")]
async fn an_mcp_servers_environment_is_edited_by_name() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let github = |env: &[(&str, &str)]| McpServer {
        name: "github".into(),
        enabled: true,
        transport: McpTransport::Local {
            command: "npx".into(),
            args: vec!["server-github".into()],
            env: env
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
        },
        kept_off: Vec::new(),
        sign_in: None,
        missing_environment: Vec::new(),
    };
    client
        .ok(Request::SaveMcpServer {
            replacing: None,
            server: github(&[("GITHUB_TOKEN", "secret"), ("MODE", "a")]),
        })
        .await;
    let mut save = async |arguments: Value| {
        client
            .call_tool(caller.clone(), "agentz_mcp_server_save", arguments)
            .await
    };
    let saved = save(json!({
        "name": "github", "command": "npx", "env": {"LOG": "debug"}, "remove": ["MODE"],
    }))
    .await;
    assert!(!saved.is_error, "{}", saved.value);
    let refused = save(json!({
        "name": "github", "command": "npx", "remove": ["GITHUB_TOKEN"],
    }))
    .await;
    assert_eq!(refused.value["code"], json!("capability_denied"));
    let moved = save(json!({"name": "github", "command": "uvx", "args": []})).await;
    assert_eq!(moved.value["code"], json!("invalid_request"));

    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let edited = github(&[("GITHUB_TOKEN", "secret"), ("LOG", "debug")]).transport;
    let listed = &session.mcp_servers;
    assert!(
        listed
            .iter()
            .any(|server| edited.is_listed_as(&server.transport)),
        "{listed:?}"
    );
}

/// Without an account, a tool changes every account of the agent, or what they share: never
/// the agent's own settings of before, which nothing runs on.
#[tokio::test(flavor = "multi_thread")]
async fn a_tool_without_an_account_reaches_the_agents_accounts() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let mock = AgentId::new("mock");
    client.ok(Request::AddAccount(mock)).await;
    let created = client
        .call_tool(
            caller.clone(),
            "agentz_skill_create",
            json!({"name": "review", "description": "Review a diff", "body": "Read it"}),
        )
        .await;
    assert!(!created.is_error, "{}", created.value);

    let kept_off = client
        .call_tool(
            caller.clone(),
            "agentz_skill_keep_off",
            json!({"name": "review", "agentId": "mock", "keptOff": true}),
        )
        .await;
    assert!(!kept_off.is_error, "{}", kept_off.value);
    let on = |id| AgentAccount {
        agent_id: AgentId::new("mock"),
        account: Some(AccountId(id)),
    };
    client
        .wait_until(|client| {
            let skills = client.events.iter().rev().find_map(|event| match event {
                Event::Skills(skills) => Some(skills),
                _ => None,
            });
            skills.is_some_and(|skills| skills[0].kept_off == [on(1), on(2)])
        })
        .await;

    for add in [json!({"FIRST": "1"}), json!({"SECOND": "2"})] {
        // One names an account that uses what they share, the other none.
        let mut arguments = json!({"agentId": "mock", "add": add});
        if arguments["add"].get("SECOND").is_some() {
            arguments["account"] = json!(2);
        }
        let set = client
            .call_tool(caller.clone(), "agentz_account_env", arguments)
            .await;
        assert!(!set.is_error, "{}", set.value);
    }
    client
        .wait_until(|client| {
            let shared = client.accounts("mock").shared.expect("what they share");
            shared.env.keys().eq(["FIRST", "SECOND"])
        })
        .await;
}
