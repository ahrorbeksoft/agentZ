//! Where account sync meets the Agent HTTPS exit (design/account-sync, topics 3 C and 5 A):
//! Sharing's Revoke stops syncing to a machine and closes the exit to it, and removing a
//! synced account on its target drops the exit's credential when only it went through. The
//! exit and the source's listener are on 127.0.0.1 here, and nothing reaches a real host.

use agentz_protocol::account_sync::{AccountSyncRequest, AccountSyncResponse};
use agentz_protocol::https_exit::ExitGrant;
use agentz_protocol::network::{NetworkRequest, NetworkResponse, NetworkSettings, NetworkStatus};

use super::*;

const MOCK: &str = "mock";
const SOURCE_ACCOUNT: AccountId = AccountId(1);

/// This network and the exit on, both on 127.0.0.1.
async fn turn_on_exit(server: &TestServer, client: &mut TestClient) {
    server
        .handle
        .on_server(|server| server.network_for_test().listen_on_loopback_for_test())
        .await;
    let settings = NetworkSettings {
        this_network: true,
        tailscale: false,
        browsers: false,
        trust_tailscale: true,
        https_exit: true,
        connected_apps: true,
    };
    let status = network_status(client, NetworkRequest::Set(settings)).await;
    assert!(!status.exit.listening.is_empty(), "{status:?}");
}

async fn network_status(client: &mut TestClient, request: NetworkRequest) -> NetworkStatus {
    match client.ok(Request::Network(request)).await {
        Response::Network(NetworkResponse::Status(status)) => status,
        response => panic!("unexpected response: {response:?}"),
    }
}

async fn grant(client: &mut TestClient, machine_id: &str) -> ExitGrant {
    let request = NetworkRequest::GrantExit {
        machine_id: machine_id.into(),
        name: "proton".into(),
    };
    match client.ok(Request::Network(request)).await {
        Response::Network(NetworkResponse::ExitGrant(grant)) => grant,
        response => panic!("unexpected response: {response:?}"),
    }
}

/// A source whose account logs in with a key, which any agent can sync.
fn key_source() -> Option<(TestServer, AgentCommand)> {
    let command = mock_agent()?;
    let data_dir = tempfile::tempdir().expect("temp dir");
    std::fs::create_dir_all(data_dir.path().join("agents")).expect("agents");
    std::fs::write(
        data_dir.path().join("agents/accounts.json"),
        r#"{"mock": {"accounts": [{"id": 1, "logs_in_with_key": true}], "last_id": 1, "colors_given": true}}"#,
    )
    .expect("accounts");
    let home = account_home(data_dir.path(), SOURCE_ACCOUNT);
    crate::accounts::store_key(&home, Some("sk-mock-key")).expect("key");
    let server = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
        mock_accounts(),
    )?;
    Some((server, command))
}

async fn add_target(client: &mut TestClient, machine_id: &str) {
    client
        .ok(Request::AccountSync(AccountSyncRequest::AddTarget {
            agent_id: AgentId::new(MOCK),
            account: SOURCE_ACCOUNT,
            machine_id: machine_id.into(),
            machine_name: "proton".into(),
            route_through_source: true,
        }))
        .await;
}

fn targets(client: &TestClient) -> usize {
    client
        .accounts(MOCK)
        .account(SOURCE_ACCOUNT)
        .map_or(0, |account| account.sync_targets.len())
}

/// Sharing's Revoke on the source: the account no longer syncs to the machine, and its
/// credential for the exit is gone.
#[tokio::test(flavor = "multi_thread")]
async fn revoking_a_machine_stops_syncing_and_closes_the_exit_to_it() {
    let Some((source, _)) = key_source() else {
        return;
    };
    let mut client = source.connect().await;
    client.ok(Request::SubscribeSession).await;
    turn_on_exit(&source, &mut client).await;
    add_target(&mut client, "proton-id").await;
    grant(&mut client, "proton-id").await;
    let status = network_status(&mut client, NetworkRequest::Status).await;
    assert_eq!(status.exit.machines.len(), 1);
    client.wait_until(|client| targets(client) == 1).await;

    client
        .ok(Request::AccountSync(AccountSyncRequest::RevokeMachine {
            machine_id: "proton-id".into(),
        }))
        .await;
    client.wait_until(|client| targets(client) == 0).await;
    let status = network_status(&mut client, NetworkRequest::Status).await;
    assert!(status.exit.machines.is_empty(), "{status:?}");

    // A machine with only the exit is revoked the same way.
    grant(&mut client, "devbox-id").await;
    client
        .ok(Request::AccountSync(AccountSyncRequest::RevokeMachine {
            machine_id: "devbox-id".into(),
        }))
        .await;
    let status = network_status(&mut client, NetworkRequest::Status).await;
    assert!(status.exit.machines.is_empty(), "{status:?}");
}

/// The exits the target keeps a credential for, by their machine's id.
fn kept_exits(data_dir: &Path) -> Vec<String> {
    let path = data_dir.join("network/exit-routes.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let stored: Value = serde_json::from_str(&text).expect("json");
    stored["exits"]
        .as_object()
        .map(|exits| exits.keys().cloned().collect())
        .unwrap_or_default()
}

/// On the target, a synced account through its source's exit is removed: the source stops
/// syncing it there and revokes the target's credential for its exit, and the target forgets
/// its copy, as nothing else here went through it.
#[tokio::test(flavor = "multi_thread")]
async fn removing_the_only_synced_account_through_the_exit_drops_its_credential() {
    let Some((source, command)) = key_source() else {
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
    on_source.ok(Request::SubscribeSession).await;
    on_target.ok(Request::SubscribeSession).await;
    turn_on_exit(&source, &mut on_source).await;
    let source_id = on_source.welcome.machine.id.clone();
    let target_id = on_target.welcome.machine.id.clone();

    // What the app does: the login pushed, and the route switch's two steps.
    add_target(&mut on_source, &target_id).await;
    let login = match on_source
        .ok(Request::AccountSync(AccountSyncRequest::Export {
            agent_id: AgentId::new(MOCK),
            account: SOURCE_ACCOUNT,
            machine_id: target_id.clone(),
        }))
        .await
    {
        Response::AccountSync(AccountSyncResponse::Login(login)) => login,
        response => panic!("unexpected response: {response:?}"),
    };
    let synced = match on_target
        .ok(Request::AccountSync(AccountSyncRequest::Store(login)))
        .await
    {
        Response::AccountSync(AccountSyncResponse::Stored(id)) => id,
        response => panic!("unexpected response: {response:?}"),
    };
    let exit = grant(&mut on_source, &target_id).await;
    on_target
        .ok(Request::SetNetworkExit {
            agent_id: AgentId::new(MOCK),
            account: synced,
            exit: Some(exit),
        })
        .await;
    assert_eq!(kept_exits(target.data_dir.path()), vec![source_id.clone()]);

    on_target
        .ok(Request::RemoveAccount {
            agent_id: AgentId::new(MOCK),
            account: synced,
        })
        .await;
    on_source.wait_until(|client| targets(client) == 0).await;
    let status = network_status(&mut on_source, NetworkRequest::Status).await;
    assert!(status.exit.machines.is_empty(), "{status:?}");
    let forgotten = tokio::time::timeout(TIMEOUT, async {
        while !kept_exits(target.data_dir.path()).is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(forgotten.is_ok(), "the target still keeps the credential");
}
