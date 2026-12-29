//! The Agent HTTPS exit and an account's Network exit (design/account-sync): the exit refuses
//! what has no working credential (407) and hosts off the list (403), and a revoked machine;
//! an account with an exit has its agent, its login check and its usage reads given the route,
//! restarts on a change, and fails its turn saying the exit isn't reachable. The exit listens
//! on 127.0.0.1 here, and nothing reaches a real host.

use std::net::SocketAddr;

use agentz_protocol::https_exit::{ExitGrant, unreachable_message};
use agentz_protocol::network::{NetworkRequest, NetworkResponse, NetworkSettings};
use base64::Engine as _;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

use super::*;

const EXIT_ON: NetworkSettings = NetworkSettings {
    this_network: true,
    tailscale: false,
    browsers: false,
    trust_tailscale: true,
    https_exit: true,
    connected_apps: true,
};

async fn network(client: &mut TestClient, request: NetworkRequest) -> NetworkResponse {
    match client.ok(Request::Network(request)).await {
        Response::Network(response) => response,
        response => panic!("unexpected response: {response:?}"),
    }
}

/// Answers each connection with "vendor:" and what it was sent.
async fn fake_vendor() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("binds");
    let address = listener.local_addr().expect("an address");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buffer = [0; 256];
                if let Ok(read) = stream.read(&mut buffer).await {
                    let mut answer = b"vendor:".to_vec();
                    answer.extend_from_slice(&buffer[..read]);
                    stream.write_all(&answer).await.ok();
                }
            });
        }
    });
    address
}

/// `CONNECT host:port` to the exit, as `credentials` if given: the status, and what came back
/// for "hello" once tunneled.
async fn connect(
    exit: SocketAddr,
    target: &str,
    credentials: Option<(&str, &str)>,
) -> (u16, String) {
    let mut stream = TcpStream::connect(exit).await.expect("connects");
    let authorization = credentials
        .map(|(user, password)| {
            let encoded =
                base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}"));
            format!("Proxy-Authorization: Basic {encoded}\r\n")
        })
        .unwrap_or_default();
    stream
        .write_all(format!("CONNECT {target} HTTP/1.1\r\n{authorization}\r\n").as_bytes())
        .await
        .expect("sends");
    let (status, _) = crate::proxy_connect::read_answer(&mut stream)
        .await
        .expect("an answer");
    if status != 200 {
        return (status, String::new());
    }
    stream.write_all(b"hello").await.expect("sends");
    let mut buffer = [0; 64];
    let read = stream.read(&mut buffer).await.expect("reads");
    (
        status,
        String::from_utf8_lossy(&buffer[..read]).into_owned(),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn the_exit_lets_in_only_granted_machines_and_only_to_vendors() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let vendor = fake_vendor().await;
    server
        .handle
        .on_server(move |server| {
            let network = server.network_for_test();
            network.listen_on_loopback_for_test();
            network.set_exit_dial_for_test(std::sync::Arc::new(move |_host, _port| {
                TcpStream::connect(vendor).boxed()
            }));
        })
        .await;
    // Not granted while it doesn't listen.
    let grant = NetworkRequest::GrantExit {
        machine_id: "proton-id".into(),
        name: "proton".into(),
    };
    assert!(
        client
            .request(Request::Network(grant.clone()))
            .await
            .is_err()
    );
    let status = match network(&mut client, NetworkRequest::Set(EXIT_ON)).await {
        NetworkResponse::Status(status) => status,
        response => panic!("unexpected response: {response:?}"),
    };
    assert_eq!(status.exit.listening.len(), 1, "{status:?}");
    let exit: SocketAddr = status.exit.listening[0]
        .address
        .parse()
        .expect("an address");
    // Its own port, not the devices'.
    assert_ne!(Some(exit.port()), status.port);

    let NetworkResponse::ExitGrant(grant) = network(&mut client, grant).await else {
        panic!("expected a grant");
    };
    assert_eq!(grant.addresses, vec![exit.to_string()]);
    let credentials = Some((grant.username.as_str(), grant.password.as_str()));

    assert_eq!(connect(exit, "api.anthropic.com:443", None).await.0, 407);
    assert_eq!(
        connect(
            exit,
            "api.anthropic.com:443",
            Some((&grant.username, "wrong"))
        )
        .await
        .0,
        407
    );
    assert_eq!(connect(exit, "github.com:443", credentials).await.0, 403);
    assert_eq!(
        connect(exit, "api.anthropic.com:22", credentials).await.0,
        403
    );
    assert_eq!(
        connect(exit, "api.anthropic.com:443", credentials).await,
        (200, "vendor:hello".to_string())
    );
    let NetworkResponse::Status(status) = network(&mut client, NetworkRequest::Status).await else {
        panic!("expected the status");
    };
    assert_eq!(status.exit.machines[0].name, "proton");
    assert!(status.exit.machines[0].last_used.is_some());

    assert_eq!(
        client
            .ok(Request::Network(NetworkRequest::RevokeExit(
                "proton-id".into()
            )))
            .await,
        Response::Ok
    );
    assert_eq!(
        connect(exit, "api.anthropic.com:443", credentials).await.0,
        407
    );
}

