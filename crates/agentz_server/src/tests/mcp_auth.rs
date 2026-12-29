//! MCP sign-ins through a real `TestServer` against [`fake`]'s loopback authorization +
//! MCP server: saving probes, Start binds its listener before discovery so the browser
//! GET and a pasted address finish the same sign-in, and Log Out revokes. The server is
//! given a real `ReqwestClient` — `may_contact` still keeps every request on loopback.

pub mod fake;

use agentz_protocol::mcp_servers::{McpServer, McpTransport, OAuthClient};
use agentz_protocol::mcp_sign_in::{McpSignInRequest, McpSignInState, McpSignInStatus};
use url::Url;

use anyhow::Result;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use fake::{FakeOAuth, Registration};

use super::*;

fn start_server() -> TestServer {
    let command = mock_agent().expect("python3 (the mock agent) on PATH");
    TestServer::start_with_config(
        tempfile::tempdir().expect("data dir"),
        tempfile::tempdir().expect("project dir"),
        command,
        mock_accounts(),
        None,
        |config| {
            config.http_client = Arc::new(reqwest_client::ReqwestClient::new());
        },
    )
    .expect("the test server to start")
}

fn remote(name: &str, url: &str, oauth: Option<OAuthClient>) -> McpServer {
    McpServer {
        name: name.into(),
        enabled: true,
        transport: McpTransport::Remote {
            url: url.into(),
            headers: Vec::new(),
            oauth,
        },
        kept_off: Vec::new(),
        sign_in: None,
        missing_environment: Vec::new(),
    }
}

async fn connect(server: &TestServer) -> TestClient {
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client
}

async fn save(client: &mut TestClient, replacing: Option<&str>, server: McpServer) {
    client
        .ok(Request::SaveMcpServer {
            replacing: replacing.map(str::to_string),
            server,
        })
        .await;
}

/// The server's sign-in state as the last `Event::McpServers` told it.
fn sign_in(client: &TestClient, name: &str) -> Option<McpSignInStatus> {
    client.events.iter().rev().find_map(|event| match event {
        Event::McpServers(servers) => servers
            .iter()
            .find(|server| server.name == name)
            .and_then(|server| server.sign_in.clone()),
        _ => None,
    })
}

async fn wait_for_sign_in(client: &mut TestClient, name: &str, state: McpSignInState) {
    client
        .wait_until(|client| sign_in(client, name).is_some_and(|status| status.state == state))
        .await;
}

/// Start's answer: the authorization URL to open.
async fn start(client: &mut TestClient, name: &str) -> Url {
    let response = client
        .ok(Request::McpSignIn(McpSignInRequest::Start {
            server: name.into(),
            client_secret: None,
        }))
        .await;
    let Response::McpSignInStarted { authorization_url } = response else {
        panic!("expected McpSignInStarted, got {response:?}");
    };
    Url::parse(&authorization_url).expect("an authorization URL")
}

/// The redirect an `authorization_url` answers, and the listener's page for it.
async fn authorize_and_call_back(authorization_url: &Url) -> RawResponse {
    let authorize = raw_get(authorization_url)
        .await
        .expect("the authorize page answered");
    assert_eq!(authorize.status, 302, "authorize redirects: {authorize:?}");
    let location = authorize
        .headers
        .get("location")
        .expect("a Location header")
        .clone();
    let callback = raw_get(&Url::parse(&location).expect("the redirect is a URL"))
        .await
        .expect("the listener answered");
    callback
}

struct RawResponse {
    status: u16,
    headers: BTreeMap<String, String>,
    body: String,
}

impl std::fmt::Debug for RawResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RawResponse")
            .field("status", &self.status)
            .field("headers", &self.headers)
            .finish()
    }
}

/// The browser, to a loopback page: no redirects, no body framing beyond read-to-close.
async fn raw_get(url: &Url) -> Result<RawResponse> {
    let host = url.host_str().expect("a host").to_string();
    let port = url.port_or_known_default().expect("a port");
    let mut target = url.path().to_string();
    if let Some(query) = url.query() {
        target += &format!("?{query}");
    }
    let mut stream = tokio::net::TcpStream::connect((host.as_str(), port)).await?;
    stream
        .write_all(
            format!("GET {target} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await?;
    let text = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").expect("a response head");
    let mut lines = head.lines();
    let status: u16 = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|word| word.parse().ok())
        .expect("a status line");
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_lowercase(), value.trim().to_string()))
        .collect();
    Ok(RawResponse {
        status,
        headers,
        body: body.to_string(),
    })
}

