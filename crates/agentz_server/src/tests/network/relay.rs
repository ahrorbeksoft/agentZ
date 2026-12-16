//! Cloud Relay: linking again for the same account answers with the grant it gave (two apps
//! at once included), turning it off keeps apps from turning it on by themselves, an
//! automatic enable leaves another account's link alone, and a failed link is shown. A
//! loopback fake stands for `agent.1lc.uz`'s relay API and a script for `cloudflared`:
//! never the real ones.

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use agentz_protocol::network::{RelayLinkGrant, RelayState};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::*;

const HOSTNAME: &str = "t-0123456789ab.1lc.uz";

/// The relay API's tunnel endpoints, counting the tunnels it was asked to ensure; while
/// `failing`, it answers them 503.
struct FakeRelay {
    url: String,
    ensures: Arc<AtomicUsize>,
    failing: Arc<AtomicBool>,
}

impl FakeRelay {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("binding the fake relay");
        let url = format!("http://{}", listener.local_addr().expect("its address"));
        let ensures = Arc::new(AtomicUsize::new(0));
        let failing = Arc::new(AtomicBool::new(false));
        let (counted, fails) = (ensures.clone(), failing.clone());
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let (counted, fails) = (counted.clone(), fails.clone());
                tokio::spawn(async move { answer(stream, &counted, &fails).await });
            }
        });
        Self {
            url,
            ensures,
            failing,
        }
    }

    fn ensures(&self) -> usize {
        self.ensures.load(Ordering::SeqCst)
    }
}

