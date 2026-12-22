//! Reading accounts' logins, identities and usage, and continuing threads a usage limit
//! stopped once it resets.

use super::*;

/// Gives the mock agent an agentZ account before the server starts.
pub(super) fn add_an_account_before_start(data_dir: &Path) -> AccountId {
    let agents = data_dir.join("agents");
    std::fs::create_dir_all(&agents).expect("create agents");
    std::fs::write(
        agents.join("accounts.json"),
        json!({"mock": {"accounts": [{"id": 1}], "last_id": 1}}).to_string(),
    )
    .expect("write accounts.json");
    AccountId(1)
}

/// Where the agent's sessions open while it's logged out, as Claude's do, its status command
/// checks the login instead: as the agent's settings open, and after a login or logout.
#[tokio::test(flavor = "multi_thread")]
async fn status_commands_check_logins_where_sessions_open_logged_out() {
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
    command
        .env
        .insert("MOCK_OPENS_LOGGED_OUT".into(), "1".into());
    // As Claude's adapter takes `--cli auth status --json` after its script.
    let description = crate::AgentDescription {
        login_check: crate::LoginCheck::Command(crate::StatusCommand {
            program: None,
            args: vec!["--status".into()],
            after_agent_args: true,
            logged_in: crate::LoggedIn::Pointer("/logged_in".into()),
        }),
        ..mock_accounts()
    };
    let work = add_an_account_before_start(data_dir.path());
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
    let Response::LoginSessionOpened(login_session_id) = client
        .ok(Request::OpenLoginSession {
            agent_id: AgentId::new("mock"),
            account: Some(work),
        })
        .await
    else {
        panic!("expected a login session");
    };
    let login = ConnectionId::LoginSession(login_session_id);
    client.subscribe_thread(login).await;
    // Its session opened, but neither the account nor its login session claims to be logged in.
    client
        .wait_until(|client| {
            client.thread(login).status() == &ConnectionStatus::Ready
                && client.thread(login).logged_in() == Some(false)
                && client.account_logged_in(Some(work)) == Some(false)
        })
        .await;

    client
        .ok(Request::Authenticate {
            connection: login,
            method_id: acp::AuthMethodId::new("mock-login"),
            meta: None,
        })
        .await;
    client
        .wait_until(|client| {
            client.thread(login).logged_in() == Some(true)
                && client.account_logged_in(Some(work)) == Some(true)
        })
        .await;
    client.ok(Request::Logout(login)).await;
    client
        .wait_until(|client| {
            client.thread(login).logged_in() == Some(false)
                && client.account_logged_in(Some(work)) == Some(false)
        })
        .await;
}

