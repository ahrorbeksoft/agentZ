//! Secrets a setup tool leaves to the user with `{"ask": true}`: the card they're typed in,
//! the setting they go into with the rest of the call, and everywhere they must never be.

use agentz_protocol::mcp_servers::{McpServer, McpTransport};
use agentz_protocol::thread::{
    SECRET_SETTING_GONE, SECRET_SETTING_NOT_SAVED, SecretAnswer, SecretRequest, SecretStatus,
    SecretValue,
};

use super::app_calls::{peers, the_app};
use super::*;

const VALUE: &str = "docs-token-0123456789abcdef";

/// The user's app, watching the thread.
async fn the_user(server: &TestServer, connection: ConnectionId) -> TestClient {
    let mut user = server.connect().await;
    user.ok(Request::SubscribeSession).await;
    user.subscribe_thread(connection).await;
    user
}

/// The card that waits on the thread, once there is one.
async fn wait_for_secret_card(user: &mut TestClient, connection: ConnectionId) -> SecretRequest {
    user.wait_until(|user| user.thread(connection).has_pending_secret_request())
        .await;
    user.thread(connection)
        .secret_requests()
        .iter()
        .find(|request| request.is_pending())
        .expect("a card")
        .clone()
}

fn save(connection: ConnectionId, request: u64, values: &[(&str, &str)]) -> Request {
    Request::AnswerSecretRequest {
        connection,
        request,
        answer: SecretAnswer::Save {
            values: values
                .iter()
                .map(|(name, value)| (name.to_string(), SecretValue::new(value.to_string())))
                .collect(),
        },
    }
}

fn decline(connection: ConnectionId, request: u64) -> Request {
    Request::AnswerSecretRequest {
        connection,
        request,
        answer: SecretAnswer::Decline,
    }
}

/// The environment of the MCP server of this name, as it's kept, if there's such a server.
fn environment_of(server: &TestServer, name: &str) -> Option<Vec<(String, String)>> {
    let kept = std::fs::read(server.data_dir.path().join("mcp-servers.json")).ok()?;
    let servers: Vec<McpServer> = serde_json::from_slice(&kept).expect("the servers");
    let server = servers.into_iter().find(|server| server.name == name)?;
    match server.transport {
        McpTransport::Local { mut env, .. } => {
            env.sort();
            Some(env)
        }
        transport => panic!("a local server: {transport:?}"),
    }
}

fn pairs(entries: &[(&str, &str)]) -> Vec<(String, String)> {
    entries
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

fn docs_server() -> Value {
    json!({
        "name": "docs",
        "command": "docs-server",
        "env": {
            "DOCS_TOKEN": {"ask": true, "label": "Docs token"},
            "MODE": "fast",
        },
    })
}

/// The values typed land in the setting with the call's own, at once and by nothing before,
/// and the agent, the thread, the activity log and the server's files other than the setting's
/// never have them.
#[tokio::test(flavor = "multi_thread")]
async fn a_typed_secret_goes_into_its_setting_alone() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let connection = ConnectionId::Thread(thread_id);
    let mut user = the_user(&server, connection).await;

    let id = call_started(
        &mut client,
        caller.clone(),
        "agentz_tool_call",
        json!({"name": "agentz_mcp_server_save", "arguments": docs_server()}),
    )
    .await;
    let card = wait_for_secret_card(&mut user, connection).await;
    assert_eq!(card.label, "Docs token (DOCS_TOKEN)");
    assert!(
        card.reason.contains("the MCP server docs") && card.reason.contains("docs-server"),
        "{}",
        card.reason
    );
    assert_eq!(card.fields.len(), 1);
    assert!(card.fields[0].secret);
    let setting = card.setting.as_ref().expect("its setting");
    assert_eq!(setting.kept_in, "Settings › MCP Servers");
    // Nothing of the server is there yet.
    assert_eq!(environment_of(&server, "docs"), None);

    user.ok(save(connection, card.id, &[("DOCS_TOKEN", VALUE)]))
        .await;
    assert_eq!(
        environment_of(&server, "docs"),
        Some(pairs(&[("DOCS_TOKEN", VALUE), ("MODE", "fast")]))
    );
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);
    assert_eq!(result.value["status"], json!("saved"));
    assert_eq!(result.value["saved"], json!("docs"));
    assert_eq!(result.value["secretsSet"], json!(["DOCS_TOKEN"]));
    assert_eq!(result.value["setting"], json!("Settings › MCP Servers"));
    assert!(result.value["activityId"].is_u64(), "{}", result.value);
    assert!(!result.value.to_string().contains(VALUE));

    user.wait_until(|user| {
        user.thread(connection).secret_requests()[0].status == SecretStatus::Set
    })
    .await;
    let thread = serde_json::to_string(user.thread(connection)).expect("JSON");
    assert!(!thread.contains(VALUE), "{thread}");
    assert!(
        user.thread(connection).secret_requests()[0]
            .files
            .is_empty()
    );
    let activity = client
        .call_tool(caller, "agentz_activity_list", json!({}))
        .await;
    let logged = activity.value.to_string();
    assert!(logged.contains("Save the MCP server docs"), "{logged}");
    assert!(!logged.contains(VALUE), "{logged}");
    // The setting's own file has it, as one entered in Settings, and no other has.
    let kept = files_with(server.data_dir.path(), VALUE);
    assert_eq!(kept, [server.data_dir.path().join("mcp-servers.json")]);
}

