//! The route's split: a vendor's host through a fake upstream exit, with this machine's
//! credential and the account named; any other host straight to it; nothing without the
//! account's own credential; and a 502, never a direct connection, when the exit is down.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use futures::FutureExt as _;
use futures::StreamExt as _;
use tokio::io::AsyncReadExt as _;
use tokio::net::{TcpListener, TcpStream};

use super::*;
use crate::proxy_connect::Dial;

/// Answers each connection with what it was sent, after `prefix`.
async fn echo_server(prefix: &'static str) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("binds");
    let address = listener.local_addr().expect("an address");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buffer = [0; 1024];
                while let Ok(read) = stream.read(&mut buffer).await {
                    if read == 0 {
                        break;
                    }
                    let mut answer = prefix.as_bytes().to_vec();
                    answer.extend_from_slice(&buffer[..read]);
                    if stream.write_all(&answer).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    address
}

/// A fake exit: takes any CONNECT with `user:secret`, notes its request's head, and tunnels to
/// an echo server that answers "exit:".
async fn fake_exit(requests: Arc<parking_lot::Mutex<Vec<String>>>) -> SocketAddr {
    let echo = echo_server("exit:").await;
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("binds");
    let address = listener.local_addr().expect("an address");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let requests = requests.clone();
            tokio::spawn(async move {
                let (head, _) = read_request(&mut stream).await.expect("a request");
                requests.lock().push(format!(
                    "{} {} as {:?} for {:?}",
                    head.method,
                    head.target,
                    head.proxy_credentials(),
                    head.header(agentz_protocol::https_exit::ACCOUNT_HEADER)
                ));
                if head.proxy_credentials() != Some(("user".into(), "secret".into())) {
                    refuse(&mut stream, Refusal::AuthenticationRequired)
                        .await
                        .ok();
                    return;
                }
                let upstream = TcpStream::connect(echo).await.expect("connects");
                tunnel_opened(&mut stream).await.expect("answers");
                splice(stream, Vec::new(), upstream, Vec::new()).await.ok();
            });
        }
    });
    address
}

/// Connects named hosts to the addresses given.
fn dial_to(hosts: HashMap<&'static str, SocketAddr>) -> Dial {
    Arc::new(move |host: String, _port: u16| {
        let address = hosts.get(host.as_str()).copied();
        async move {
            match address {
                Some(address) => TcpStream::connect(address).await,
                None => Err(std::io::Error::new(
                    std::io::ErrorKind::ConnectionRefused,
                    format!("no route to {host} in this test"),
                )),
            }
        }
        .boxed()
    })
}

/// Sends `CONNECT host:443` through the proxy at `url`, then "hello" through the tunnel:
/// the status, and what came back.
async fn connect(url: &str, host: &str, credentials: bool) -> (u16, String) {
    let url = url::Url::parse(url).expect("a URL");
    let mut stream = TcpStream::connect(("127.0.0.1", url.port().expect("a port")))
        .await
        .expect("connects");
    let authorization = if credentials {
        use base64::Engine as _;
        let encoded = base64::engine::general_purpose::STANDARD.encode(format!(
            "{}:{}",
            url.username(),
            url.password().unwrap_or_default()
        ));
        format!("Proxy-Authorization: Basic {encoded}\r\n")
    } else {
        String::new()
    };
    stream
        .write_all(format!("CONNECT {host}:443 HTTP/1.1\r\n{authorization}\r\n").as_bytes())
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

fn route() -> AccountRoute {
    AccountRoute {
        agent_id: AgentId::new("claude-acp"),
        account: AccountId(3),
        machine_id: "mac-id".into(),
        machine_name: "This Mac".into(),
        label: "Claude Agent · Work".into(),
    }
}

fn grant(addresses: Vec<String>) -> ExitGrant {
    ExitGrant {
        machine_id: "mac-id".into(),
        machine_name: "This Mac".into(),
        addresses,
        username: "user".into(),
        password: "secret".into(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn vendors_go_through_the_exit_and_the_rest_goes_direct() {
    let data_dir = tempfile::tempdir().expect("a folder");
    let (inputs, _outputs) = mpsc::unbounded();
    let routes = ExitRoutes::new(data_dir.path(), tokio::runtime::Handle::current(), inputs);
    let requests = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let exit = fake_exit(requests.clone()).await;
    let direct = echo_server("direct:").await;
    routes.set_dial_for_test(dial_to(HashMap::from([
        ("exit.test", exit),
        ("github.com", direct),
    ])));
    routes
        .add_exit(&grant(vec![
            // Not answering, so the next one is tried.
            "unreachable.test:7401".into(),
            "exit.test:7401".into(),
        ]))
        .expect("kept");
    routes.set_accounts(vec![route()]);
    let url = routes
        .proxy_url(&AgentId::new("claude-acp"), AccountId(3))
        .expect("a route");

    assert_eq!(
        connect(&url, "api.anthropic.com", true).await,
        (200, "exit:hello".to_string())
    );
    assert_eq!(
        requests.lock().as_slice(),
        [
            "CONNECT api.anthropic.com:443 as Some((\"user\", \"secret\")) for Some(\"Claude Agent \
             · Work\")"
        ]
    );
    assert_eq!(
        connect(&url, "github.com", true).await,
        (200, "direct:hello".to_string())
    );
    assert_eq!(requests.lock().len(), 1, "github.com went direct");

    // Nothing on the machine uses the route without the account's credential.
    assert_eq!(connect(&url, "github.com", false).await.0, 407);
    let wrong = url.replace("@127", "x@127");
    assert_eq!(connect(&wrong, "github.com", true).await.0, 407);

    // Kept, readable by the user alone.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(data_dir.path().join("network/exit-routes.json"))
            .expect("saved")
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_vendor_never_goes_direct_when_the_exit_is_down() {
    let data_dir = tempfile::tempdir().expect("a folder");
    let (inputs, mut outputs) = mpsc::unbounded();
    let routes = ExitRoutes::new(data_dir.path(), tokio::runtime::Handle::current(), inputs);
    let direct = echo_server("direct:").await;
    // The vendor's host itself answers, but the exit doesn't.
    routes.set_dial_for_test(dial_to(HashMap::from([("api.anthropic.com", direct)])));
    routes
        .add_exit(&grant(vec!["exit.test:7401".into()]))
        .expect("kept");
    routes.set_accounts(vec![route()]);
    let url = routes
        .proxy_url(&AgentId::new("claude-acp"), AccountId(3))
        .expect("a route");

    assert_eq!(connect(&url, "api.anthropic.com", true).await.0, 502);
    // The server hears of it, to fail the account's turns.
    let heard = tokio::time::timeout(std::time::Duration::from_secs(5), outputs.next())
        .await
        .expect("in time");
    assert!(matches!(heard, Some(Input::Run(_))));
}