/// Each account's identity and limits are read with its agent's reader: as an app opens, after
/// each turn on the account, and on demand. A logged-out account keeps what was read before.
#[tokio::test(flavor = "multi_thread")]
async fn accounts_read_their_identity_and_limits() {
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
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let work = add_an_account_before_start(data_dir.path());
    let home = account_home(data_dir.path(), work);
    std::fs::write(home.join("login"), "").expect("log in the account");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    let used = |client: &TestClient, account| {
        client.accounts("mock").status(account).and_then(|read| {
            read.status
                .windows
                .first()
                .map(|window| window.used_percent)
        })
    };

    // An app opened, so every account is read.
    client.ok(Request::SubscribeSession).await;
    client
        .wait_until(|client| used(client, Some(work)) == Some(0.0))
        .await;
    let read = client
        .accounts("mock")
        .status(Some(work))
        .cloned()
        .expect("a read");
    assert_eq!(read.status.email.as_deref(), Some("work@example.com"));
    assert_eq!(read.status.plan.as_deref(), Some("Pro"));
    assert!(read.status.windows[0].resets_at.is_some());
    assert_eq!(client.account_logged_in(Some(work)), Some(true));

    let project_id = client.add_project(server.project_dir.path()).await;
    let Response::ThreadCreated(thread_id) = client
        .ok(Request::CreateThread {
            project_id,
            agent_id: mock.clone(),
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
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| used(client, Some(work)) == Some(10.0))
        .await;

    std::fs::write(home.join("usage"), "55").expect("use more elsewhere");
    client
        .ok(Request::RefreshUsage {
            agent_id: mock.clone(),
            account: Some(work),
        })
        .await;
    client
        .wait_until(|client| used(client, Some(work)) == Some(55.0))
        .await;

    std::fs::remove_file(home.join("login")).expect("log out elsewhere");
    client
        .ok(Request::RefreshUsage {
            agent_id: mock.clone(),
            account: Some(work),
        })
        .await;
    client
        .wait_until(|client| client.account_logged_in(Some(work)) == Some(false))
        .await;
    assert_eq!(used(&client, Some(work)), Some(55.0));
    assert!(
        client
            .request(Request::RefreshUsage {
                agent_id: mock,
                account: Some(AccountId(9)),
            })
            .await
            .is_err()
    );
}

/// An added account whose first read finds the email of one already listed is that account
/// again: it's removed with its folder, and named as the duplicate. Another login stays.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_logged_in_twice_is_not_added() {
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
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let first = add_an_account_before_start(data_dir.path());
    let first_home = data_dir
        .path()
        .join("accounts/mock")
        .join(first.to_string());
    std::fs::create_dir_all(&first_home).expect("create the account's home");
    std::fs::write(first_home.join("login"), "").expect("log in the account");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let email = |client: &TestClient, account| {
        client
            .accounts("mock")
            .status(account)
            .and_then(|read| read.status.email.clone())
    };
    client
        .wait_until(|client| email(client, Some(first)).is_some())
        .await;

    let log_in = async |client: &mut TestClient, account: AccountId| {
        let Response::LoginSessionOpened(login_session_id) = client
            .ok(Request::OpenLoginSession {
                agent_id: mock.clone(),
                account: Some(account),
            })
            .await
        else {
            panic!("expected a login session");
        };
        let login = ConnectionId::LoginSession(login_session_id);
        client.subscribe_thread(login).await;
        client
            .wait_until(|client| client.thread(login).status() == &ConnectionStatus::AuthRequired)
            .await;
        client
            .ok(Request::Authenticate {
                connection: login,
                method_id: acp::AuthMethodId::new("mock-login"),
                meta: None,
            })
            .await;
    };

    // The same login as the first account's.
    let Response::AccountAdded(again) = client.ok(Request::AddAccount(mock.clone())).await else {
        panic!("expected an account");
    };
    let home = server
        .data_dir
        .path()
        .join("accounts/mock")
        .join(again.to_string());
    assert!(home.exists());
    log_in(&mut client, again).await;
    client
        .wait_until(|client| client.accounts("mock").account(again).is_none())
        .await;
    assert_eq!(
        client.accounts("mock").duplicate,
        Some(DuplicateLogin {
            account: again,
            email: "mock@example.com".into(),
        })
    );
    assert!(!home.exists());

    // Another login.
    let Response::AccountAdded(work) = client.ok(Request::AddAccount(mock.clone())).await else {
        panic!("expected an account");
    };
    let home = server
        .data_dir
        .path()
        .join("accounts/mock")
        .join(work.to_string());
    std::fs::write(home.join("email"), "work@example.com").expect("give it its own login");
    log_in(&mut client, work).await;
    client
        .wait_until(|client| email(client, Some(work)).as_deref() == Some("work@example.com"))
        .await;
    assert_eq!(
        client
            .accounts("mock")
            .duplicate
            .map(|duplicate| duplicate.account),
        Some(again)
    );
}

/// A read that fails says why on the account until one works, which Refresh Usage starts.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_read_says_why_until_one_works() {
    let Some(command) = mock_agent() else {
        return;
    };
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let Some(server) = TestServer::start_with_description(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let Response::AccountAdded(account) = client.ok(Request::AddAccount(mock.clone())).await else {
        panic!("expected an account");
    };
    let home = server
        .data_dir
        .path()
        .join("accounts/mock")
        .join(account.to_string());
    std::fs::write(home.join("email"), "work@example.com").expect("give it its own login");
    std::fs::write(home.join("usage_fails"), "").expect("make its reads fail");
    client
        .ok(Request::RefreshUsage {
            agent_id: mock.clone(),
            account: Some(account),
        })
        .await;
    let read_error = |client: &TestClient| {
        client
            .accounts("mock")
            .account(account)
            .and_then(|account| account.read_error.clone())
    };
    client
        .wait_until(|client| read_error(client).is_some())
        .await;
    assert!(
        read_error(&client).is_some_and(|error| error.contains("exited")),
        "{:?}",
        read_error(&client)
    );
    assert_eq!(client.accounts("mock").status(Some(account)), None);

    std::fs::remove_file(home.join("usage_fails")).expect("let its reads work");
    client
        .ok(Request::RefreshUsage {
            agent_id: mock,
            account: Some(account),
        })
        .await;
    client
        .wait_until(|client| client.accounts("mock").status(Some(account)).is_some())
        .await;
    assert_eq!(read_error(&client), None);
}