/// The files under `dir` that hold the text.
fn files_with(dir: &Path, text: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_with(&path, text));
        } else if std::fs::read(&path)
            .is_ok_and(|bytes| String::from_utf8_lossy(&bytes).contains(text))
        {
            found.push(path);
        }
    }
    found
}

/// An account's environment and a custom agent's take their secrets the same way, several in
/// one card.
#[tokio::test(flavor = "multi_thread")]
async fn environments_take_typed_secrets() {
    let Some(server) = catalog_server() else {
        return;
    };
    let Some(mock) = mock_agent() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let connection = ConnectionId::Thread(thread_id);
    let mut user = the_user(&server, connection).await;

    let id = call_started(
        &mut client,
        caller.clone(),
        "agentz_account_env",
        json!({"agentId": "mock", "account": 1, "add": {
            "FIRST_TOKEN": {"ask": true},
            "SECOND_TOKEN": {"ask": true, "label": "The second"},
            "MODE": "fast",
        }}),
    )
    .await;
    let card = wait_for_secret_card(&mut user, connection).await;
    assert_eq!(card.label, "Secrets for Mock's environment");
    let labels: Vec<&str> = card
        .fields
        .iter()
        .map(|field| field.label.as_str())
        .collect();
    assert_eq!(labels, ["FIRST_TOKEN", "The second (SECOND_TOKEN)"]);
    user.ok(save(
        connection,
        card.id,
        &[("FIRST_TOKEN", VALUE), ("SECOND_TOKEN", "short")],
    ))
    .await;
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);
    let environment = |user: &TestClient| {
        let accounts = user.accounts("mock");
        let own = accounts
            .account(AccountId(1))
            .map(|account| account.settings.clone())
            .unwrap_or_default();
        accounts.with_shared(Some(AccountId(1)), own).env
    };
    user.wait_until(|user| environment(user).len() == 3).await;
    let kept = ValuesOf::Account(AgentId::new("mock"), Some(AccountId(1)));
    assert_eq!(
        user.setting_values(kept).await,
        pairs(&[
            ("FIRST_TOKEN", VALUE),
            ("MODE", "fast"),
            ("SECOND_TOKEN", "short")
        ])
    );

    let id = call_started(
        &mut client,
        caller,
        "agentz_agent_custom_save",
        json!({
            "name": "Helper Agent",
            "command": mock.path.to_string_lossy(),
            "args": mock.args,
            "env": {"HELPER_TOKEN": {"ask": true}},
        }),
    )
    .await;
    let card = wait_for_secret_card(&mut user, connection).await;
    user.ok(save(connection, card.id, &[("HELPER_TOKEN", VALUE)]))
        .await;
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);
    let agent_id = result.value["agentId"].as_str().expect("the agent's id");
    let kept = std::fs::read(server.data_dir.path().join("agents/custom.json")).expect("kept");
    let agents: Value = serde_json::from_slice(&kept).expect("JSON");
    assert_eq!(
        agents[agent_id]["command"]["env"]["HELPER_TOKEN"],
        json!(VALUE)
    );
}

