//! What a server keeps from its clients: keys, login tokens, passwords, and the values of the
//! variables and headers set in Settings, but for the form that asks for its own.

use agentz_protocol::account_sync::PullAccess;
use agentz_protocol::mcp_servers::{McpServer, McpTransport};
use agentz_protocol::thread::SecretValue;

use super::*;
use crate::accounts::{set_pull_access, set_target_tokens, store_key};

const KEYED: AccountId = AccountId(1);
const SYNCED: AccountId = AccountId(2);
const EXIT_PASSWORD: &str = "value-of-the-exit";

/// One of each thing a server keeps that a client has no use for, by where it's kept.
const KEPT: [&str; 12] = [
    "value-of-the-api-key",
    "value-of-the-target-token",
    "value-of-the-pull-token",
    EXIT_PASSWORD,
    "value-of-the-access-token",
    "value-of-the-refresh-token",
    "value-of-the-account-variable",
    "value-of-the-shared-variable",
    "value-of-the-agent-variable",
    "value-of-the-leftover-variable",
    "value-of-the-mcp-variable",
    "value-of-the-mcp-header",
];

fn write(path: PathBuf, contents: Value) {
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
    std::fs::write(path, contents.to_string()).expect("written");
}

/// A server that keeps one of each of [`KEPT`].
fn server_with_everything() -> Option<TestServer> {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let dir = data_dir.path();
    write(
        dir.join("agents/accounts.json"),
        json!({"mock": {
            "accounts": [
                {
                    "id": KEYED,
                    "own_env": true,
                    "settings": {"env": {"ACCOUNT_VARIABLE": "value-of-the-account-variable"}},
                    "logs_in_with_key": true,
                    "sync_targets": [{"machine_id": "laptop", "machine_name": "laptop"}],
                },
                {
                    "id": SYNCED,
                    "network_exit": {"machine_id": "mini", "machine_name": "mini"},
                    "synced_from": {
                        "machine_id": "mini", "machine_name": "mini", "account": 1, "revision": 1,
                    },
                },
            ],
            "default_account": KEYED,
            "last_id": 2,
            "shared": {"env": {"SHARED_VARIABLE": "value-of-the-shared-variable"}},
        }}),
    );
    write(
        dir.join("agents/settings.json"),
        json!({"mock": {"env": {"LEFTOVER_VARIABLE": "value-of-the-leftover-variable"}}}),
    );
    let (keyed, synced) = (account_home(dir, KEYED), account_home(dir, SYNCED));
    store_key(&keyed, Some("value-of-the-api-key")).expect("the key");
    let targets = BTreeMap::from([("laptop".into(), "value-of-the-target-token".into())]);
    set_target_tokens(&keyed, &targets).expect("the target's token");
    let pull = PullAccess {
        token: "value-of-the-pull-token".into(),
        fingerprint: String::new(),
        addresses: Vec::new(),
    };
    set_pull_access(&synced, &pull).expect("the source's token");
    write(
        dir.join("network/exit-routes.json"),
        json!({"port": 0, "exits": {"mini": {
            "machine_name": "mini", "addresses": ["127.0.0.1:9"], "username": "me",
            "password": EXIT_PASSWORD,
        }}}),
    );
    let url = "https://mcp.example.com/mcp";
    write(
        dir.join("mcp-servers.json"),
        json!([
            {"name": "github", "enabled": true, "transport": {"Local": {
                "command": "npx", "args": [],
                "env": [["MCP_VARIABLE", "value-of-the-mcp-variable"]],
            }}},
            {"name": "linear", "enabled": true, "transport": {"Remote": {
                "url": "https://linear.example.com/mcp",
                "headers": [["Authorization", "value-of-the-mcp-header"]],
            }}},
            {"name": "docs", "enabled": false, "transport": {"Remote": {
                "url": url, "headers": [],
            }}},
        ]),
    );
    write(
        dir.join("mcp-sign-ins.json"),
        json!([{
            "name": "docs", "url": url, "issuer": "https://example.com",
            "token_endpoint": "https://example.com/token", "resource": url,
            "registration": {"client_id": "agentz", "via": "Configured"},
            "tokens": {
                "access_token": "value-of-the-access-token",
                "refresh_token": "value-of-the-refresh-token",
            },
            "signed_in_at": {"secs_since_epoch": 1, "nanos_since_epoch": 0},
        }]),
    );
    let mut command = mock_agent()?;
    let variable = "value-of-the-agent-variable".into();
    command.env.insert("AGENT_VARIABLE".into(), variable);
    TestServer::start_with_agent(data_dir, tempfile::tempdir().expect("temp dir"), command)
}

/// The stand-ins a client has for an account's own variables.
fn listed_variables(client: &TestClient) -> BTreeMap<String, String> {
    let accounts = &client.accounts[&AgentId::new("mock")];
    let keyed = accounts.account(KEYED).expect("the account");
    keyed.settings.env.clone()
}

fn pair(name: &str, value: &str) -> (String, String) {
    (name.into(), value.into())
}

