//! Limits from the quota an agent reports over ACP, and from the reader while it has none.

use super::*;

/// An agent advertising ACP's `quota` capability updates its account's windows over
/// `quota/status` and `quota/status_update` without calling the usage reader, preserves the
/// login identity the reader found, and schedules Continue at Reset from its -32003 reset
/// time.
#[tokio::test(flavor = "multi_thread")]
async fn quota_comes_from_the_agent_and_32003_continues_at_reset() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let external_login = data_dir.path().join("external-login");
    std::fs::write(&external_login, "").expect("log in the normal home");
    command.env.insert(
        "MOCK_LOGIN_FILE".into(),
        external_login.to_string_lossy().into_owned(),
    );
    command.env.insert("MOCK_QUOTA".into(), "1".into());
    let work = WORK;
    let home = account_home(data_dir.path(), work);
    std::fs::write(home.join("login"), "").expect("log in the account");
    let Some(server) = start_with_reader(data_dir, command) else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client
        .wait_until(|client| used(client, work) == Some(0.0))
        .await;

    // Break the reader after the initial login read; the running agent's quota must take over.
    std::fs::write(home.join("usage_fails"), "").expect("break reader");

    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = create_thread_on(&mut client, project_id, work).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| used(client, work) == Some(10.0))
        .await;
    let read = client
        .accounts("mock")
        .status(Some(work))
        .cloned()
        .expect("a read");
    assert_eq!(read.status.email.as_deref(), Some("work@example.com"));
    assert_eq!(read.status.plan.as_deref(), Some("Pro"));

    // At the limit, -32003's reset time schedules Continue at Reset even with the reader broken.
    client
        .ok(Request::UpdateAccount {
            agent_id: mock,
            account: Some(work),
            change: AccountChange::SetAtLimit(AtLimit::ContinueAtReset),
        })
        .await;
    let resets_at = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("time")
        .as_secs()
        + 3;
    std::fs::write(home.join("usage"), "100").expect("exhaust usage");
    std::fs::write(home.join("resets_at"), resets_at.to_string()).expect("set the reset");
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("again"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| continues_at(client, thread_id).is_some())
        .await;
    assert_eq!(
        continues_at(&client, thread_id),
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(resets_at))
    );
}

/// An agent with no quota to report yet, as Claude Agent before a session read its usage: the
/// reader still reads the account after each turn.
#[tokio::test(flavor = "multi_thread")]
async fn an_empty_quota_leaves_the_reading_to_the_reader() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_QUOTA".into(), "empty".into());
    let data_dir = tempfile::tempdir().expect("temp dir");
    let home = account_home(data_dir.path(), WORK);
    std::fs::write(home.join("login"), "").expect("log in the account");
    let Some(server) = start_with_reader(data_dir, command) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    // An account's quota is asked for only once the account was read.
    client
        .wait_until(|client| used(client, WORK) == Some(0.0))
        .await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = create_thread_on(&mut client, project_id, WORK).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| used(client, WORK) == Some(10.0))
        .await;
}