async fn answer(mut stream: tokio::net::TcpStream, ensures: &AtomicUsize, failing: &AtomicBool) {
    let mut request = Vec::new();
    let mut buffer = [0; 4096];
    // The head, then as much of the body as it says it has.
    loop {
        let Ok(read) = stream.read(&mut buffer).await else {
            return;
        };
        if read == 0 {
            return;
        }
        request.extend_from_slice(&buffer[..read]);
        let text = String::from_utf8_lossy(&request);
        if let Some(head_end) = text.find("\r\n\r\n") {
            let length = text[..head_end]
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())?
                })
                .unwrap_or(0);
            if request.len() >= head_end + 4 + length {
                break;
            }
        }
    }
    let text = String::from_utf8_lossy(&request);
    let request_line = text.lines().next().unwrap_or_default().to_string();
    let (status, body) = if request_line.starts_with("POST /api/relay/tunnels/ensure") {
        ensures.fetch_add(1, Ordering::SeqCst);
        // Slow enough that a second app's enable arrives while the first links.
        tokio::time::sleep(Duration::from_millis(300)).await;
        if failing.load(Ordering::SeqCst) {
            (
                "503 Service Unavailable",
                r#"{"error":"Relay is busy."}"#.to_string(),
            )
        } else {
            (
                "200 OK",
                format!(r#"{{"hostname":"{HOSTNAME}","tunnel_token":"tunnel"}}"#),
            )
        }
    } else {
        ("200 OK", "{}".to_string())
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    if let Err(error) = stream.write_all(response.as_bytes()).await {
        log::debug!("answering the relay client: {error}");
    }
}

/// A `cloudflared` that runs until it's stopped.
fn fake_cloudflared(folder: &std::path::Path) -> std::path::PathBuf {
    let path = folder.join("cloudflared");
    std::fs::write(&path, "#!/bin/sh\nexec sleep 600\n").expect("writing the fake cloudflared");
    #[cfg(unix)]
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
        .expect("making it runnable");
    path
}

/// A server listening on 127.0.0.1 that runs the fake `cloudflared`, with a client.
async fn relay_server() -> Option<(TestServer, TestClient, tempfile::TempDir)> {
    let server = TestServer::start()?;
    let mut client = server.connect().await;
    listen(&server, &mut client, BROWSERS).await;
    let scripts = tempfile::tempdir().expect("a folder for the fake");
    let cloudflared = fake_cloudflared(scripts.path());
    server
        .handle
        .on_server(move |server| {
            server
                .network_for_test()
                .use_cloudflared_for_test(cloudflared)
        })
        .await;
    Some((server, client, scripts))
}

fn enable(relay: &FakeRelay, account: &str, automatic: bool) -> NetworkRequest {
    NetworkRequest::EnableRelay {
        base_url: relay.url.clone(),
        session_token: format!("session-of-{account}"),
        account_username: account.into(),
        automatic,
    }
}

async fn linked(client: &mut TestClient, request: NetworkRequest) -> RelayLinkGrant {
    match network(client, request).await {
        NetworkResponse::RelayLinked(grant) => grant,
        response => panic!("unexpected response: {response:?}"),
    }
}

async fn refused(client: &mut TestClient, request: NetworkRequest) -> String {
    match client.request(Request::Network(request)).await {
        Err(error) => error.message,
        Ok(response) => panic!("unexpected response: {response:?}"),
    }
}

fn relay_devices(status: &NetworkStatus) -> usize {
    status
        .devices
        .iter()
        .filter(|device| device.name.starts_with("Cloud Relay"))
        .count()
}

/// Every new device token revokes the one before, so an enable where the relay is already
/// on for the same account answers with the grant it gave, and two apps enabling it at once
/// (the Mac app and a browser) are taken one at a time: both get the one token.
#[tokio::test(flavor = "multi_thread")]
async fn enabling_again_for_the_same_account_keeps_the_token() {
    let Some((server, mut client, _scripts)) = relay_server().await else {
        return;
    };
    let relay = FakeRelay::start().await;
    let mut browser = server.connect().await;

    let from_app = send(&mut client, enable(&relay, "alex", true)).await;
    let from_browser = send(&mut browser, enable(&relay, "alex", true)).await;
    let grants: Vec<RelayLinkGrant> = [
        response(&mut client, from_app).await,
        response(&mut browser, from_browser).await,
    ]
    .into_iter()
    .map(|result| match result {
        Ok(Response::Network(NetworkResponse::RelayLinked(grant))) => grant,
        result => panic!("unexpected response: {result:?}"),
    })
    .collect();
    assert_eq!(grants[0], grants[1]);
    assert_eq!(grants[0].hostname, HOSTNAME);
    assert_eq!(relay.ensures(), 1, "linked once");

    // Later, by the switch as much as by an app, it's the same grant still.
    assert_eq!(
        linked(&mut client, enable(&relay, "alex", false)).await,
        grants[0]
    );
    assert_eq!(relay.ensures(), 1);
    let shown = status(&mut client).await;
    assert!(shown.relay.enabled);
    assert_ne!(shown.relay.state, RelayState::Off);
    assert_eq!(shown.relay.account.as_deref(), Some("alex"));
    assert_eq!(relay_devices(&shown), 1);

    // An app signed in to another account leaves it alone; the switch links it anew.
    let message = refused(&mut client, enable(&relay, "sam", true)).await;
    assert!(message.contains("@alex"), "{message}");
    let relinked = linked(&mut client, enable(&relay, "sam", false)).await;
    assert_ne!(relinked.token, grants[0].token);
    let shown = status(&mut client).await;
    assert_eq!(shown.relay.account.as_deref(), Some("sam"));
    assert_eq!(relay_devices(&shown), 1, "the old account's device went");
}

/// Turned off in Settings › Sharing, it stays off for apps, kept in `relay.json`, until
/// the switch turns it on again.
#[tokio::test(flavor = "multi_thread")]
async fn turned_off_by_the_user_it_stays_off() {
    let Some((server, mut client, _scripts)) = relay_server().await else {
        return;
    };
    let relay = FakeRelay::start().await;
    linked(&mut client, enable(&relay, "alex", true)).await;
    assert!(!status(&mut client).await.relay.turned_off_by_user);

    client
        .ok(Request::Network(NetworkRequest::DisableRelay))
        .await;
    let off = status(&mut client).await.relay;
    assert!(!off.enabled);
    assert_eq!(off.state, RelayState::Off);
    assert!(off.turned_off_by_user);
    assert_eq!(off.account, None);
    let kept: serde_json::Value = serde_json::from_slice(
        &std::fs::read(server.data_dir.path().join("network/relay.json")).expect("relay.json"),
    )
    .expect("it parses");
    assert_eq!(kept["turned_off_by_user"], true);

    let message = refused(&mut client, enable(&relay, "alex", true)).await;
    assert!(message.contains("turned off"), "{message}");
    assert_eq!(relay.ensures(), 1);

    linked(&mut client, enable(&relay, "alex", false)).await;
    let on = status(&mut client).await.relay;
    assert!(on.enabled);
    assert!(!on.turned_off_by_user);
}

/// A link that fails says why in the status, where the switch shows it, while the relay
/// stays off; the next one clears it.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_enable_is_shown_in_the_status() {
    let Some((_server, mut client, _scripts)) = relay_server().await else {
        return;
    };
    let relay = FakeRelay::start().await;
    relay.failing.store(true, Ordering::SeqCst);
    let message = refused(&mut client, enable(&relay, "alex", true)).await;
    assert!(message.contains("Relay is busy."), "{message}");
    let failed = status(&mut client).await.relay;
    assert_eq!(failed.state, RelayState::Off);
    assert!(!failed.enabled);
    assert!(
        failed
            .error
            .as_deref()
            .is_some_and(|error| error.contains("Relay is busy.")),
        "{failed:?}"
    );

    relay.failing.store(false, Ordering::SeqCst);
    linked(&mut client, enable(&relay, "alex", true)).await;
    assert_eq!(status(&mut client).await.relay.error, None);
}