/// Everything an app is sent as it connects, opens a thread and an agent's page and changes
/// settings, looked through as it goes over the wire.
#[tokio::test(flavor = "multi_thread")]
async fn no_value_reaches_an_app() {
    let Some(server) = server_with_everything() else {
        return;
    };
    let mut client = server.connect().await;
    let session = client.ok(Request::SubscribeSession).await;
    let mut sent = vec![serde_json::to_string(&client.welcome).expect("JSON")];
    sent.push(serde_json::to_string(&session).expect("JSON"));
    let Response::Session(session) = session else {
        panic!("no session");
    };
    // What a client is told of them.
    for name in [
        "ACCOUNT_VARIABLE",
        "SHARED_VARIABLE",
        "AGENT_VARIABLE",
        "LEFTOVER_VARIABLE",
        "MCP_VARIABLE",
        "Authorization",
    ] {
        assert!(sent[1].contains(name), "{name}");
    }

    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client.wait_until_ready(thread_id).await;
    client.prompt_and_wait(thread_id, "hello").await;
    // Its agent starts again with the command it had, all its variables included.
    client.ok(Request::Reload(connection)).await;
    client.wait_until_ready(thread_id).await;
    let opened = client
        .ok(Request::OpenLoginSession {
            agent_id: AgentId::new("mock"),
            account: Some(KEYED),
        })
        .await;
    let Response::LoginSessionOpened(login_session) = opened else {
        panic!("no login session");
    };
    let login_session = ConnectionId::LoginSession(login_session);
    client.subscribe_thread(login_session).await;
    client
        .wait_until(|client| client.thread(login_session).state.status == ConnectionStatus::Ready)
        .await;
    for view in client.threads.values() {
        sent.push(serde_json::to_string(view).expect("JSON"));
    }

    // Each kind of change that sends them again.
    let mock = AgentId::new("mock");
    let mut env = listed_variables(&client);
    env.insert("TYPED".into(), "value-typed".into());
    client
        .ok(Request::UpdateAgentSettings {
            agent_id: mock.clone(),
            account: Some(KEYED),
            change: AgentSettingsChange::SetEnv(env),
        })
        .await;
    client
        .ok(Request::UpdateAgentSettings {
            agent_id: mock.clone(),
            account: None,
            change: AgentSettingsChange::SetLoginMethod(Some("mock".into())),
        })
        .await;
    client
        .ok(Request::SetMcpServerEnabled {
            name: "linear".into(),
            enabled: false,
        })
        .await;
    client
        .wait_until(|client| {
            let any = |is: fn(&Event) -> bool| client.events.iter().any(is);
            any(|event| matches!(event, Event::Accounts(_)))
                && any(|event| matches!(event, Event::AgentSettings(_)))
                && any(|event| matches!(event, Event::McpServers(_)))
        })
        .await;
    for request in [
        Request::SaveMessageSecret {
            connection,
            value: SecretValue::new("value-of-a-secret-sent".into()),
        },
        Request::ServerStatus,
        Request::Network(agentz_protocol::network::NetworkRequest::Status),
        Request::Activity { since: None },
    ] {
        sent.push(serde_json::to_string(&client.ok(request).await).expect("JSON"));
    }
    let events = serde_json::to_string(&client.events).expect("JSON");
    for name in ["TYPED", "LEFTOVER_VARIABLE", "MCP_VARIABLE"] {
        assert!(events.contains(name), "{name}");
    }
    sent.push(events);
    let also = ["value-typed", "value-of-a-secret-sent"];
    for kept in KEPT.into_iter().chain(also) {
        let found = sent.iter().find(|sent| sent.contains(kept));
        assert!(found.is_none(), "{kept} was sent: {found:?}");
    }

    // The form that shows them asks for its own, which a change since kept.
    assert_eq!(
        client
            .setting_values(ValuesOf::Account(mock.clone(), Some(KEYED)))
            .await,
        [
            pair("ACCOUNT_VARIABLE", "value-of-the-account-variable"),
            pair("TYPED", "value-typed"),
        ]
    );
    assert_eq!(
        client
            .setting_values(ValuesOf::SharedAccounts(mock.clone()))
            .await,
        [pair("SHARED_VARIABLE", "value-of-the-shared-variable")]
    );
    assert_eq!(
        client
            .setting_values(ValuesOf::CustomAgent(mock.clone()))
            .await,
        [
            pair("AGENT_VARIABLE", "value-of-the-agent-variable"),
            pair("LEFTOVER_VARIABLE", "value-of-the-leftover-variable"),
        ]
    );

    // A server saved from the app's list of them, renamed, still has its header.
    let mut linear = session
        .mcp_servers
        .iter()
        .find(|server| server.name == "linear")
        .cloned()
        .expect("listed");
    linear.name = "linear 2".into();
    client
        .ok(Request::SaveMcpServer {
            replacing: Some("linear".into()),
            server: linear.clone(),
        })
        .await;
    assert_eq!(
        client
            .setting_values(ValuesOf::McpServer("linear 2".into()))
            .await,
        [pair("Authorization", "value-of-the-mcp-header")]
    );
    // One it has no value for is refused, not kept as what stands for it.
    let copied = McpServer {
        name: "copied".into(),
        ..linear
    };
    assert!(matches!(copied.transport, McpTransport::Remote { .. }));
    let refused = client
        .request(Request::SaveMcpServer {
            replacing: None,
            server: copied,
        })
        .await;
    assert!(refused.is_err());
    let saved = server.data_dir.path().join("mcp-servers.json");
    let saved = std::fs::read_to_string(saved).expect("the servers");
    assert!(saved.contains("value-of-the-mcp-header") && !saved.contains("withheld"));

    // An agent's bridge gets none.
    let mut agent = server.connect_as(ClientKind::Mcp).await;
    let asked = Request::SettingValues(ValuesOf::McpServer("github".into()));
    assert!(agent.request(asked).await.is_err());
}