/// Declined, nothing of the call is done, and the agent hears it wasn't.
#[tokio::test(flavor = "multi_thread")]
async fn a_declined_secret_changes_nothing() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let connection = ConnectionId::Thread(thread_id);
    let mut user = the_user(&server, connection).await;
    let id = call_started(&mut client, caller, "agentz_mcp_server_save", docs_server()).await;
    let card = wait_for_secret_card(&mut user, connection).await;
    user.ok(decline(connection, card.id)).await;
    let result = call_answered(&mut client, id).await;
    assert!(result.is_error, "{}", result.value);
    assert_eq!(result.value["code"], json!("user_declined"));
    assert_eq!(environment_of(&server, "docs"), None);
}

/// A setting that can't be written leaves the card open, saying it wasn't saved, and the same
/// answer saves once it can.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_write_leaves_the_card_for_another_try() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let connection = ConnectionId::Thread(thread_id);
    let mut user = the_user(&server, connection).await;
    let id = call_started(&mut client, caller, "agentz_mcp_server_save", docs_server()).await;
    let card = wait_for_secret_card(&mut user, connection).await;

    // A file can't be put in place of a folder with something in it.
    let path = server.data_dir.path().join("mcp-servers.json");
    std::fs::remove_file(&path).ok();
    std::fs::create_dir_all(path.join("in-the-way")).expect("a folder in the way");
    let answer = save(connection, card.id, &[("DOCS_TOKEN", VALUE)]);
    let error = user
        .request(answer.clone())
        .await
        .expect_err("it can't be written");
    assert!(
        error.message.contains(SECRET_SETTING_NOT_SAVED),
        "{}",
        error.message
    );
    assert!(!error.message.contains(VALUE));
    assert!(user.thread(connection).secret_requests()[0].is_pending());
    assert_eq!(environment_of(&server, "docs"), None);

    std::fs::remove_dir_all(&path).expect("the folder goes");
    user.ok(answer).await;
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);
    assert!(environment_of(&server, "docs").is_some());
}

/// A server that was removed while its card waited isn't made anew from what an edit named:
/// nothing is saved, and the user and the agent hear so.
#[tokio::test(flavor = "multi_thread")]
async fn a_setting_that_went_meanwhile_isnt_made_anew() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let connection = ConnectionId::Thread(thread_id);
    let mut user = the_user(&server, connection).await;
    let made = client
        .call_tool(
            caller.clone(),
            "agentz_mcp_server_save",
            json!({"name": "docs", "command": "docs-server", "args": ["--all"]}),
        )
        .await;
    assert!(!made.is_error, "{}", made.value);
    let id = call_started(&mut client, caller, "agentz_mcp_server_save", docs_server()).await;
    let card = wait_for_secret_card(&mut user, connection).await;
    user.ok(Request::DeleteMcpServer("docs".into())).await;
    let error = user
        .request(save(connection, card.id, &[("DOCS_TOKEN", VALUE)]))
        .await
        .expect_err("it's gone");
    assert!(
        error.message.contains(SECRET_SETTING_GONE),
        "{}",
        error.message
    );
    let result = call_answered(&mut client, id).await;
    assert!(result.is_error, "{}", result.value);
    assert_eq!(environment_of(&server, "docs"), None);
}

