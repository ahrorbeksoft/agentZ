//! The cards that are their own yes: a login card that becomes the account's login session
//! and folds once it logs in, a no that refuses the same ask until the user speaks, a
//! pairing card whose code goes only to the app that allowed it, and the MCP sign-in, which
//! this build doesn't have yet.

use agentz_protocol::network::{NetworkRequest, NetworkResponse};
use agentz_protocol::thread::{SetupAnswer, SetupKind};

use super::super::network::{THIS_NETWORK, connect_app, listen, pair};
use super::*;

/// A catalog server whose mock needs a login (`login` in the account's home): its first
/// account is logged in, so the thread runs, and a second one added here isn't.
fn login_server() -> Option<TestServer> {
    let mut command = mock_agent()?;
    command.env.insert("MOCK_LOGIN_FILE".into(), "login".into());
    let data_dir = tempfile::tempdir().expect("temp dir");
    let home = data_dir.path().join("accounts/mock/1");
    std::fs::create_dir_all(&home).expect("the account's home");
    std::fs::write(home.join("login"), "").expect("its login");
    let control = crate::AgentControl {
        executable: PathBuf::from("/bin/false"),
        socket: data_dir.path().join("server.sock"),
    };
    TestServer::start_with_control(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        Some(control),
    )
}

/// The open card's kind.
fn card_kind(client: &TestClient, connection: ConnectionId, card_id: u64) -> SetupKind {
    client
        .thread(connection)
        .state
        .setup_cards
        .iter()
        .find(|card| card.id == card_id)
        .expect("the card")
        .kind
        .clone()
}

/// "Sign in to Mock here?": Sign In opens the account's login session, which the app logs in
/// as the Login round's card would; the card folds to who logged in, the call answers, and
/// the change is logged with the agent's page.
#[tokio::test(flavor = "multi_thread")]
async fn a_login_card_logs_the_account_in_here() {
    let Some(server) = login_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let added = client
        .call_tool(
            caller.clone(),
            "agentz_account_add",
            json!({"agentId": "mock"}),
        )
        .await;
    assert_eq!(added.value["account"], json!(2), "{}", added.value);

    let mut app = server.connect().await;
    follow_threads(&mut app).await;
    let connection = ConnectionId::Thread(thread_id);
    app.subscribe_thread(connection).await;
    let id = call_started(
        &mut client,
        caller.clone(),
        "agentz_tool_call",
        json!({"name": "agentz_account_login", "arguments": {"agentId": "mock", "account": 2}}),
    )
    .await;
    let card_id = wait_for_card(&mut app, connection).await;
    let SetupKind::Login {
        name,
        session: None,
        ..
    } = card_kind(&app, connection, card_id)
    else {
        panic!("a login card, not yet started");
    };
    assert_eq!(name, "Mock");
    // It waits for the user to sign in, not for a yes.
    app.wait_until(move |client| {
        client.projects.as_ref().is_some_and(|projects| {
            projects.awaiting_input_threads.contains(&thread_id)
                && !projects.blocked_threads.contains(&thread_id)
        })
    })
    .await;

    app.ok(Request::AnswerSetupCard {
        thread_id,
        id: card_id,
        answer: SetupAnswer::SignIn,
    })
    .await;
    app.wait_until(|client| {
        matches!(
            card_kind(client, connection, card_id),
            SetupKind::Login {
                session: Some(_),
                ..
            }
        )
    })
    .await;
    let SetupKind::Login {
        session: Some(session),
        ..
    } = card_kind(&app, connection, card_id)
    else {
        unreachable!("waited for above");
    };
    let login = ConnectionId::LoginSession(session);
    app.subscribe_thread(login).await;
    app.wait_until(|client| !client.thread(login).auth_methods().is_empty())
        .await;
    app.ok(Request::Authenticate {
        connection: login,
        method_id: acp::AuthMethodId::new("mock-login"),
        meta: None,
    })
    .await;

    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);
    assert_eq!(result.value["loggedIn"], json!(true));
    assert_eq!(result.value["setting"], json!("Settings › Agents › Mock"));
    app.wait_until(|client| {
        client
            .thread(connection)
            .state
            .setup_cards
            .iter()
            .any(|card| {
                card.outcome
                    .as_deref()
                    .is_some_and(|outcome| outcome.starts_with("Logged in to Mock as "))
            })
    })
    .await;

    // Logged in now, asking again answers at once.
    let again = client
        .call_tool(
            caller,
            "agentz_account_login",
            json!({"agentId": "mock", "account": 2}),
        )
        .await;
    assert_eq!(again.value["loggedIn"], json!(true), "{}", again.value);
}