/// Only an account Add Account made is taken for a duplicate: one listed before, whose read
/// finds another listed account's login, stays with its folder.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_listed_before_is_never_removed_as_a_duplicate() {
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
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    std::fs::create_dir_all(data_dir.path().join("agents")).expect("create agents");
    std::fs::write(
        data_dir.path().join("agents/accounts.json"),
        json!({"mock": {"accounts": [{"id": 1}, {"id": 2}], "last_id": 2}}).to_string(),
    )
    .expect("write accounts.json");
    let (first, work) = (AccountId(1), AccountId(2));
    // Without an `email` file, each is mock@example.com.
    let home = data_dir.path().join("accounts/mock").join(work.to_string());
    for account in [first, work] {
        let home = data_dir
            .path()
            .join("accounts/mock")
            .join(account.to_string());
        std::fs::create_dir_all(&home).expect("create the account's home");
        std::fs::write(home.join("login"), "").expect("log in the account");
    }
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
    let email = |client: &TestClient, account| {
        client
            .accounts("mock")
            .status(account)
            .and_then(|read| read.status.email.clone())
    };
    client
        .wait_until(|client| {
            email(client, Some(first)).is_some() && email(client, Some(work)).is_some()
        })
        .await;
    assert_eq!(email(&client, Some(work)), email(&client, Some(first)));
    assert!(client.accounts("mock").account(work).is_some());
    assert_eq!(client.accounts("mock").duplicate, None);
    assert!(home.exists());
}

/// An account is read again soon after the earliest reset its read names, so the app doesn't
/// show what was used before the reset until the next 5-minute refresh.
#[tokio::test(flavor = "multi_thread")]
async fn accounts_are_read_again_at_their_reset() {
    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let work = add_an_account_before_start(data_dir.path());
    let home = account_home(data_dir.path(), work);
    std::fs::write(home.join("login"), "").expect("log in the account");
    std::fs::write(home.join("usage"), "40").expect("use some of the window");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let used = |client: &TestClient| {
        client.accounts("mock").status(Some(work)).and_then(|read| {
            read.status
                .windows
                .first()
                .map(|window| window.used_percent)
        })
    };
    // After the first read, which comes as the app opens. It's read again 5 seconds after.
    let resets_at = SystemTime::now() + Duration::from_secs(3);
    let seconds = resets_at
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs();
    std::fs::write(home.join("resets_at"), seconds.to_string()).expect("set the reset");

    client.ok(Request::SubscribeSession).await;
    client.wait_until(|client| used(client) == Some(40.0)).await;
    // Without another read, it would say 40% until the refresh 5 minutes on.
    client.wait_until(|client| used(client) == Some(0.0)).await;
    let read_at = client
        .accounts("mock")
        .status(Some(work))
        .map(|read| read.read_at)
        .expect("a read");
    assert!(read_at >= resets_at);
}

/// An agent whose vendor asks not to be polled (Antigravity's) isn't read as an app opens: only
/// when asked, after logins and turns, and at its resets, so no window shows "Resetting" until
/// the next turn.
#[tokio::test(flavor = "multi_thread")]
async fn agents_that_arent_polled_are_read_when_asked_and_at_resets() {
    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        no_usage_polling: true,
        ..mock_accounts()
    };
    let work = add_an_account_before_start(data_dir.path());
    let home = account_home(data_dir.path(), work);
    std::fs::write(home.join("login"), "").expect("log in the account");
    std::fs::write(home.join("usage"), "40").expect("use some of the window");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let read_at = |client: &TestClient| {
        client
            .accounts("mock")
            .status(Some(work))
            .map(|read| read.read_at)
    };

    client.ok(Request::SubscribeSession).await;
    // A polled agent's accounts would be read by now, a few seconds apart.
    tokio::time::sleep(Duration::from_secs(5)).await;
    // Takes in what the server sent meanwhile.
    client.ok(Request::SubscribeSession).await;
    assert_eq!(read_at(&client), None);

    let resets_at = SystemTime::now() + Duration::from_secs(3);
    let seconds = resets_at
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs();
    std::fs::write(home.join("resets_at"), seconds.to_string()).expect("set the reset");
    client
        .ok(Request::RefreshUsage {
            agent_id: AgentId::new("mock"),
            account: Some(work),
        })
        .await;
    client.wait_until(|client| read_at(client).is_some()).await;
    assert!(read_at(&client).is_some_and(|read_at| read_at < resets_at));
    // Read again 5 seconds past its reset.
    client
        .wait_until(|client| read_at(client).is_some_and(|read_at| read_at >= resets_at))
        .await;
}