/// A JSON POST, the probe's shape.
async fn raw_post(url: &Url, bearer: Option<&str>, body: &[u8]) -> Result<RawResponse> {
    let host = url.host_str().expect("a host").to_string();
    let port = url.port_or_known_default().expect("a port");
    let mut request = format!(
        "POST {} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\nContent-Type: application/json\r\n",
        url.path()
    );
    if let Some(bearer) = bearer {
        request += &format!("Authorization: Bearer {bearer}\r\n");
    }
    request += &format!("Content-Length: {}\r\n\r\n", body.len());
    let mut stream = tokio::net::TcpStream::connect((host.as_str(), port)).await?;
    stream.write_all(request.as_bytes()).await?;
    stream.write_all(body).await?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await?;
    let text = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").expect("a response head");
    let mut lines = head.lines();
    let status: u16 = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|word| word.parse().ok())
        .expect("a status line");
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_lowercase(), value.trim().to_string()))
        .collect();
    Ok(RawResponse {
        status,
        headers,
        body: body.to_string(),
    })
}

/// The whole sign-in: save, wait for the probe's NeedsSignIn, Start, and drive the
/// browser steps. The pending attempt (Authenticating) is what came back.
async fn begin_sign_in(client: &mut TestClient, fake: &FakeOAuth, name: &str) -> Url {
    save(client, None, remote(name, &fake.mcp_url, None)).await;
    wait_for_sign_in(client, name, McpSignInState::NeedsSignIn).await;
    let authorization_url = start(client, name).await;
    wait_for_sign_in(client, name, McpSignInState::Authenticating).await;
    authorization_url
}