/// A secret is typed for the machine that keeps it, so a call for another one is refused
/// before any card, as is one for Shared, which the app keeps, and what the relay brings.
#[tokio::test(flavor = "multi_thread")]
async fn a_secret_isnt_asked_for_another_machine() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let connection = ConnectionId::Thread(thread_id);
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
    app.subscribe_thread(connection).await;
    for (key, value, names) in [
        ("machine", "devbox", "Settings › MCP Servers on devbox"),
        ("scope", "shared", "Settings › Shared"),
    ] {
        let mut arguments = docs_server();
        arguments[key] = json!(value);
        let refused = client
            .call_tool(caller.clone(), "agentz_mcp_server_save", arguments)
            .await;
        assert!(refused.is_error, "{}", refused.value);
        assert_eq!(refused.value["code"], json!("capability_denied"));
        let message = refused.value["message"].as_str().unwrap_or_default();
        assert!(
            message.contains("DOCS_TOKEN") && message.contains(names),
            "{message}"
        );
    }
    let relayed = app
        .request(Request::RunApprovedTool {
            name: "agentz_mcp_server_save".into(),
            arguments: docs_server(),
        })
        .await
        .expect_err("nobody to ask here");
    assert!(
        relayed.message.contains("DOCS_TOKEN"),
        "{}",
        relayed.message
    );
    assert!(app.thread(connection).secret_requests().is_empty());
    assert!(app.thread(connection).state.setup_cards.is_empty());
}

/// An agent's call that stops waiting leaves its card, which is one with the same call made
/// again, and hides its row's call behind it; the agent hears in a message once it's saved.
#[tokio::test(flavor = "multi_thread")]
async fn the_card_outlives_the_call_that_asked() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_MCP_ACP".into(), "1".into());
    let data_dir = tempfile::tempdir().expect("temp dir");
    let control = crate::AgentControl {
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
    server
        .handle
        .on_server(|server| {
            server.set_setup_times(Duration::from_millis(100), Duration::from_secs(60))
        })
        .await;
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    let prompt = format!("mcp-reported 1 agentz_mcp_server_save {}", docs_server());
    for _ in 0..2 {
        client.prompt_and_wait(thread_id, &prompt).await;
    }
    let requests = client.thread(connection).secret_requests();
    assert_eq!(requests.len(), 1, "the same ask is the same card");
    assert!(requests[0].is_pending());
    assert!(requests[0].tool_call_id.is_some());
    let answers = agent_text(client.thread(connection));
    assert_eq!(answers.matches("waiting_for_user").count(), 2, "{answers}");

    let request = requests[0].id;
    client
        .ok(save(connection, request, &[("DOCS_TOKEN", VALUE)]))
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && thread.entries().iter().any(|entry| {
                    matches!(entry, Entry::UserMessage(text)
                        if text.starts_with("The user answered your agentz_mcp_server_save card")
                            && text.contains(r#""status":"saved""#))
                })
        })
        .await;
    let thread = serde_json::to_string(client.thread(connection)).expect("JSON");
    assert!(!thread.contains(VALUE));
    assert!(environment_of(&server, "docs").is_some());

    // Stopping the turn that asked closes its card, with nothing done.
    client.ok(Request::DeleteMcpServer("docs".into())).await;
    server
        .handle
        .on_server(|server| {
            server.set_setup_times(Duration::from_secs(50), Duration::from_secs(60))
        })
        .await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text(&prompt),
            message_id: None,
        })
        .await;
    let card = wait_for_secret_card(&mut client, connection).await;
    client.ok(Request::Cancel(connection)).await;
    client
        .wait_until(|client| !client.thread(connection).has_pending_secret_request())
        .await;
    client
        .request(save(connection, card.id, &[("DOCS_TOKEN", VALUE)]))
        .await
        .expect_err("its card closed");
    assert_eq!(environment_of(&server, "docs"), None);
}

/// Changes the custom agent `mock` as the thread's agent, asking for the variable, and types it
/// as the user.
async fn give_the_mock_a_secret(
    server: &TestServer,
    client: &mut TestClient,
    connection: ConnectionId,
    variable: &str,
) {
    let ConnectionId::Thread(thread_id) = connection else {
        unreachable!()
    };
    let caller = tool_token(server, thread_id).await;
    let mock = mock_agent().expect("the mock");
    let mut asker = server.connect().await;
    let id = call_started(
        &mut asker,
        caller,
        "agentz_agent_custom_save",
        json!({
            "agentId": "mock",
            "name": "Mock",
            "command": mock.path.to_string_lossy(),
            "env": {variable: {"ask": true}},
        }),
    )
    .await;
    let card = wait_for_secret_card(client, connection).await;
    client
        .ok(save(connection, card.id, &[(variable, VALUE)]))
        .await;
    let result = call_answered(&mut asker, id).await;
    assert!(!result.is_error, "{}", result.value);
}