/// An app that opens after a reset a non-polled agent's read names reads that account, but
/// not one whose read is only old.
#[tokio::test(flavor = "multi_thread")]
async fn agents_that_arent_polled_are_read_as_an_app_opens_after_a_reset() {
    use agentz_protocol::accounts::{AccountStatus, LimitWindow, StatusRead};

    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        no_usage_polling: true,
        ..mock_accounts()
    };
    let now = SystemTime::now();
    let hour = Duration::from_secs(3600);
    let read = |resets_at: SystemTime| {
        serde_json::to_value(StatusRead {
            status: AccountStatus {
                windows: vec![LimitWindow {
                    label: "5-hour".into(),
                    used_percent: 40.0,
                    resets_at: Some(resets_at),
                    length: Some(5 * hour),
                }],
                ..AccountStatus::default()
            },
            read_at: now - 2 * hour,
        })
        .expect("serialize the read")
    };
    let (reset, old) = (AccountId(1), AccountId(2));
    std::fs::create_dir_all(data_dir.path().join("agents")).expect("create agents");
    std::fs::write(
        data_dir.path().join("agents/accounts.json"),
        json!({"mock": {
            "accounts": [
                {"id": 1, "status": read(now - hour)},
                {"id": 2, "status": read(now + hour)},
            ],
            "last_id": 2,
        }})
        .to_string(),
    )
    .expect("write accounts.json");
    for account in [reset, old] {
        let home = account_home(data_dir.path(), account);
        std::fs::write(home.join("login"), "").expect("log in the account");
    }
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let read_at = |client: &TestClient, account| {
        client
            .accounts("mock")
            .status(Some(account))
            .map(|read| read.read_at)
    };

    client.ok(Request::SubscribeSession).await;
    client
        .wait_until(|client| read_at(client, reset).is_some_and(|read_at| read_at >= now))
        .await;
    // A polled agent's other account would be read 3 seconds after.
    tokio::time::sleep(Duration::from_secs(5)).await;
    client.ok(Request::SubscribeSession).await;
    assert!(read_at(&client, old).is_some_and(|read_at| read_at < now));
}

/// Use Reset spends one of the account's limit resets through its reader, as Codex's does,
/// and is answered with the account read again. Without any left, or with nothing used, it
/// fails and spends nothing.
#[tokio::test(flavor = "multi_thread")]
async fn limit_resets_are_used_through_the_reader() {
    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let work = add_an_account_before_start(data_dir.path());
    let home = account_home(data_dir.path(), work);
    std::fs::write(home.join("usage"), "100").expect("use the account up");
    std::fs::write(home.join("limit_resets"), "2").expect("grant resets");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    let resets = |client: &TestClient| {
        client
            .accounts("mock")
            .status(Some(work))
            .and_then(|read| read.status.limit_resets)
    };
    let used = |client: &TestClient, account| {
        client.accounts("mock").status(account).and_then(|read| {
            read.status
                .windows
                .first()
                .map(|window| window.used_percent)
        })
    };
    client.ok(Request::SubscribeSession).await;
    client.wait_until(|client| resets(client).is_some()).await;
    let granted = resets(&client).expect("resets");
    assert_eq!(granted.available, 2);
    assert!(granted.next_expires_at.is_some());
    assert_eq!(used(&client, Some(work)), Some(100.0));

    client
        .ok(Request::UseLimitReset {
            agent_id: mock.clone(),
            account: Some(work),
        })
        .await;
    assert_eq!(used(&client, Some(work)), Some(0.0));
    assert_eq!(resets(&client).map(|resets| resets.available), Some(1));

    // Short of a limit, Codex has nothing to reset, and the reset stays.
    std::fs::write(home.join("usage"), "30").expect("use some of the account");
    let error = client
        .request(Request::UseLimitReset {
            agent_id: mock.clone(),
            account: Some(work),
        })
        .await
        .expect_err("nothing to reset");
    assert!(
        error.message.contains("nothing to reset right now"),
        "{}",
        error.message
    );
    assert_eq!(
        std::fs::read_to_string(home.join("limit_resets")).expect("resets"),
        "1"
    );

    // The External account has none, and an account that isn't there can't have any.
    for account in [None, Some(AccountId(9))] {
        assert!(
            client
                .request(Request::UseLimitReset {
                    agent_id: mock.clone(),
                    account,
                })
                .await
                .is_err()
        );
    }
}

