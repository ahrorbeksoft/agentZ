//! Tests of what a failed turn leaves its thread saying: what went wrong, until the user
//! sends or retries.

use super::*;

fn failure(client: &TestClient, thread_id: ThreadId) -> Option<TurnFailure> {
    client.project_thread(thread_id)?.failure
}

async fn prompt(client: &mut TestClient, connection: ConnectionId, text: &str) {
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text(text),
            message_id: None,
        })
        .await;
}

/// A turn that lost its connection says so until it's retried. One the agent refused, one cut
/// at its output limit and one the user stopped aren't failures.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_says_what_its_turn_failed_with() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;

    prompt(&mut client, connection, "network-error").await;
    client
        .wait_until(|client| failure(client, thread_id).is_some())
        .await;
    assert_eq!(
        failure(&client, thread_id),
        Some(TurnFailure::ConnectionLost)
    );
    client.ok(Request::RetryMessage(connection)).await;
    client
        .wait_until(|client| {
            let turns = &client.thread(connection).state.finished_turns;
            failure(client, thread_id).is_none() && turns.len() == 2
        })
        .await;

    for (turns, ending) in [(3, "refuse"), (4, "max-tokens")] {
        prompt(&mut client, connection, ending).await;
        client
            .wait_until(|client| {
                client.thread(connection).state.finished_turns.len() == turns
                    && !client.thread(connection).is_working()
            })
            .await;
        assert_eq!(failure(&client, thread_id), None, "{ending}");
    }

    prompt(&mut client, connection, "running").await;
    client
        .wait_until(|client| client.thread(connection).is_working())
        .await;
    client.ok(Request::Cancel(connection)).await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    assert_eq!(failure(&client, thread_id), None, "stopped");
}

/// At its account's usage limit the thread says so, and so does its turn's record, however
/// the agent worded it.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_at_its_limit_says_so() {
    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let work = AccountId(1);
    let home = account_home(data_dir.path(), work);
    // Only the read says so: the agent answers as if its connection was lost.
    std::fs::write(
        home.join("windows"),
        json!([{"label": "5-hour", "used_percent": 100, "resets_in": 3600, "length": 5 * 3600}])
            .to_string(),
    )
    .expect("use the account up");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let Response::ThreadCreated(thread_id) = client
        .ok(Request::CreateThread {
            project_id,
            agent_id: AgentId::new("mock"),
            workspace: Default::default(),
            account: AccountChoice::Account(work),
            config_options: Vec::new(),
        })
        .await
    else {
        panic!("expected a thread");
    };
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    prompt(&mut client, connection, "network-error").await;
    client
        .wait_until(|client| failure(client, thread_id) == Some(TurnFailure::LimitReached))
        .await;
    client
        .wait_until(|client| {
            let turns = &client.thread(connection).state.finished_turns;
            turns
                .last()
                .and_then(|turn| turn.failure.as_ref())
                .is_some_and(|failure| failure.kind == TurnFailure::LimitReached)
        })
        .await;
}

/// A thread whose message waits on a login says so until its account is logged in, wherever
/// that was done: here in Settings. The message goes then, as after a login in the thread.
#[tokio::test(flavor = "multi_thread")]
async fn a_login_elsewhere_ends_login_needed() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    // In the account's home, it's `login` there.
    command.env.insert("MOCK_LOGIN_FILE".into(), "login".into());
    let data_dir = tempfile::tempdir().expect("temp dir");
    let Some(server) =
        TestServer::start_with_agent(data_dir, tempfile::tempdir().expect("temp dir"), command)
    else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    prompt(&mut client, connection, "hello").await;
    client
        .wait_until(|client| failure(client, thread_id) == Some(TurnFailure::LoginNeeded))
        .await;

    let Response::LoginSessionOpened(login) = client
        .ok(Request::OpenLoginSession {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
        })
        .await
    else {
        panic!("expected a login session");
    };
    let login = ConnectionId::LoginSession(login);
    client.subscribe_thread(login).await;
    client
        .wait_until(|client| client.thread(login).logged_in() == Some(false))
        .await;
    assert_eq!(
        failure(&client, thread_id),
        Some(TurnFailure::LoginNeeded),
        "still logged out"
    );
    client
        .ok(Request::Authenticate {
            connection: login,
            method_id: acp::AuthMethodId::new("mock-login"),
            meta: None,
        })
        .await;
    client
        .wait_until(|client| failure(client, thread_id).is_none())
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread).contains("Echo: hello")
        })
        .await;
    assert_eq!(failure(&client, thread_id), None);
    // What its agent said of the login before doesn't come back over the account's.
    assert_eq!(client.thread(connection).logged_in(), Some(true));
    let accounts = client.accounts("mock");
    assert_eq!(accounts.logged_in(Some(AccountId(1))), Some(true));
}
