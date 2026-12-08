//! Logging agents in: login sessions, URL logins relayed from the agent, and terminal
//! logins run on the server.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn login_sessions_log_in_and_close_with_their_client() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    // Never on the agent's own login.
    let error = client
        .request(Request::OpenLoginSession {
            agent_id: AgentId::new("mock"),
            account: None,
        })
        .await
        .expect_err("not on the agent's own login");
    assert!(
        error.message.contains("only on accounts it keeps"),
        "{error:?}"
    );
    let Response::LoginSessionOpened(login_session_id) = client
        .ok(Request::OpenLoginSession {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
        })
        .await
    else {
        panic!("expected a login session");
    };
    let connection = ConnectionId::LoginSession(login_session_id);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| !client.thread(connection).auth_methods().is_empty())
        .await;
    client
        .ok(Request::Authenticate {
            connection,
            method_id: acp::AuthMethodId::new("mock-login"),
            meta: None,
        })
        .await;
    client
        .wait_until(|client| {
            client
                .accounts("mock")
                .account(AccountId(1))
                .is_some_and(|account| account.settings.login_method.as_deref() == Some("Log In"))
        })
        .await;
    drop(client);

    let mut client = server.connect().await;
    // Closed when its client went away; give the server a moment to hear about it.
    let mut closed = false;
    for _ in 0..50 {
        if client
            .request(Request::SubscribeThread(connection))
            .await
            .is_err()
        {
            closed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(closed);
}

/// Codex's device-code login asks the client to open a URL (an elicitation) while
/// `authenticate` waits. The request reaches the app through the server, and so does the
/// answer.
#[tokio::test(flavor = "multi_thread")]
async fn url_logins_relay_the_agents_elicitation() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    // In the account's home, it's `login` there.
    command.env.insert("MOCK_LOGIN_FILE".into(), "login".into());
    let login_file = data_dir.path().join("accounts/mock/1/login");
    let Some(server) =
        TestServer::start_with_agent(data_dir, tempfile::tempdir().expect("temp dir"), command)
    else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let Response::LoginSessionOpened(login_session_id) = client
        .ok(Request::OpenLoginSession {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
        })
        .await
    else {
        panic!("expected a login session");
    };
    let connection = ConnectionId::LoginSession(login_session_id);
    client.subscribe_thread(connection).await;
    // The agent's words when its session asked for a login.
    client
        .wait_until(|client| client.thread(connection).auth_description().is_some())
        .await;
    assert_eq!(
        client
            .thread(connection)
            .auth_description()
            .map(|description| description.as_ref()),
        Some("Your code: MOCK-1234\n\nClick Log In.")
    );
    assert_eq!(client.thread(connection).logged_in(), Some(false));

    client
        .ok(Request::Authenticate {
            connection,
            method_id: acp::AuthMethodId::new("mock-browser-login"),
            meta: None,
        })
        .await;
    client
        .wait_until(|client| !client.thread(connection).elicitations().is_empty())
        .await;
    let thread = client.thread(connection);
    assert!(thread.is_authenticating());
    let elicitation = thread.elicitations()[0].clone();
    assert_eq!(
        elicitation.url(),
        Some("https://example.com/device?code=MOCK-1234")
    );

    client
        .ok(Request::RespondToElicitation {
            connection,
            elicitation: elicitation.id,
            action: acp::ElicitationAction::Accept(acp::ElicitationAcceptAction::new()),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            thread.logged_in() == Some(true)
                && !thread.is_authenticating()
                && thread.elicitations().is_empty()
        })
        .await;
    assert!(login_file.exists());
    let status = client.thread(connection).auth_status().cloned();
    assert_eq!(
        status
            .and_then(|status| status.account)
            .and_then(|account| account.email),
        Some("mock@example.com".to_string())
    );
}

/// Claude Agent and others log in by running a command in a terminal. It runs on the server's
/// machine, where the agent keeps its login, and the agent restarts logged in once it exits.
#[tokio::test(flavor = "multi_thread")]
async fn terminal_logins_run_on_the_server_and_restart_the_agent() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    // In the account's home, it's `login` there.
    command.env.insert("MOCK_LOGIN_FILE".into(), "login".into());
    let login_file = data_dir.path().join("accounts/mock/1/login");
    let Some(server) =
        TestServer::start_with_agent(data_dir, tempfile::tempdir().expect("temp dir"), command)
    else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let Response::LoginSessionOpened(login_session_id) = client
        .ok(Request::OpenLoginSession {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
        })
        .await
    else {
        panic!("expected a login session");
    };
    let connection = ConnectionId::LoginSession(login_session_id);
    client.subscribe_thread(connection).await;
    let method_id = acp::AuthMethodId::new("mock-terminal-login");
    // The agent reports its account apart from answering `initialize`, so it can say it's
    // logged out before its login methods are known.
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            thread.logged_in() == Some(false)
                && thread
                    .auth_methods()
                    .iter()
                    .any(|method| *method.id() == method_id)
        })
        .await;

    client
        .ok(Request::TerminalLogin {
            connection,
            method_id,
        })
        .await;
    let key = TerminalKey::Login(connection);
    client.subscribe_terminal(key.clone()).await;
    client.wait_for_screen(&key, "Press Enter to log in").await;
    client.type_into(&key, "\r").await;

    client
        .wait_until(|client| {
            !client.terminals.contains_key(&key)
                && client.thread(connection).logged_in() == Some(true)
        })
        .await;
    assert!(login_file.exists());
    assert_eq!(
        client
            .thread(connection)
            .login_notice()
            .map(|notice| notice.as_ref()),
        Some("Logged in.")
    );
    client
        .wait_until(|client| {
            client
                .accounts("mock")
                .account(AccountId(1))
                .is_some_and(|account| {
                    account.settings.login_method.as_deref() == Some("Log in in a terminal")
                })
        })
        .await;

    // A method that doesn't run in a terminal is refused.
    assert!(
        client
            .request(Request::TerminalLogin {
                connection,
                method_id: acp::AuthMethodId::new("mock-login"),
            })
            .await
            .is_err()
    );
}
