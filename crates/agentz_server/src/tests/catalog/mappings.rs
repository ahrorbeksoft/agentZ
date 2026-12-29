//! Schema/handler parity: real catalog calls through `call_tool` — a project renamed by
//! its number, a custom agent's command as a string, server-kept settings, a local cleanup
//! rule, innocuous environment entries, the app's setting write, an added account's id, a
//! bad copy source and the safe MCP projection.

use agentz_protocol::accounts::AgentAccount;
use agentz_protocol::mcp_servers::{McpServer, McpTransport};
use agentz_protocol::setup::{AppCall, SharedCall, ToolOrigin};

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

/// `agentz_custom_agent_save`'s `command` is a plain string; the saved agent lists.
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
            "agentz_custom_agent_save",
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

    let listed = client
        .call_tool(caller, "agentz_agent_list", json!({}))
        .await;
    let agents = listed.value["agents"].as_array().expect("agents");
    assert!(
        agents
            .iter()
            .any(|agent| agent["agentId"] == json!(agent_id) && agent["custom"] == json!(true)),
        "{agents:?}"
    );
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
            "agentz_cleanup_rules",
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
    assert_eq!(added.value["setting"], json!("Settings › Agents › mock"));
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
            from: ToolOrigin {
                machine: "devbox".into(),
                thread_id: None,
                title: String::new(),
                agent: "mock".into(),
            },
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