/// An agent that changes a custom agent whose secret the user typed doesn't get it from what a
/// command that doesn't start prints; what one of its own prints it does.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_change_doesnt_tell_a_kept_secret() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    give_the_mock_a_secret(&server, &mut client, connection, "HELPER_TOKEN").await;

    let caller = tool_token(&server, thread_id).await;
    let mut asker = server.connect().await;
    let failed = asker
        .call_tool(
            caller.clone(),
            "agentz_agent_custom_save",
            json!({"agentId": "mock", "name": "Mock", "command": "/bin/sh",
                   "args": ["-c", "env >&2; exit 1"]}),
        )
        .await;
    assert!(failed.is_error, "{}", failed.value);
    let message = failed.value["message"].as_str().unwrap_or_default();
    assert!(message.contains("didn't start"), "{message}");
    assert!(!message.contains(VALUE), "{message}");

    let failed = asker
        .call_tool(
            caller,
            "agentz_agent_custom_save",
            json!({"name": "Other", "command": "/bin/sh", "env": {"MODE": "fast"},
                   "args": ["-c", "echo no such module >&2; exit 1"]}),
        )
        .await;
    assert!(failed.is_error, "{}", failed.value);
    let message = failed.value["message"].as_str().unwrap_or_default();
    assert!(message.contains("no such module"), "{message}");
}

/// The agent's sessions and its terminal logins run with the secret typed for it, and no
/// client sees it in the thread or the login.
#[tokio::test(flavor = "multi_thread")]
async fn an_agents_secret_reaches_it_but_not_its_threads_clients() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    // In the account's home, it's `login` there. Its terminal login notes HTTPS_PROXY beside
    // it, whatever that holds.
    command.env.insert("MOCK_LOGIN_FILE".into(), "login".into());
    let data_dir = tempfile::tempdir().expect("temp dir");
    let home = account_home(data_dir.path(), AccountId(1));
    std::fs::write(home.join("login"), "").expect("logged in");
    let control = crate::AgentControl {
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
    let asking = client.create_thread(&server).await;
    client.wait_until_ready(asking).await;
    give_the_mock_a_secret(
        &server,
        &mut client,
        ConnectionId::Thread(asking),
        "HTTPS_PROXY",
    )
    .await;

    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client
        .prompt_and_wait(thread_id, "variable HTTPS_PROXY")
        .await;
    let answer = agent_text(client.thread(connection));
    assert!(
        answer.contains(&format!("Variable: {} characters", VALUE.len())),
        "{answer}"
    );
    let seen = serde_json::to_string(client.thread(connection)).expect("JSON");
    assert!(!seen.contains(VALUE), "{seen}");

    std::fs::remove_file(home.join("login")).expect("logged out");
    let Response::LoginSessionOpened(login_session_id) = client
        .ok(Request::OpenLoginSession {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
        })
        .await
    else {
        panic!("expected a login session");
    };
    let login = ConnectionId::LoginSession(login_session_id);
    client.subscribe_thread(login).await;
    let method_id = acp::AuthMethodId::new("mock-terminal-login");
    client
        .wait_until(|client| {
            client
                .thread(login)
                .auth_methods()
                .iter()
                .any(|method| *method.id() == method_id)
        })
        .await;
    client
        .ok(Request::TerminalLogin {
            connection: login,
            method_id,
        })
        .await;
    let key = TerminalKey::Login(login);
    client.subscribe_terminal(key.clone()).await;
    client.wait_for_screen(&key, "Press Enter to log in").await;
    client.type_into(&key, "\r").await;
    client
        .wait_until(|client| client.thread(login).logged_in() == Some(true))
        .await;
    let noted = std::fs::read_to_string(home.join("proxies")).expect("its login noted it");
    assert!(noted.contains(&format!("login {VALUE}")), "{noted}");
    let seen = serde_json::to_string(client.thread(login)).expect("JSON");
    assert!(!seen.contains(VALUE), "{seen}");
}
