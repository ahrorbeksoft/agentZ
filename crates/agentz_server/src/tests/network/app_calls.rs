//! Connected apps' calls at `/app/call`, as the account's Worker sends them down the Cloud
//! Relay tunnel: only its own signature, for this machine and this account, for a call and
//! not a device, and in time, gets one in, and only while the machine's switch is on. What an
//! app may then do is `tests/connected_apps.rs`'.

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::account_access::{hello, linked_relay, refusal, socket};
use super::relay::fake::ACCOUNT_ID;
use super::relay::relay_server;
use super::*;
use crate::network::TestSigner;
use projects::ConnectedAppId;

const APP: ConnectedAppId = ConnectedAppId(uuid::Uuid::from_u128(7));

/// Sends a request as `cloudflared` does and returns its status and JSON.
async fn send_raw(port: u16, request: &[u8]) -> (u16, Value) {
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connects");
    // An answer that comes before all of it was read ends the writing.
    stream.write_all(request).await.ok();
    let mut answer = Vec::new();
    tokio::time::timeout(TIMEOUT, stream.read_to_end(&mut answer))
        .await
        .expect("an answer in time")
        .expect("reads");
    let answer = String::from_utf8(answer).expect("text");
    let (head, body) = answer.split_once("\r\n\r\n").expect("a response");
    let status = head
        .split(' ')
        .nth(1)
        .and_then(|status| status.parse().ok())
        .expect("a status");
    (status, serde_json::from_str(body).unwrap_or_default())
}

