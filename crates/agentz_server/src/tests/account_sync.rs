//! Account sync between two servers, as the app pushes a login and as a target's server pulls
//! it over the source's network listener (on 127.0.0.1 here): the mock agent's long-lived
//! token (Claude's), its Codex `auth.json`, a key, and Antigravity's refusal. Nothing runs a
//! real agent's login.

use agentz_protocol::account_sync::{
    AccountSyncRequest, AccountSyncResponse, LoginCopy, LongLivedLogin, SyncPull, SyncedLogin,
};
use agentz_protocol::network::{NetworkRequest, NetworkResponse, NetworkSettings};

use super::*;

const MOCK: &str = "mock";
const SOURCE_ACCOUNT: AccountId = AccountId(1);

/// The mock agent, its login the `login` file in its home.
fn mock_with_login_file() -> Option<AgentCommand> {
    let mut command = mock_agent()?;
    command.env.insert("MOCK_LOGIN_FILE".into(), "1".into());
    Some(command)
}

/// The mock as Claude Agent: a long-lived token made by `--setup-token`, run in
/// `MOCK_OAUTH_TOKEN`, and read as Claude's reader reads it.
fn token_description(command: &AgentCommand) -> crate::AgentDescription {
    let mut description = mock_accounts();
    description.login_variables.push("MOCK_OAUTH_TOKEN".into());
    description.reader = Some(mock_usage_reader(command));
    description.login_sync = crate::accounts::LoginSync::Token(crate::accounts::TokenLogin {
        program: None,
        args: vec!["--setup-token".into()],
        after_agent_args: true,
        variable: "MOCK_OAUTH_TOKEN".into(),
        prefix: "mock-oat01-".into(),
    });
    description
}

fn codex_description() -> crate::AgentDescription {
    crate::AgentDescription {
        login_sync: crate::accounts::LoginSync::CodexAuth("auth.json".into()),
        ..mock_accounts()
    }
}

async fn sync(client: &mut TestClient, request: AccountSyncRequest) -> Response {
    client.ok(Request::AccountSync(request)).await
}

/// The source's listener on 127.0.0.1, where targets pull.
async fn listen(server: &TestServer, client: &mut TestClient) {
    server
        .handle
        .on_server(|server| server.network_for_test().listen_on_loopback_for_test())
        .await;
    let settings = NetworkSettings {
        this_network: true,
        tailscale: false,
        browsers: false,
        trust_tailscale: true,
        https_exit: false,
        connected_apps: true,
    };
    match client
        .ok(Request::Network(NetworkRequest::Set(settings)))
        .await
    {
        Response::Network(NetworkResponse::Status(status)) => {
            assert!(status.port.is_some(), "it listens")
        }
        response => panic!("unexpected response: {response:?}"),
    }
}

async fn export(client: &mut TestClient, machine_id: &str) -> SyncedLogin {
    match sync(
        client,
        AccountSyncRequest::Export {
            agent_id: AgentId::new(MOCK),
            account: SOURCE_ACCOUNT,
            machine_id: machine_id.into(),
        },
    )
    .await
    {
        Response::AccountSync(AccountSyncResponse::Login(login)) => *login,
        response => panic!("unexpected response: {response:?}"),
    }
}

async fn store(client: &mut TestClient, login: SyncedLogin) -> AccountId {
    match sync(client, AccountSyncRequest::Store(Box::new(login))).await {
        Response::AccountSync(AccountSyncResponse::Stored(id)) => id,
        response => panic!("unexpected response: {response:?}"),
    }
}

async fn add_target(client: &mut TestClient, machine_id: &str) {
    sync(
        client,
        AccountSyncRequest::AddTarget {
            agent_id: AgentId::new(MOCK),
            account: SOURCE_ACCOUNT,
            machine_id: machine_id.into(),
            machine_name: "proton".into(),
            route_through_source: true,
        },
    )
    .await;
}