/// A thread stopped by its account's limit gets "Continue." from the server when the limit
/// resets: every thread on an account set to Continue at reset, or one the limit notice asked
/// for. On an account set to Stop, it waits for the user.
#[tokio::test(flavor = "multi_thread")]
async fn threads_stopped_by_a_limit_continue_at_the_reset() {
    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let work = add_an_account_before_start(data_dir.path());
    let home = account_home(data_dir.path(), work);
    std::fs::write(home.join("usage"), "100").expect("use the account up");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let Response::ThreadCreated(thread_id) = client
        .ok(Request::CreateThread {
            project_id,
            agent_id: mock.clone(),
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
    let continues_at = |client: &TestClient| {
        client
            .project_thread(thread_id)
            .and_then(|thread| thread.continues_at)
    };
    let used_up = |client: &TestClient| {
        client
            .accounts("mock")
            .status(Some(work))
            .is_some_and(|read| read.status.windows[0].used_percent == 100.)
    };

    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            thread.turn_error().is_some() && !thread.is_working() && used_up(client)
        })
        .await;
    assert_eq!(continues_at(&client), None);

    // The notice's button, then its cancel.
    client
        .ok(Request::ContinueAtReset {
            thread_id,
            on: true,
        })
        .await;
    client
        .wait_until(|client| continues_at(client).is_some())
        .await;
    client
        .ok(Request::ContinueAtReset {
            thread_id,
            on: false,
        })
        .await;
    client
        .wait_until(|client| continues_at(client).is_none())
        .await;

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
    std::fs::write(home.join("resets_at"), resets_at.to_string()).expect("set the reset");
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("again"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| continues_at(client).is_some())
        .await;
    assert_eq!(
        continues_at(&client),
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(resets_at))
    );
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            agent_text(thread).contains("Echo: Continue.") && !thread.is_working()
        })
        .await;
    assert_eq!(
        client.user_messages(thread_id),
        ["hello", "again", "Continue."]
    );
    assert_eq!(continues_at(&client), None);
}

/// The agent going on by itself while the thread waits for the reset, as Claude Agent does
/// once a background task ends, doesn't call the wait off.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_waiting_for_the_reset_still_continues_after_the_agent_goes_on_by_itself() {
    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let work = add_an_account_before_start(data_dir.path());
    let home = account_home(data_dir.path(), work);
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
    let continues_at = |client: &TestClient| {
        client
            .project_thread(thread_id)
            .and_then(|thread| thread.continues_at)
    };

    // The account runs out as the turn that starts the command ends, with the command running.
    let resets_at = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("time")
        .as_secs()
        + 8;
    std::fs::write(home.join("resets_at"), resets_at.to_string()).expect("set the reset");
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("background-task 4 limit"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            thread.turn_error().is_some()
                && !thread.is_working()
                && client
                    .accounts("mock")
                    .status(Some(work))
                    .is_some_and(|read| read.status.windows[0].used_percent == 100.)
        })
        .await;
    client
        .ok(Request::ContinueAtReset {
            thread_id,
            on: true,
        })
        .await;
    client
        .wait_until(|client| continues_at(client).is_some())
        .await;

    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            agent_text(thread).contains("The command finished.") && !thread.is_working()
        })
        .await;
    assert_eq!(
        continues_at(&client),
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(resets_at))
    );
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            agent_text(thread).contains("Echo: Continue.") && !thread.is_working()
        })
        .await;
    assert_eq!(
        client.user_messages(thread_id),
        ["background-task 4 limit", "Continue."]
    );
}