async fn call_with(port: u16, headers: &str, credential: &str, body: &str) -> (u16, Value) {
    let request = format!(
        "POST /app/call HTTP/1.1\r\nHost: t.1lc.uz\r\ncf-ray: 8f0c-WAW\r\n{headers}\
         Authorization: Bearer {credential}\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    send_raw(port, request.as_bytes()).await
}

async fn call(port: u16, credential: &str) -> (u16, Value) {
    let body = r#"{"tool": "agentz_agent_capabilities", "arguments": {}}"#;
    call_with(port, "", credential, body).await
}

fn credential(signer: &TestSigner, account: &str, machine: &str, expires_in: i64) -> String {
    signer.sign_app_call(account, machine, APP, "Claude Code", "read", expires_in)
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_workers_credential_for_a_call_here_lets_an_app_in() {
    let Some((_server, mut client, _scripts)) = relay_server().await else {
        return;
    };
    let unlinked = status(&mut client).await.port.expect("it listens");
    let signer = TestSigner::new();
    let (code, _) = call(unlinked, &credential(&signer, ACCOUNT_ID, "m", 300)).await;
    assert_eq!(code, 401, "without Cloud Relay");

    let (relay, port, machine) = linked_relay(&mut client).await;
    let good = credential(&relay.signer, ACCOUNT_ID, &machine, 300);
    let (code, answer) = call(port, &good).await;
    assert_eq!(code, 200, "{answer}");
    assert_eq!(answer["isError"], json!(false));
    let text = answer["content"][0]["text"].as_str().expect("text");
    assert!(text.contains("\"mock\""), "{text}");

    let payload = good.split('.').next().expect("claims");
    let (_, signature) = good.split_once('.').expect("a signature");
    let raised = relay
        .signer
        .sign_app_call(ACCOUNT_ID, &machine, APP, "Claude Code", "full", 300);
    let raised = raised.split('.').next().expect("claims");
    for (why, refused) in [
        ("none", String::new()),
        ("no signature", payload.to_string()),
        ("other claims under it", format!("{raised}.{signature}")),
        (
            "another's signature",
            credential(&signer, ACCOUNT_ID, &machine, 300),
        ),
        (
            "expired",
            credential(&relay.signer, ACCOUNT_ID, &machine, -1),
        ),
        (
            "another machine's",
            credential(&relay.signer, ACCOUNT_ID, "other", 300),
        ),
        (
            "another account's",
            credential(&relay.signer, "user-eve", &machine, 300),
        ),
        (
            "a device's",
            relay.signer.sign(ACCOUNT_ID, "session-1", &machine, 300),
        ),
        (
            "a level nobody knows",
            relay
                .signer
                .sign_app_call(ACCOUNT_ID, &machine, APP, "Claude Code", "threads", 300),
        ),
    ] {
        let (code, answer) = call(port, &refused).await;
        assert_eq!(code, 401, "{why}: {answer}");
        assert!(answer.get("content").is_none(), "{why}: {answer}");
    }

    // Nor does an app's credential let anything in as a device.
    let mut device = socket(port, true, None).await;
    let welcome = hello(&mut device, &NetworkHello::AccountAccess(good)).await;
    refusal(welcome);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_is_one_plain_request_from_no_page() {
    let Some((_server, mut client, _scripts)) = relay_server().await else {
        return;
    };
    let (relay, port, machine) = linked_relay(&mut client).await;
    let good = credential(&relay.signer, ACCOUNT_ID, &machine, 300);
    let body = r#"{"tool": "agentz_project_list"}"#;

    let (code, _) = call_with(port, "Origin: https://agent.1lc.uz\r\n", &good, body).await;
    assert_eq!(code, 403, "a page's");
    let (code, _) = call_with(port, "", &good, "not a call").await;
    assert_eq!(code, 400);
    let request = format!("GET /app/call HTTP/1.1\r\nAuthorization: Bearer {good}\r\n\r\n");
    assert_eq!(send_raw(port, request.as_bytes()).await.0, 405);
    let large = json!({"tool": "agentz_project_list", "arguments": {"x": "a".repeat(1 << 20)}});
    let (code, _) = call_with(port, "", &good, &large.to_string()).await;
    assert_eq!(code, 413);

    // `cloudflared` may pass a body on in chunks.
    let (first, second) = body.split_at(10);
    let request = format!(
        "POST /app/call HTTP/1.1\r\nAuthorization: Bearer {good}\r\n\
         Transfer-Encoding: chunked\r\n\r\n{:x}\r\n{first}\r\n{:x};x=y\r\n{second}\r\n0\r\n\r\n",
        first.len(),
        second.len()
    );
    let (code, answer) = send_raw(port, request.as_bytes()).await;
    assert_eq!(code, 200, "{answer}");
    let endless = format!(
        "POST /app/call HTTP/1.1\r\nAuthorization: Bearer {good}\r\n\
         Transfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\n"
    );
    assert_eq!(send_raw(port, endless.as_bytes()).await.0, 413);
}

/// The switch in Settings › Sharing holds whatever the Worker sends, which hears of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_lets_no_app_in_while_its_switch_is_off() {
    let Some((_server, mut client, _scripts)) = relay_server().await else {
        return;
    };
    let (relay, port, machine) = linked_relay(&mut client).await;
    let good = credential(&relay.signer, ACCOUNT_ID, &machine, 300);
    let says = async |apps: u32| {
        tokio::time::timeout(TIMEOUT, async {
            loop {
                let last = relay
                    .seen()
                    .into_iter()
                    .rev()
                    .find(|seen| seen.line.contains("/heartbeat"));
                let said: Option<Value> =
                    last.and_then(|seen| serde_json::from_str(&seen.body).ok());
                if said.is_some_and(|said| said["apps"] == json!(apps)) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("a heartbeat that says so");
    };
    assert_eq!(call(port, &good).await.0, 200, "on by default");
    says(1).await;

    let off = NetworkSettings {
        connected_apps: false,
        ..BROWSERS
    };
    network(&mut client, NetworkRequest::Set(off)).await;
    let (code, answer) = call(port, &good).await;
    assert_eq!(code, 403, "{answer}");
    says(0).await;
    // A stranger isn't told how the switch stands.
    assert_eq!(call(port, "x.y").await.0, 401);

    network(&mut client, NetworkRequest::Set(BROWSERS)).await;
    assert_eq!(call(port, &good).await.0, 200);
    says(1).await;
}