fn source_account(client: &TestClient) -> agentz_protocol::accounts::Account {
    client
        .accounts(MOCK)
        .account(SOURCE_ACCOUNT)
        .cloned()
        .expect("the source's account")
}

/// Whether the source's account, once the client has it, is as `done` wants.
fn source_is(
    client: &TestClient,
    done: impl Fn(&agentz_protocol::accounts::Account) -> bool,
) -> bool {
    client
        .accounts(MOCK)
        .account(SOURCE_ACCOUNT)
        .is_some_and(done)
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(path)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o777
}

/// Claude's way: the first sync makes a long-lived token on the source, by itself; the target
/// runs on it in its variable (every other login variable still stripped), and takes its
/// email and plan from the source, which the token doesn't report. Stop syncing deletes the
/// target's copy, and its token no longer pulls anything.
#[tokio::test(flavor = "multi_thread")]
async fn long_lived_tokens_sync_with_the_sources_identity_and_stop_when_revoked() {
    let Some(command) = mock_with_login_file() else {
        return;
    };
    let source_dir = tempfile::tempdir().expect("temp dir");
    let source_home = account_home(source_dir.path(), SOURCE_ACCOUNT);
    std::fs::write(source_home.join("login"), "").expect("log the source in");
    let description = token_description(&command);
    let Some(source) = TestServer::start_with_description(
        source_dir,
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
        description.clone(),
    ) else {
        return;
    };
    let Some(target) = TestServer::start_with_description(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mut on_source = source.connect().await;
    let mut on_target = target.connect().await;
    on_source.ok(Request::SubscribeSession).await;
    on_target.ok(Request::SubscribeSession).await;
    listen(&source, &mut on_source).await;
    let target_id = on_target.welcome.machine.id.clone();
    on_source
        .ok(Request::RefreshUsage {
            agent_id: AgentId::new(MOCK),
            account: Some(SOURCE_ACCOUNT),
        })
        .await;
    on_source
        .wait_until(|client| {
            source_is(client, |account| {
                account
                    .status
                    .as_ref()
                    .is_some_and(|read| read.status.email.as_deref() == Some("work@example.com"))
            })
        })
        .await;

    // Nothing to send until the long-lived token is made, which the first sync starts.
    add_target(&mut on_source, &target_id).await;
    on_source
        .wait_until(|client| source_is(client, |account| account.credential_sha256.is_some()))
        .await;
    let synced = source_account(&on_source);
    assert_eq!(synced.credential_revision, 1);
    assert_eq!(synced.long_lived_login, LongLivedLogin::Idle);
    assert_eq!(synced.sync_targets[0].machine_name, "proton");
    assert!(synced.sync_targets[0].route_through_source);
    // Kept beside the source's own login, which its threads still run on.
    assert!(source_home.join("login").exists());
    #[cfg(unix)]
    assert_eq!(mode(&source_home.join("agentz-long-lived-token")), 0o600);

    let login = export(&mut on_source, &target_id).await;
    let LoginCopy::Token(token) = &login.login else {
        panic!("Claude's way sends its token: {:?}", login.login);
    };
    assert!(token.starts_with("mock-oat01-"));
    assert_eq!(login.identity.email.as_deref(), Some("work@example.com"));
    let access = login.pull.clone().expect("how to pull");
    assert!(!access.addresses.is_empty());
    assert!(!access.token.is_empty());

    let synced_account = store(&mut on_target, login).await;
    let target_home = target
        .data_dir
        .path()
        .join("accounts/mock")
        .join(synced_account.to_string());
    #[cfg(unix)]
    assert_eq!(mode(&target_home.join("agentz-long-lived-token")), 0o600);
    // No login of its own: only the token logs it in, and it says nothing of who it is.
    assert!(!target_home.join("login").exists());
    on_target
        .ok(Request::RefreshUsage {
            agent_id: AgentId::new(MOCK),
            account: Some(synced_account),
        })
        .await;
    on_target
        .wait_until(|client| {
            let accounts = client.accounts(MOCK);
            let Some(found) = accounts.account(synced_account) else {
                return false;
            };
            found.logged_in == Some(true)
                && found.status.as_ref().is_some_and(|read| {
                    read.status.email.as_deref() == Some("work@example.com")
                        && read.status.plan.as_deref() == Some("Pro")
                        && read.read_at > std::time::UNIX_EPOCH
                })
        })
        .await;
    let from = on_target
        .accounts(MOCK)
        .account(synced_account)
        .and_then(|found| found.synced_from.clone())
        .expect("synced from the source");
    assert_eq!(from.account, SOURCE_ACCOUNT);
    assert_eq!(from.revision, 1);
    assert!(from.route_through_source);

    // With the app closed, the target asks the source itself, over its listener.
    sync(
        &mut on_target,
        AccountSyncRequest::Pull {
            agent_id: AgentId::new(MOCK),
            account: synced_account,
        },
    )
    .await;

    // Stop syncing: the token goes, and the target learns at its next pull.
    sync(
        &mut on_source,
        AccountSyncRequest::RemoveTarget {
            agent_id: AgentId::new(MOCK),
            account: SOURCE_ACCOUNT,
            machine_id: target_id.clone(),
        },
    )
    .await;
    // An address of a network it isn't on takes the connection and never answers, which held
    // up the one that does by ten seconds.
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a listener");
    let mut addresses = vec![silent.local_addr().expect("its address").to_string()];
    addresses.extend(access.addresses.iter().cloned());
    let asked_at = std::time::Instant::now();
    let refused = agentz_client::network::pull_synced_login(
        &addresses,
        &on_source.welcome.machine.id,
        &access.fingerprint,
        &access.token,
        SyncPull::Latest { renew: false },
    )
    .await
    .expect("the source answers");
    assert!(asked_at.elapsed() < Duration::from_secs(8));
    assert!(matches!(
        refused,
        agentz_client::network::PulledLogin::Stopped
    ));
    sync(
        &mut on_target,
        AccountSyncRequest::Pull {
            agent_id: AgentId::new(MOCK),
            account: synced_account,
        },
    )
    .await;
    on_target
        .wait_until(|client| {
            client
                .accounts(MOCK)
                .account(synced_account)
                .and_then(|found| found.synced_from.as_ref())
                .is_some_and(|from| from.stopped)
        })
        .await;
    assert!(!target_home.join("agentz-long-lived-token").exists());
    assert_eq!(
        on_target.accounts(MOCK).logged_in(Some(synced_account)),
        Some(false)
    );
}

/// A JWT whose `exp` is `seconds` from now, as Codex's access token.
fn jwt_in(seconds: u64) -> String {
    use base64::Engine as _;
    let exp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("now")
        .as_secs()
        + seconds;
    let encode = |json: String| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json);
    format!(
        "{}.{}.signature",
        encode(r#"{"alg":"none"}"#.into()),
        encode(format!(r#"{{"exp":{exp}}}"#))
    )
}

fn codex_auth(access_token: &str, refresh_token: &str) -> String {
    serde_json::json!({
        "tokens": {"access_token": access_token, "refresh_token": refresh_token, "id_token": "id"},
        "last_refresh": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    })
    .to_string()
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).expect("read")).expect("json")
}

/// Codex's way: targets get `auth.json` with `refresh_token: ""`, and only the source renews
/// it, through Codex's app-server, when a target asks for a copy near its end. A change to the
/// source's file, as a thread renewing it, bumps the revision.
#[tokio::test(flavor = "multi_thread")]
async fn codex_logins_sync_blanked_and_renew_on_the_source() {
    let Some(command) = mock_agent() else {
        return;
    };
    let source_dir = tempfile::tempdir().expect("temp dir");
    let source_home = account_home(source_dir.path(), SOURCE_ACCOUNT);
    let source_auth = source_home.join("auth.json");
    std::fs::write(&source_auth, codex_auth(&jwt_in(5 * 3600), "rt-original")).expect("auth");
    let Some(source) = TestServer::start_with_description(
        source_dir,
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
        codex_description(),
    ) else {
        return;
    };
    let Some(target) = TestServer::start_with_description(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        codex_description(),
    ) else {
        return;
    };
    let mut on_source = source.connect().await;
    let mut on_target = target.connect().await;
    on_source.ok(Request::SubscribeSession).await;
    on_target.ok(Request::SubscribeSession).await;
    listen(&source, &mut on_source).await;
    let target_id = on_target.welcome.machine.id.clone();

    add_target(&mut on_source, &target_id).await;
    let login = export(&mut on_source, &target_id).await;
    assert_eq!(login.revision, 1);
    let synced_account = store(&mut on_target, login).await;
    let target_auth = target
        .data_dir
        .path()
        .join("accounts/mock")
        .join(synced_account.to_string())
        .join("auth.json");
    let copy = read_json(&target_auth);
    assert_eq!(copy["tokens"]["refresh_token"], "");
    assert_eq!(
        read_json(&source_auth)["last_refresh"],
        copy["last_refresh"]
    );
    assert_eq!(
        read_json(&source_auth)["tokens"]["refresh_token"],
        "rt-original"
    );

    // A thread on the source renewed it: the watcher sees the file change.
    std::fs::write(
        &source_auth,
        codex_auth(&jwt_in(6 * 3600), "rt-renewed-by-a-thread"),
    )
    .expect("auth");
    source
        .handle
        .on_server(|server| server.account_sync_tick())
        .await;
    on_source
        .wait_until(|client| source_is(client, |account| account.credential_revision == 2))
        .await;

    // The target's copy nears its end: it asks the source, which has Codex renew first.
    let mut near_end = read_json(&target_auth);
    near_end["tokens"]["access_token"] = Value::String(jwt_in(10 * 60));
    std::fs::write(&target_auth, near_end.to_string()).expect("auth");
    target
        .handle
        .on_server(|server| server.account_sync_tick())
        .await;
    on_target
        .wait_until(|client| {
            client
                .accounts(MOCK)
                .account(synced_account)
                .and_then(|found| found.synced_from.as_ref())
                .is_some_and(|from| from.revision == 3)
        })
        .await;
    let source_after = read_json(&source_auth);
    assert_eq!(source_after["tokens"]["refresh_token"], "rt-renewed-1");
    assert_eq!(
        std::fs::read_to_string(source.data_dir.path().join("accounts/mock/1/renewals"))
            .expect("renewed once"),
        "."
    );
    let copy = read_json(&target_auth);
    assert_eq!(copy["tokens"]["refresh_token"], "");
    assert_eq!(
        copy["tokens"]["access_token"],
        source_after["tokens"]["access_token"]
    );
    assert_eq!(copy["last_refresh"], source_after["last_refresh"]);
}

/// An API-key account sends its key, and the target logs in with it as a key login.
#[tokio::test(flavor = "multi_thread")]
async fn keys_sync_as_key_logins() {
    let Some(command) = mock_agent() else {
        return;
    };
    let source_dir = tempfile::tempdir().expect("temp dir");
    std::fs::create_dir_all(source_dir.path().join("agents")).expect("agents");
    std::fs::write(
        source_dir.path().join("agents/accounts.json"),
        r#"{"mock": {"accounts": [{"id": 1, "logs_in_with_key": true}], "last_id": 1}}"#,
    )
    .expect("accounts");
    let source_home = account_home(source_dir.path(), SOURCE_ACCOUNT);
    crate::accounts::store_key(&source_home, Some("sk-mock-key")).expect("key");
    let Some(source) = TestServer::start_with_description(
        source_dir,
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
        mock_accounts(),
    ) else {
        return;
    };
    let Some(target) = TestServer::start_with_description(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
    ) else {
        return;
    };
    let mut on_source = source.connect().await;
    let mut on_target = target.connect().await;
    on_target.ok(Request::SubscribeSession).await;
    let target_id = on_target.welcome.machine.id.clone();
    add_target(&mut on_source, &target_id).await;
    let login = export(&mut on_source, &target_id).await;
    assert_eq!(login.login, LoginCopy::Key("sk-mock-key".into()));
    // With no listener, the target can't pull, only be pushed to.
    assert!(
        login
            .pull
            .as_ref()
            .is_some_and(|pull| pull.addresses.is_empty())
    );
    let synced_account = store(&mut on_target, login).await;
    on_target
        .wait_until(|client| client.accounts(MOCK).logs_in_with_key(Some(synced_account)))
        .await;
    let target_home = target
        .data_dir
        .path()
        .join("accounts/mock")
        .join(synced_account.to_string());
    assert_eq!(
        crate::accounts::stored_key(&target_home)
            .expect("read")
            .as_deref(),
        Some("sk-mock-key")
    );
    let pulled = on_target
        .request(Request::AccountSync(AccountSyncRequest::Pull {
            agent_id: AgentId::new(MOCK),
            account: synced_account,
        }))
        .await
        .expect_err("nowhere to pull from");
    assert!(
        pulled.message.contains("isn't reachable"),
        "{}",
        pulled.message
    );

    // An account logged in another way has nothing to send.
    let mut other_source = source.connect().await;
    let Response::AccountAdded(without_key) = other_source
        .ok(Request::AddAccount(AgentId::new(MOCK)))
        .await
    else {
        panic!("expected the added account");
    };
    let refused = other_source
        .request(Request::AccountSync(AccountSyncRequest::AddTarget {
            agent_id: AgentId::new(MOCK),
            account: without_key,
            machine_id: target_id,
            machine_name: "proton".into(),
            route_through_source: false,
        }))
        .await
        .expect_err("it has no key");
    assert!(
        refused.message.contains("log in with an API key"),
        "{}",
        refused.message
    );
}

/// Antigravity's login never leaves its machine: it can't be synced, nor stored as synced.
#[tokio::test(flavor = "multi_thread")]
async fn antigravity_logins_never_sync() {
    let Some(command) = mock_agent() else {
        return;
    };
    let description = crate::AgentDescription {
        login_sync: crate::accounts::LoginSync::Never,
        ..mock_accounts()
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let home = account_home(data_dir.path(), SOURCE_ACCOUNT);
    crate::accounts::store_key(&home, Some("gemini-key")).expect("key");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let refused = client
        .request(Request::AccountSync(AccountSyncRequest::AddTarget {
            agent_id: AgentId::new(MOCK),
            account: SOURCE_ACCOUNT,
            machine_id: "proton".into(),
            machine_name: "proton".into(),
            route_through_source: true,
        }))
        .await
        .expect_err("refused");
    assert!(
        refused.message.contains("never leaves"),
        "{}",
        refused.message
    );
    let refused = client
        .request(Request::AccountSync(AccountSyncRequest::Store(Box::new(
            SyncedLogin {
                agent_id: AgentId::new(MOCK),
                machine_id: "elsewhere".into(),
                machine_name: "This Mac".into(),
                account: SOURCE_ACCOUNT,
                revision: 1,
                login: LoginCopy::Key("gemini-key".into()),
                identity: Default::default(),
                status: None,
                route_through_source: false,
                pull: None,
            },
        ))))
        .await
        .expect_err("refused");
    assert!(
        refused.message.contains("never leaves"),
        "{}",
        refused.message
    );
    client.ok(Request::SubscribeSession).await;
    let accounts = &client.accounts[&AgentId::new(MOCK)].accounts;
    assert_eq!(
        accounts
            .iter()
            .map(|account| account.id)
            .collect::<Vec<_>>(),
        [SOURCE_ACCOUNT],
        "the refused login wasn't stored"
    );
}