/// A grant for an exit at `address`, as the app hands it from the exit's machine.
fn grant_at(address: &str) -> ExitGrant {
    ExitGrant {
        machine_id: "mac-id".into(),
        machine_name: "This Mac".into(),
        addresses: vec![address.into()],
        username: "user".into(),
        password: "secret".into(),
    }
}

/// A port nothing listens on.
fn closed_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("binds");
    listener.local_addr().expect("an address").port()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_accounts_agent_login_check_and_usage_reads_take_its_route() {
    // Its sessions load as its agent restarts on the route.
    let history = tempfile::tempdir().expect("temp dir");
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.args.push(
        history
            .path()
            .join("history.json")
            .to_string_lossy()
            .into_owned(),
    );
    let description = crate::AgentDescription {
        login_check: crate::LoginCheck::Command(crate::StatusCommand {
            program: None,
            args: vec!["--status".into()],
            after_agent_args: true,
            logged_in: crate::LoggedIn::Pointer("/logged_in".into()),
        }),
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
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let account = AccountId(1);
    let agent_id = AgentId::new("mock");
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    prompt_and_wait(&mut client, thread_id, "proxy").await;
    assert!(agent_text(client.thread(connection)).contains("Proxy: none none none none"));

    let exit = format!("127.0.0.1:{}", closed_port());
    client
        .ok(Request::SetNetworkExit {
            agent_id: agent_id.clone(),
            account,
            exit: Some(grant_at(&exit)),
        })
        .await;
    client
        .wait_until(|client| {
            client
                .accounts("mock")
                .account(account)
                .and_then(|account| account.choices.network_exit.as_ref())
                .is_some_and(|exit| exit.machine_name == "This Mac")
        })
        .await;
    // The thread's agent restarted on the route.
    client.wait_until_ready(thread_id).await;
    prompt_and_wait(&mut client, thread_id, "proxy").await;
    let text = agent_text(client.thread(connection));
    let route = text
        .rsplit("Proxy: ")
        .next()
        .and_then(|proxies| proxies.split_whitespace().next())
        .expect("a route")
        .to_string();
    assert!(route.starts_with("http://mock-1:"), "{text}");
    assert!(route.contains("@127.0.0.1:"), "{text}");
    assert!(
        text.ends_with(&format!("Proxy: {route} {route} {route} {route}")),
        "{text}"
    );

    // Its login check and its usage read run with it too.
    let home = server.data_dir.path().join("accounts/mock/1");
    let Response::LoginSessionOpened(_) = client
        .ok(Request::OpenLoginSession {
            agent_id: agent_id.clone(),
            account: Some(account),
        })
        .await
    else {
        panic!("expected a login session");
    };
    client
        .ok(Request::RefreshUsage {
            agent_id: agent_id.clone(),
            account: Some(account),
        })
        .await;
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let proxies = std::fs::read_to_string(home.join("proxies")).unwrap_or_default();
        if proxies.contains(&format!("status {route}"))
            && proxies.contains(&format!("usage {route}"))
        {
            break;
        }
        assert!(Instant::now() < deadline, "only noted: {proxies:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    // The exit doesn't answer: the turn fails saying so, rather than going direct.
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("connect api.anthropic.com"),
            message_id: None,
        })
        .await;
    let message = unreachable_message("This Mac");
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && thread.turn_error().map(|error| error.to_string()) == Some(message.clone())
                && thread.state.failed_message == Some(FailedMessage::TurnFailed)
        })
        .await;
    assert_eq!(
        client
            .accounts("mock")
            .account(account)
            .and_then(|account| account.exit_error.clone()),
        Some(message)
    );

    // Direct again: the agent restarts without the route.
    client
        .ok(Request::SetNetworkExit {
            agent_id,
            account,
            exit: None,
        })
        .await;
    client.wait_until_ready(thread_id).await;
    prompt_and_wait(&mut client, thread_id, "proxy").await;
    assert!(
        agent_text(client.thread(connection)).ends_with("Proxy: none none none none"),
        "{}",
        agent_text(client.thread(connection))
    );
    assert_eq!(
        client
            .accounts("mock")
            .account(account)
            .and_then(|account| account.exit_error.clone()),
        None
    );
}
