//! Pausing an account (design/upstream-features topic 10): its usage isn't read, nothing new
//! picks it, and threads already on it keep it.

use super::*;

/// The mock's two accounts, both logged in with logins of their own, read with its reader.
fn two_accounts(data_dir: &Path) {
    let agents = data_dir.join("agents");
    std::fs::create_dir_all(&agents).expect("create agents");
    std::fs::write(
        agents.join("accounts.json"),
        json!({"mock": {"accounts": [{"id": 1}, {"id": 2}], "last_id": 2}}).to_string(),
    )
    .expect("write accounts.json");
    let work = account_home(data_dir, AccountId(1));
    std::fs::write(work.join("login"), "").expect("log in the first");
    let side = account_home(data_dir, AccountId(2));
    std::fs::write(side.join("login"), "").expect("log in the second");
    std::fs::write(side.join("email"), "side@example.com").expect("its own email");
}

async fn pause(client: &mut TestClient, account: AccountId, paused: bool) {
    client
        .ok(Request::UpdateAccount {
            agent_id: AgentId::new("mock"),
            account: Some(account),
            change: AccountChange::SetPaused(paused),
        })
        .await;
}

fn used(client: &TestClient, account: AccountId) -> Option<f64> {
    client
        .accounts("mock")
        .status(Some(account))
        .and_then(|read| {
            read.status
                .windows
                .first()
                .map(|window| window.used_percent)
        })
}

fn account_of(client: &TestClient, thread_id: ThreadId) -> Option<AccountId> {
    client.project_thread(thread_id)?.account
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paused_account_isnt_read_or_picked_but_keeps_its_threads() {
    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    two_accounts(data_dir.path());
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let (work, side) = (AccountId(1), AccountId(2));
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    client
        .wait_until(|client| used(client, work) == Some(0.0) && used(client, side) == Some(0.0))
        .await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let create = |account| Request::CreateThread {
        project_id,
        agent_id: mock.clone(),
        workspace: Default::default(),
        account,
        config_options: Vec::new(),
    };
    let Response::ThreadCreated(on_side) = client.ok(create(AccountChoice::Account(side))).await
    else {
        panic!("expected a thread");
    };
    // Sent, it's no longer a draft, which pausing would move.
    client.wait_until_ready(on_side).await;
    client.prompt_and_wait(on_side, "hello").await;
    client
        .wait_until(|client| used(client, side) == Some(10.0))
        .await;
    client
        .ok(Request::UpdateAccount {
            agent_id: mock.clone(),
            account: Some(side),
            change: AccountChange::MakeDefault,
        })
        .await;

    pause(&mut client, side, true).await;
    client
        .wait_until(|client| client.accounts("mock").is_paused(Some(side)))
        .await;

    // New threads go to the next account, and none can be made on it.
    let Response::ThreadCreated(on_default) = client.ok(create(AccountChoice::Default)).await
    else {
        panic!("expected a thread");
    };
    client
        .subscribe_thread(ConnectionId::Thread(on_default))
        .await;
    client
        .wait_until(|client| account_of(client, on_default) == Some(work))
        .await;
    assert!(
        client
            .request(create(AccountChoice::Account(side)))
            .await
            .is_err()
    );
    assert!(
        client
            .request(Request::RefreshUsage {
                agent_id: mock.clone(),
                account: Some(side),
            })
            .await
            .is_err()
    );

    // The thread already on it keeps it and runs, but the turn doesn't read its usage, which
    // has gone up meanwhile.
    std::fs::write(
        server.data_dir.path().join("accounts/mock/2/windows"),
        json!([{"label": "5-hour", "used_percent": 40, "resets_in": 3600, "length": 5 * 3600}])
            .to_string(),
    )
    .expect("use more elsewhere");
    client.prompt_and_wait(on_side, "again").await;
    assert_eq!(account_of(&client, on_side), Some(side));
    client.settle(Duration::from_secs(2)).await;
    assert_eq!(used(&client, side), Some(10.0));

    // The tools leave it out, or name it paused.
    let capabilities = client
        .tool(on_default, "agentz_agent_capabilities", json!({}))
        .await;
    let agent = &capabilities["agents"][0];
    assert_eq!(agent["agentId"], json!("mock"), "{capabilities}");
    // With one account left to offer there's nothing to choose.
    assert!(agent.get("accounts").is_none(), "{capabilities}");
    let usage = client
        .tool(on_default, "agentz_usage_limits", json!({}))
        .await;
    let accounts = usage["agents"][0]["accounts"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(accounts.len(), 1, "{usage}");
    assert_eq!(accounts[0]["account"], json!("1"));
    assert_eq!(usage["agents"][0]["defaultAccount"], json!("1"));
    let list = client
        .tool(on_default, "agentz_account_list", json!({}))
        .await;
    let listed = &list["agents"][0];
    assert_eq!(listed["defaultAccount"], json!(1), "{list}");
    assert_eq!(listed["accounts"][1]["paused"], json!(true), "{list}");
    assert_eq!(listed["accounts"][0]["paused"], json!(false), "{list}");
    let refused = client
        .call_tool(
            ToolCaller::Thread(on_default),
            "agentz_thread_launch",
            json!({"agentId": "mock", "account": "2", "prompt": "hello"}),
        )
        .await;
    assert!(refused.is_error, "{}", refused.value);
    assert_eq!(refused.value["code"], json!("account_unavailable"));
    assert!(
        refused.value.to_string().contains("paused"),
        "{}",
        refused.value
    );

    // On again, it's read at once and takes New Threads again.
    pause(&mut client, side, false).await;
    client
        .wait_until(|client| used(client, side) == Some(40.0))
        .await;
    let Response::ThreadCreated(back) = client.ok(create(AccountChoice::Default)).await else {
        panic!("expected a thread");
    };
    client.subscribe_thread(ConnectionId::Thread(back)).await;
    client
        .wait_until(|client| account_of(client, back) == Some(side))
        .await;
}

/// A draft on an account that's paused moves to the account for new threads; with every
/// account paused, the agent says so.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_leaves_a_paused_account() {
    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    two_accounts(data_dir.path());
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
    ) else {
        return;
    };
    let (work, side) = (AccountId(1), AccountId(2));
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let draft = client.create_thread_in(project_id).await;
    client.wait_until_ready(draft).await;
    assert_eq!(account_of(&client, draft), Some(work));

    pause(&mut client, work, true).await;
    client
        .wait_until(|client| account_of(client, draft) == Some(side))
        .await;

    pause(&mut client, side, true).await;
    let all_paused = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(all_paused);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            matches!(
                client.thread(connection).status(),
                ConnectionStatus::Failed(error) if error.contains("Every Mock account is paused")
            )
        })
        .await;
}