/// `agentz_usage` tells agents each account's last reading: its login, plan, windows and
/// whether it's used up, filtered by agent or account. It never reads an account itself.
#[tokio::test(flavor = "multi_thread")]
async fn agents_read_each_accounts_usage() {
    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let agents = data_dir.path().join("agents");
    std::fs::create_dir_all(&agents).expect("create agents");
    std::fs::write(
        agents.join("accounts.json"),
        json!({"mock": {"accounts": [{"id": 1}, {"id": 2}], "last_id": 2}}).to_string(),
    )
    .expect("write accounts.json");
    let work = account_home(data_dir.path(), AccountId(1));
    std::fs::write(work.join("login"), "").expect("log in the first");
    let personal = account_home(data_dir.path(), AccountId(2));
    std::fs::write(personal.join("login"), "").expect("log in the second");
    std::fs::write(personal.join("email"), "home@example.com").expect("its own email");
    let windows = |five_hours: u32| {
        json!([
            {"label": "5-hour", "used_percent": five_hours, "resets_in": 3600, "length": 5 * 3600},
            {"label": "Weekly", "used_percent": 40, "resets_in": 3 * 86400, "length": 7 * 86400},
        ])
        .to_string()
    };
    std::fs::write(personal.join("windows"), windows(100)).expect("use the second up");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    client
        .wait_until(|client| {
            [AccountId(1), AccountId(2)]
                .iter()
                .all(|account| client.accounts("mock").status(Some(*account)).is_some())
        })
        .await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread = client.create_thread_in(project_id).await;
    // Read anew, the second account would have usage left, but the tool keeps to the reading.
    std::fs::write(personal.join("windows"), windows(10)).expect("its limit resets");

    let usage = client.tool(thread, "agentz_usage", json!({})).await;
    let agent = &usage["agents"][0];
    assert_eq!(agent["agentId"], json!("mock"), "{usage}");
    assert_eq!(agent["defaultAccount"], json!("1"));
    let first = &agent["accounts"][0];
    assert_eq!(first["account"], json!("1"));
    assert_eq!(first["name"], json!("work@example.com"));
    assert_eq!(first["isDefault"], json!(true));
    assert_eq!(first["loggedIn"], json!(true));
    assert_eq!(first["plan"], json!("Pro"));
    assert_eq!(first["windows"][0]["label"], json!("5-hour"));
    assert_eq!(first["windows"][0]["usedPercent"], json!(0.0));
    assert_eq!(first["windows"][0]["lengthSeconds"], json!(5 * 3600));
    assert_eq!(first["usedUp"], json!(false));
    assert!(first["readAt"].is_string(), "{first}");
    let second = &agent["accounts"][1];
    assert_eq!(second["account"], json!("2"));
    assert_eq!(second["email"], json!("home@example.com"));
    assert_eq!(second["isDefault"], json!(false));
    assert_eq!(second["usedUp"], json!(true));
    assert_eq!(second["usedUpUntil"], second["windows"][0]["resetsAt"]);
    assert_eq!(second["windows"][0]["usedPercent"], json!(100.0));
    assert_eq!(second["windows"][1]["label"], json!("Weekly"));
    assert_eq!(second["windows"][1]["lengthSeconds"], json!(7 * 86400));
    assert_eq!(second["windows"][1]["resetSinceRead"], json!(false));

    let filtered = client
        .tool(
            thread,
            "agentz_usage",
            json!({"agentId": "mock", "account": "HOME@example.com"}),
        )
        .await;
    let accounts = filtered["agents"][0]["accounts"]
        .as_array()
        .expect("accounts");
    assert_eq!(accounts.len(), 1, "{filtered}");
    assert_eq!(accounts[0]["account"], json!("2"));
    let by_key = client
        .tool(thread, "agentz_usage", json!({"account": 1}))
        .await;
    assert_eq!(by_key["agents"][0]["accounts"][0]["account"], json!("1"));

    let code = client
        .tool_failure(
            ToolCaller::Thread(thread),
            "agentz_usage",
            json!({"agentId": "missing"}),
        )
        .await;
    assert_eq!(code, "provider_unavailable");
    let code = client
        .tool_failure(
            ToolCaller::Thread(thread),
            "agentz_usage",
            json!({"account": "9"}),
        )
        .await;
    assert_eq!(code, "account_unavailable");
}