#[tokio::test(flavor = "multi_thread")]
async fn sign_in_by_browser_callback() {
    let server = start_server();
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;

    let authorization_url = begin_sign_in(&mut client, &fake, "fake").await;
    let callback = authorize_and_call_back(&authorization_url).await;
    assert_eq!(callback.status, 200);
    assert!(callback.body.contains("Signed in to fake"));
    wait_for_sign_in(&mut client, "fake", McpSignInState::SignedIn).await;
    let status = sign_in(&client, "fake").expect("a status");
    assert_eq!(status.issuer.as_deref(), Some(fake.url.as_str()));
    assert_eq!(status.registration.as_deref(), Some("dcr"));
    assert_eq!(status.scopes, vec!["read", "write"]);
    assert!(status.signed_in_at.is_some() && status.expires_at.is_some());

    let grants = server.data_dir.path().join("mcp-sign-ins.json");
    let stored = std::fs::read_to_string(&grants).expect("a grants file");
    assert!(stored.contains("\"fake\"") && stored.contains("refresh-"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&grants)
            .expect("grants metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "the grants are owner-only");
    }

    let (authorize_calls, token_calls, dcr_calls, _, unauthed, _) = fake.counts();
    assert_eq!(authorize_calls, 1);
    assert_eq!(token_calls, 1);
    assert_eq!(dcr_calls, 1);
    assert_eq!(unauthed, 2, "the save probe and Start's");

    // The kept token talks to the MCP endpoint.
    let token = fake.access_token().expect("an access token");
    let initialize = raw_post(
        &Url::parse(&fake.mcp_url).expect("mcp url"),
        Some(&token),
        br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
    )
    .await
    .expect("initialize");
    assert_eq!(initialize.status, 200);
    assert!(
        initialize
            .headers
            .get("mcp-session-id")
            .is_some_and(|session| session.starts_with("session-"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn sign_in_by_client_metadata() {
    let server = start_server();
    let fake = FakeOAuth::start(Registration::CimdOnly)
        .await
        .expect("fake");
    let mut client = connect(&server).await;

    let authorization_url = begin_sign_in(&mut client, &fake, "fake").await;
    // The agentZ client-metadata document URL is the client ID.
    let client_id = authorization_url
        .query_pairs()
        .find(|(name, _)| name == "client_id")
        .expect("a client_id")
        .1
        .into_owned();
    assert_eq!(client_id, "https://agent.1lc.uz/oauth/client-metadata.json");
    let callback = authorize_and_call_back(&authorization_url).await;
    assert_eq!(callback.status, 200);
    wait_for_sign_in(&mut client, "fake", McpSignInState::SignedIn).await;
    let status = sign_in(&client, "fake").expect("a status");
    assert_eq!(status.registration.as_deref(), Some("client-metadata"));
    let (_, _, dcr_calls, _, _, _) = fake.counts();
    assert_eq!(dcr_calls, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn sign_in_by_pasted_url() {
    let server = start_server();
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;

    let authorization_url = begin_sign_in(&mut client, &fake, "fake").await;
    // Where the browser would land: answer authorize, take its Location as the paste.
    let authorize = raw_get(&authorization_url).await.expect("authorize");
    let callback_url = authorize
        .headers
        .get("location")
        .expect("a Location header")
        .clone();
    client
        .ok(Request::McpSignIn(McpSignInRequest::Complete {
            server: "fake".into(),
            callback_url,
        }))
        .await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::SignedIn).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn callback_rejects_strays_but_the_sign_in_lives() {
    let server = start_server();
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;

    let authorization_url = begin_sign_in(&mut client, &fake, "fake").await;
    let redirect = Url::parse(
        authorization_url
            .query_pairs()
            .find(|(name, _)| name == "redirect_uri")
            .expect("a redirect_uri")
            .1
            .as_ref(),
    )
    .expect("the redirect_uri is a URL");

    // A stray path gets the failure page; the attempt is still under way.
    let stray = raw_get(&redirect.join("../gone").expect("stray path"))
        .await
        .expect("stray");
    assert_eq!(stray.status, 404);
    assert!(stray.body.contains("The sign-in didn&#x27;t work"));

    // So is a callback whose state isn't the one this attempt sent out.
    let wrong = raw_get(
        &Url::parse(&format!("{redirect}?code=anything&state=not-the-state"))
            .expect("wrong-state URL"),
    )
    .await
    .expect("wrong state");
    assert_eq!(wrong.status, 400);
    assert!(wrong.body.contains("The sign-in didn&#x27;t work"));
    let status = sign_in(&client, "fake").expect("a status");
    assert_eq!(status.state, McpSignInState::Authenticating);

    // The right one still signs in.
    let callback = authorize_and_call_back(&authorization_url).await;
    assert_eq!(callback.status, 200);
    wait_for_sign_in(&mut client, "fake", McpSignInState::SignedIn).await;
}

/// Declining in the browser ends the sign-in and says so, by the listener or a pasted address;
/// a refusal that isn't this attempt's changes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_declined_sign_in_ends() {
    let server = start_server();
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;
    let declined = McpSignInState::Error("OAuth authorization failed: access_denied".into());
    let refusal = |authorization_url: &Url, state: Option<&str>| {
        let parameter = |wanted: &str| {
            authorization_url
                .query_pairs()
                .find(|(name, _)| name == wanted)
                .map(|(_, value)| value.into_owned())
                .expect("the parameter")
        };
        let mut callback = Url::parse(&parameter("redirect_uri")).expect("a redirect_uri");
        callback
            .query_pairs_mut()
            .append_pair("error", "access_denied")
            .append_pair("state", state.unwrap_or(&parameter("state")));
        callback
    };

    let authorization_url = begin_sign_in(&mut client, &fake, "fake").await;
    let foreign = raw_get(&refusal(&authorization_url, Some("not-the-state")))
        .await
        .expect("answered");
    assert_eq!(foreign.status, 400);
    client.ok(Request::SubscribeSession).await;
    let status = sign_in(&client, "fake").expect("a status");
    assert_eq!(status.state, McpSignInState::Authenticating);
    let answer = raw_get(&refusal(&authorization_url, None))
        .await
        .expect("answered");
    assert_eq!(answer.status, 400);
    assert!(answer.body.contains("The sign-in didn&#x27;t work"));
    wait_for_sign_in(&mut client, "fake", declined.clone()).await;

    let authorization_url = start(&mut client, "fake").await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::Authenticating).await;
    let error = client
        .request(Request::McpSignIn(McpSignInRequest::Complete {
            server: "fake".into(),
            callback_url: refusal(&authorization_url, None).into(),
        }))
        .await
        .expect_err("a declined sign-in can't complete");
    assert!(error.message.contains("access_denied"), "{}", error.message);
    wait_for_sign_in(&mut client, "fake", declined).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_stops_the_attempt() {
    let server = start_server();
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;

    let authorization_url = begin_sign_in(&mut client, &fake, "fake").await;
    let redirect = Url::parse(
        authorization_url
            .query_pairs()
            .find(|(name, _)| name == "redirect_uri")
            .expect("a redirect_uri")
            .1
            .as_ref(),
    )
    .expect("the redirect_uri is a URL");
    client
        .ok(Request::McpSignIn(McpSignInRequest::Cancel {
            server: "fake".into(),
        }))
        .await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::NeedsSignIn).await;
    // The listener went with the attempt, and the canceled sign-in can't complete —
    // not through the listener and not pasted back.
    assert!(raw_get(&redirect).await.is_err(), "the listener is gone");
    let authorize = raw_get(&authorization_url).await.expect("authorize");
    let callback_url = authorize
        .headers
        .get("location")
        .expect("a Location header")
        .clone();
    let error = client
        .request(Request::McpSignIn(McpSignInRequest::Complete {
            server: "fake".into(),
            callback_url,
        }))
        .await
        .expect_err("a canceled sign-in can't complete");
    assert!(error.message.contains("no sign-in under way"));
    let (authorize_calls, _, _, _, _, _) = fake.counts();
    assert_eq!(
        authorize_calls, 1,
        "only the canceled authorize page was fetched"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_replaced_start_completes_only_the_latest() {
    let server = start_server();
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;

    let first_url = begin_sign_in(&mut client, &fake, "fake").await;
    // A second Start replaces the attempt: the first sign-in can't finish.
    let second_url = start(&mut client, "fake").await;

    // The first attempt's redirect (what its authorize page would have sent the
    // browser to) isn't the live attempt's address, so pasting it is refused.
    let first_authorize = raw_get(&first_url).await.expect("authorize");
    let first_callback = first_authorize
        .headers
        .get("location")
        .expect("a Location header")
        .clone();
    let error = client
        .request(Request::McpSignIn(McpSignInRequest::Complete {
            server: "fake".into(),
            callback_url: first_callback,
        }))
        .await
        .expect_err("a replaced sign-in can't complete");
    assert!(error.message.contains("isn't from this sign-in"));
    wait_for_sign_in(&mut client, "fake", McpSignInState::Authenticating).await;

    // The replacement signs in.
    let callback = authorize_and_call_back(&second_url).await;
    assert_eq!(callback.status, 200);
    wait_for_sign_in(&mut client, "fake", McpSignInState::SignedIn).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn client_needed_until_one_is_configured() {
    let server = start_server();
    let fake = FakeOAuth::start(Registration::NoRegistration)
        .await
        .expect("fake");
    let mut client = connect(&server).await;

    save(&mut client, None, remote("fake", &fake.mcp_url, None)).await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::NeedsSignIn).await;
    // Nothing to register through: Start answers Ok and the row says what's missing.
    let response = client
        .ok(Request::McpSignIn(McpSignInRequest::Start {
            server: "fake".into(),
            client_secret: None,
        }))
        .await;
    assert!(matches!(response, Response::Ok));
    wait_for_sign_in(&mut client, "fake", McpSignInState::ClientNeeded).await;

    // Configuring a client id by hand makes the same Start work.
    save(
        &mut client,
        Some("fake"),
        remote(
            "fake",
            &fake.mcp_url,
            Some(OAuthClient {
                client_id: "manual-client".into(),
            }),
        ),
    )
    .await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::NeedsSignIn).await;
    let authorization_url = start(&mut client, "fake").await;
    let callback = authorize_and_call_back(&authorization_url).await;
    assert_eq!(callback.status, 200);
    wait_for_sign_in(&mut client, "fake", McpSignInState::SignedIn).await;
    let status = sign_in(&client, "fake").expect("a status");
    assert_eq!(status.registration.as_deref(), Some("configured"));
}

#[tokio::test(flavor = "multi_thread")]
async fn changing_the_url_ends_the_sign_in() {
    let server = start_server();
    let first = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let second = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;

    let authorization_url = begin_sign_in(&mut client, &first, "fake").await;
    let callback = authorize_and_call_back(&authorization_url).await;
    assert_eq!(callback.status, 200);
    wait_for_sign_in(&mut client, "fake", McpSignInState::SignedIn).await;

    // The same name pointed at another server signs out and asks again.
    save(
        &mut client,
        Some("fake"),
        remote("fake", &second.mcp_url, None),
    )
    .await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::NeedsSignIn).await;
    let stored = std::fs::read_to_string(server.data_dir.path().join("mcp-sign-ins.json"))
        .expect("a grants file");
    assert!(!stored.contains("access-"), "the stale grant is gone");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_authorization_header_skips_sign_ins() {
    let server = start_server();
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;

    let mut server_with_header = remote("fake", &fake.mcp_url, None);
    let McpTransport::Remote { headers, .. } = &mut server_with_header.transport else {
        unreachable!()
    };
    headers.push(("Authorization".into(), "Bearer their-token".into()));
    save(&mut client, None, server_with_header).await;

    // The saved server's row is published with no sign-in, and nothing probed it.
    client
        .wait_until(|client| {
            client
                .events
                .iter()
                .rev()
                .find_map(|event| match event {
                    Event::McpServers(servers) => {
                        servers.iter().find(|server| server.name == "fake")
                    }
                    _ => None,
                })
                .is_some()
        })
        .await;
    assert!(sign_in(&client, "fake").is_none());
    let (_, _, _, _, unauthed, _) = fake.counts();
    assert_eq!(unauthed, 0, "a server with static auth is never probed");

    let error = client
        .request(Request::McpSignIn(McpSignInRequest::Start {
            server: "fake".into(),
            client_secret: None,
        }))
        .await
        .expect_err("no sign-in for a server with its own Authorization");
    assert!(error.message.contains("doesn't take a sign-in"));
}

/// A public server that answers without asking for a sign-in is said to need none, so its row
/// doesn't offer one that can only fail.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_asks_for_no_sign_in_says_so() {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let server = start_server();
    let public = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("listens");
    let address = public.local_addr().expect("an address");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = public.accept().await {
            let mut request = [0; 4096];
            stream.read(&mut request).await.expect("reads");
            let answer = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}";
            stream.write_all(answer).await.expect("answers");
        }
    });
    let mut client = connect(&server).await;
    let public = remote("public", &format!("http://{address}/mcp"), None);
    save(&mut client, None, public).await;
    wait_for_sign_in(&mut client, "public", McpSignInState::NotAsked).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn log_out_revokes_and_forgets() {
    let server = start_server();
    let fake = FakeOAuth::start(Registration::Dcr).await.expect("fake");
    let mut client = connect(&server).await;

    let authorization_url = begin_sign_in(&mut client, &fake, "fake").await;
    authorize_and_call_back(&authorization_url).await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::SignedIn).await;

    client
        .ok(Request::McpSignIn(McpSignInRequest::LogOut {
            server: "fake".into(),
        }))
        .await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::NeedsSignIn).await;
    let stored = std::fs::read_to_string(server.data_dir.path().join("mcp-sign-ins.json"))
        .expect("a grants file");
    assert!(!stored.contains("access-"), "the grant is gone");
    // The RFC 7009 revoke is off the actor: give it a beat, then count it.
    tokio::time::timeout(TIMEOUT, async {
        loop {
            if fake.counts().5 == 1 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the refresh token was revoked");
    let error = client
        .request(Request::McpSignIn(McpSignInRequest::LogOut {
            server: "fake".into(),
        }))
        .await
        .expect_err("no second sign-out");
    assert!(error.message.contains("no sign-in"));
}

#[tokio::test(flavor = "multi_thread")]
async fn debug_never_holds_a_secret() {
    let request = McpSignInRequest::Complete {
        server: "fake".into(),
        callback_url: "http://127.0.0.1:1/callback?code=the-code&state=the-state".into(),
    };
    let printed = format!("{request:?}");
    assert!(!printed.contains("the-code") && !printed.contains("the-state"));
    let request = McpSignInRequest::Start {
        server: "fake".into(),
        client_secret: Some("topsecret".into()),
    };
    assert!(!format!("{request:?}").contains("topsecret"));

    let grant = crate::mcp_auth::Grant {
        name: "fake".into(),
        url: "http://127.0.0.1:1/mcp".into(),
        issuer: Url::parse("http://127.0.0.1:1").expect("issuer"),
        token_endpoint: Url::parse("http://127.0.0.1:1/token").expect("token endpoint"),
        revocation_endpoint: None,
        resource: "http://127.0.0.1:1".into(),
        scopes: vec!["read".into()],
        registration: crate::mcp_auth::OAuthClientRegistration {
            client_id: "client".into(),
            client_secret: Some("grant-secret".into()),
            via: crate::mcp_auth::RegistrationVia::Dcr,
        },
        tokens: crate::mcp_auth::OAuthTokens {
            access_token: "access-secret".into(),
            refresh_token: Some("refresh-secret".into()),
            expires_at: None,
            scopes: Vec::new(),
        },
        signed_in_at: SystemTime::now(),
        renewed_at: None,
    };
    let printed = format!("{grant:?}");
    for secret in ["grant-secret", "access-secret", "refresh-secret"] {
        assert!(!printed.contains(secret), "{secret} leaked into Debug");
    }
}