/// Not Now ends a login card: its session closes, the call hears the no, and the same ask
/// is refused until the user's next message.
#[tokio::test(flavor = "multi_thread")]
async fn not_now_ends_a_login_card() {
    let Some(server) = login_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    client
        .call_tool(
            caller.clone(),
            "agentz_account_add",
            json!({"agentId": "mock"}),
        )
        .await;
    let mut app = server.connect().await;
    let connection = ConnectionId::Thread(thread_id);
    app.subscribe_thread(connection).await;
    let arguments = json!({"agentId": "mock", "account": 2});
    let id = call_started(
        &mut client,
        caller.clone(),
        "agentz_account_login",
        arguments.clone(),
    )
    .await;
    let card_id = wait_for_card(&mut app, connection).await;
    app.ok(Request::AnswerSetupCard {
        thread_id,
        id: card_id,
        answer: SetupAnswer::SignIn,
    })
    .await;
    app.ok(Request::AnswerSetupCard {
        thread_id,
        id: card_id,
        answer: SetupAnswer::NotNow,
    })
    .await;
    let result = call_answered(&mut client, id).await;
    assert!(result.is_error);
    assert_eq!(result.value["code"], json!("user_declined"));
    let refused = client
        .call_tool(caller, "agentz_account_login", arguments)
        .await;
    assert_eq!(refused.value["code"], json!("user_declined"));
    // The card's session is gone with it.
    let open = server
        .handle
        .on_server(|server| server.login_session_count())
        .await;
    assert_eq!(open, 0);
}

/// A pairing card's Allow answers only the app that allowed it with the code; the card,
/// which never holds the code, folds once a device uses it, and the call names the device.
/// With nothing listening, the tool refuses before raising a card.
#[tokio::test(flavor = "multi_thread")]
async fn a_pairing_card_gives_its_code_only_to_the_app() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let refused = client
        .call_tool(caller.clone(), "agentz_device_pair", json!({}))
        .await;
    assert_eq!(refused.value["code"], json!("not_available"));

    let mut app = server.connect().await;
    let port = listen(&server, &mut app, THIS_NETWORK).await;
    let connection = ConnectionId::Thread(thread_id);
    app.subscribe_thread(connection).await;
    let id = call_started(
        &mut client,
        caller,
        "agentz_device_pair",
        json!({"browsers": true}),
    )
    .await;
    let card_id = wait_for_card(&mut app, connection).await;
    let Response::Network(NetworkResponse::Pairing(offer)) = app
        .ok(Request::AnswerSetupCard {
            thread_id,
            id: card_id,
            answer: SetupAnswer::Allow,
        })
        .await
    else {
        panic!("the app gets the code");
    };
    // No Tailscale serves the page here, so the code is for this machine's own browser.
    assert_eq!(
        offer.only_here.as_deref(),
        Some("Tailscale isn't installed.")
    );
    let card = format!("{:?}", app.thread(connection).state.setup_cards);
    assert!(!card.contains(&offer.code), "{card}");

    let paired = connect_app(port, None, pair(&offer.code))
        .await
        .expect("the code lets it in");
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);
    assert_eq!(result.value["paired"], json!("Studio"));
    assert_eq!(result.value["setting"], json!("Settings › Sharing"));
    assert!(!result.value.to_string().contains(&offer.code));
    drop(paired);
    let devices = match app.ok(Request::Network(NetworkRequest::Status)).await {
        Response::Network(NetworkResponse::Status(status)) => status.devices,
        response => panic!("unexpected response: {response:?}"),
    };
    assert_eq!(devices.len(), 1);
}

/// The MCP sign-in needs `design/mcp-auth`'s flow, which this build doesn't have: the tool
/// says so before raising a card, and only for a remote server.
#[tokio::test(flavor = "multi_thread")]
async fn the_mcp_sign_in_says_its_flow_is_missing() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let saved = client
        .call_tool(
            caller.clone(),
            "agentz_mcp_server_save",
            json!({"name": "linear", "url": "https://mcp.linear.app/mcp"}),
        )
        .await;
    assert!(!saved.is_error, "{}", saved.value);
    let failure = client
        .call_tool(
            caller.clone(),
            "agentz_mcp_server_sign_in",
            json!({"name": "linear"}),
        )
        .await;
    assert_eq!(failure.value["code"], json!("not_available"));
    let failure = client
        .call_tool(caller, "agentz_mcp_server_sign_in", json!({"name": "nope"}))
        .await;
    assert_eq!(failure.value["code"], json!("invalid_request"));
}

/// Allowed, Log Out answers once the login is gone from the account's home, though the session
/// it opens for it was still starting when it asked.
#[tokio::test(flavor = "multi_thread")]
async fn logging_out_waits_for_the_agent() {
    let Some(server) = login_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let added = client
        .call_tool(
            caller.clone(),
            "agentz_account_add",
            json!({"agentId": "mock"}),
        )
        .await;
    assert!(!added.is_error, "{}", added.value);
    let login = server.data_dir.path().join("accounts/mock/2/login");
    std::fs::write(&login, "").expect("its login");

    let mut user = server.connect().await;
    let connection = ConnectionId::Thread(thread_id);
    user.subscribe_thread(connection).await;
    let id = call_started(
        &mut client,
        caller,
        "agentz_account_log_out",
        json!({"agentId": "mock", "account": 2}),
    )
    .await;
    let card_id = wait_for_card(&mut user, connection).await;
    user.ok(Request::AnswerSetupCard {
        thread_id,
        id: card_id,
        answer: SetupAnswer::Allow,
    })
    .await;
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);
    assert_eq!(result.value["loggedOut"], json!(true));
    assert!(!login.exists());
}