/// After a failed read, the reads as an app opens and every 5 minutes wait (5 minutes, then
/// longer), and after a refused login an hour, as OpenUsage's do; Refresh Usage reads at once.
#[tokio::test(flavor = "multi_thread")]
async fn failed_reads_hold_back_timed_reads_until_their_wait() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    command.env.insert("MOCK_LOGIN_FILE".into(), "login".into());
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let agents = data_dir.path().join("agents");
    std::fs::create_dir_all(&agents).expect("create agents");
    std::fs::write(
        agents.join("accounts.json"),
        json!({"mock": {"accounts": [{"id": 1}, {"id": 2}], "last_id": 2}}).to_string(),
    )
    .expect("write accounts.json");
    let (failing, refused) = (AccountId(1), AccountId(2));
    let failing_home = account_home(data_dir.path(), failing);
    let refused_home = account_home(data_dir.path(), refused);
    std::fs::write(failing_home.join("login"), "").expect("log in the account");
    std::fs::write(failing_home.join("usage_fails"), "").expect("make its reads fail");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    let account = |client: &TestClient, id| {
        client
            .accounts("mock")
            .account(id)
            .cloned()
            .unwrap_or_else(|| panic!("no account {id}"))
    };
    let listed = |client: &TestClient| {
        [failing, refused]
            .into_iter()
            .all(|id| client.accounts("mock").account(id).is_some())
    };

    // The app opens: both are read, and neither read works.
    client.ok(Request::SubscribeSession).await;
    client
        .wait_until(|client| {
            listed(client)
                && account(client, failing).read_error.is_some()
                && account(client, refused).logged_in == Some(false)
        })
        .await;
    std::fs::remove_file(failing_home.join("usage_fails")).expect("let its reads work");
    std::fs::write(refused_home.join("login"), "").expect("log in the account");

    // Another app opens, which would read them, a few seconds apart, if they didn't wait.
    let mut other = server.connect().await;
    other.ok(Request::SubscribeSession).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    // Takes in what the server sent meanwhile.
    client.ok(Request::SubscribeSession).await;
    assert_eq!(account(&client, failing).status, None);
    assert!(account(&client, failing).read_error.is_some());
    assert_eq!(account(&client, refused).logged_in, Some(false));

    for id in [failing, refused] {
        client
            .ok(Request::RefreshUsage {
                agent_id: mock.clone(),
                account: Some(id),
            })
            .await;
    }
    client
        .wait_until(|client| {
            [failing, refused].into_iter().all(|id| {
                let account = account(client, id);
                account.status.is_some()
                    && account.read_error.is_none()
                    && account.logged_in == Some(true)
            })
        })
        .await;
}

/// An agent advertising ACP's `quota` capability updates its account's windows over
/// `quota/status` and `quota/status_update` without calling the usage reader, preserves the
/// login identity the reader found, and schedules Continue at Reset from its -32003 reset
/// time. With `MOCK_QUOTA=empty`, it falls back to the reader.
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
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let work = add_an_account_before_start(data_dir.path());
    let home = account_home(data_dir.path(), work);
    std::fs::write(home.join("login"), "").expect("log in the account");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    let used = |client: &TestClient| {
        client.accounts("mock").status(Some(work)).and_then(|read| {
            read.status
                .windows
                .first()
                .map(|window| window.used_percent)
        })
    };
    client.ok(Request::SubscribeSession).await;
    client.wait_until(|client| used(client) == Some(0.0)).await;

    // Break the reader after the initial login read; the running agent's quota must take over.
    std::fs::write(home.join("usage_fails"), "").expect("break reader");

    let project_id = client.add_project(server.project_dir.path()).await;
    let Response::ThreadCreated(thread_id) = client
        .ok(Request::CreateThread {
            project_id,
            agent_id: mock.clone(),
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
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
            message_id: None,
        })
        .await;
    client.wait_until(|client| used(client) == Some(10.0)).await;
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
    let continues_at = |client: &TestClient| {
        client
            .project_thread(thread_id)
            .and_then(|thread| thread.continues_at)
    };
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("again"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| continues_at(client).is_some())
        .await;
    assert_eq!(
        continues_at(&client),
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(resets_at))
    );
}
