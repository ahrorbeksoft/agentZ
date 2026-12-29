//! The thread's MCP sign-in cards (design/mcp-auth topics 3+4), against a real
//! `TestServer`: `wait_for_mcp_sign_in` — the seam the future add call takes once its
//! save and probe have shown the sign-in needed — is driven through `Input::Run` on
//! the actor's inbox, as a tool call's handler will. The sign-in itself runs [`fake`]'s
//! loopback OAuth for real, and the mid-thread notice comes of a real relayed call's
//! 401 in a mock agent's busy turn.

use agentz_protocol::mcp_servers::McpServer;
use agentz_protocol::mcp_sign_in::{McpSignInCard, McpSignInRequest, McpSignInState};
use anyhow::Result;
use futures::channel::oneshot;
use url::Url;

use super::mcp_auth::fake::{FakeOAuth, Registration};
use super::mcp_proxy::{
    connect, raw_get, remote, save, session_server_entry, signed_in, start_server_with,
    wait_for_sign_in,
};
use super::*;

use crate::server::Input;

/// `wait_for_mcp_sign_in` on the actor, as an add call's handler runs it: the call's
/// answer channel, and whether the wait took.
fn wait_for_sign_in_call(
    server: &TestServer,
    thread_id: ThreadId,
    tool_call_id: &str,
    name: &str,
) -> (oneshot::Receiver<Value>, oneshot::Receiver<Result<()>>) {
    let (reply, answer) = oneshot::channel();
    let (taken, result) = oneshot::channel();
    let tool_call_id = tool_call_id.to_string();
    let name = name.to_string();
    server
        .handle
        .inputs
        .unbounded_send(Input::Run(Box::new(move |server| {
            if taken
                .send(server.wait_for_mcp_sign_in(thread_id, tool_call_id, name, reply))
                .is_err()
            {
                panic!("the test dropped the wait's result");
            }
        })))
        .expect("the actor's inbox");
    (answer, result)
}

/// Ends `tool_call_id`'s wait as its timer would (`mcp_sign_in_wait_gone`), without
/// sleeping its ten minutes out.
fn expire_sign_in_wait(server: &TestServer, thread_id: ThreadId, tool_call_id: &str) {
    let tool_call_id = tool_call_id.to_string();
    server
        .handle
        .inputs
        .unbounded_send(Input::Run(Box::new(move |server| {
            server.mcp_sign_in_wait_gone(thread_id, &tool_call_id);
        })))
        .expect("the actor's inbox");
}

/// The sign-in itself: Start answers the page, the fake's authorize redirects to the
/// listener, and its callback keeps the grant — what a client driving it from Settings
/// runs.
async fn sign_in_now(client: &mut TestClient, name: &str) {
    let authorization_url = match client
        .ok(Request::McpSignIn(McpSignInRequest::Start {
            server: name.into(),
            client_secret: None,
        }))
        .await
    {
        Response::McpSignInStarted { authorization_url } => {
            Url::parse(&authorization_url).expect("an authorization URL")
        }
        response => panic!("expected McpSignInStarted, got {response:?}"),
    };
    let authorize = raw_get(&authorization_url)
        .await
        .expect("authorize answered");
    assert_eq!(authorize.status, 302, "authorize redirects");
    let callback = raw_get(
        &Url::parse(authorize.headers.get("location").expect("a Location"))
            .expect("the redirect is a URL"),
    )
    .await
    .expect("the listener answered");
    assert_eq!(callback.status, 200, "the callback completed: {callback:?}");
    wait_for_sign_in(client, name, McpSignInState::SignedIn).await;
}

/// A turn that runs until it's cancelled — the busy thread a wait's card holds its
/// call in.
async fn busy_turn(client: &mut TestClient, connection: ConnectionId) {
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("running"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| client.thread(connection).is_working())
        .await;
}

/// `name`'s cards as the client last saw the thread.
fn cards(client: &TestClient, connection: ConnectionId, name: &str) -> Vec<McpSignInCard> {
    client
        .thread(connection)
        .state
        .mcp_sign_in_cards
        .iter()
        .filter(|card| card.server == name)
        .cloned()
        .collect()
}

/// Whether the thread holds a sign-in card, asked of the server itself: a client's copy
/// changes only as it reads its connection.
async fn raised_a_card(server: &TestServer, thread_id: ThreadId) -> bool {
    server
        .handle
        .on_server(move |server| server.has_mcp_sign_in_card(thread_id))
        .await
}

/// `server` saved over the one it names — Configure's save path.
async fn resave(client: &mut TestClient, server: McpServer) {
    client
        .ok(Request::SaveMcpServer {
            replacing: Some(server.name.clone()),
            server,
        })
        .await;
}

/// An agent call waiting on `fake`'s sign-in in a running turn: the card under its
/// call holds it, and the thread waits on it as on a question. The sign-in finishing —
/// from Settings here — answers the call signed in and settles the card.
#[tokio::test(flavor = "multi_thread")]
async fn the_call_waits_on_the_card_and_the_sign_in_settles_it() {
    let server = start_server_with(false);
    let fake = FakeOAuth::start(Registration::Dcr)
        .await
        .expect("the fake OAuth server");
    let mut client = connect(&server).await;
    save(&mut client, remote("fake", &fake.mcp_url, &[])).await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::NeedsSignIn).await;

    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    busy_turn(&mut client, connection).await;

    let (answer, result) = wait_for_sign_in_call(&server, thread_id, "call-1", "fake");
    result.await.expect("answered").expect("the wait took");
    client
        .wait_until(|client| {
            cards(client, connection, "fake").len() == 1
                && client.thread(connection).is_awaiting_input()
        })
        .await;
    let card = &cards(&client, connection, "fake")[0];
    assert!(card.waiting && !card.signed_in, "{card:?}");
    assert_eq!(card.requested_by.as_deref(), Some("call-1"));
    assert_eq!(card.url, fake.mcp_url, "{card:?}");

    // The sign-in finishing answers the call signed in and settles the card; the
    // thread stops waiting on the user.
    sign_in_now(&mut client, "fake").await;
    let answer = answer.await.expect("the call's answer");
    assert_eq!(
        answer,
        json!({"added": "fake", "signedIn": true, "note": "fake is added and signed in"})
    );
    client
        .wait_until(|client| {
            cards(client, connection, "fake")[0].signed_in
                && !cards(client, connection, "fake")[0].waiting
                && !client.thread(connection).is_awaiting_input()
        })
        .await;
    client.ok(Request::Cancel(connection)).await;
}

/// Not Now answers the call unsigned-in and takes the card's attention — the card
/// stays, still offering the sign-in — and the sign-in landing later settles it and
/// sends the agent its one message.
#[tokio::test(flavor = "multi_thread")]
async fn not_now_leaves_the_card_and_the_late_sign_in_tells_the_agent() {
    let server = start_server_with(false);
    let fake = FakeOAuth::start(Registration::Dcr)
        .await
        .expect("the fake OAuth server");
    let mut client = connect(&server).await;
    save(&mut client, remote("fake", &fake.mcp_url, &[])).await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::NeedsSignIn).await;

    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    busy_turn(&mut client, connection).await;

    let (answer, result) = wait_for_sign_in_call(&server, thread_id, "call-1", "fake");
    result.await.expect("answered").expect("the wait took");
    client
        .wait_until(|client| !cards(client, connection, "fake").is_empty())
        .await;

    client
        .ok(Request::McpSignIn(McpSignInRequest::NotNow {
            thread_id,
            server: "fake".into(),
            tool_call_id: "call-1".into(),
        }))
        .await;
    let answer = answer.await.expect("the call's answer");
    assert_eq!(
        answer,
        json!({
            "added": "fake",
            "signedIn": false,
            "note": "The user hasn't signed in yet; agentZ will tell you when they do.",
        })
    );
    client
        .wait_until(|client| {
            cards(client, connection, "fake").len() == 1
                && !cards(client, connection, "fake")[0].waiting
                && !client.thread(connection).is_awaiting_input()
        })
        .await;

    // The turn's end, then the sign-in: the card settles and the agent is told once,
    // as a delegated task's result would tell it.
    client.ok(Request::Cancel(connection)).await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    sign_in_now(&mut client, "fake").await;
    client
        .wait_until(|client| {
            cards(client, connection, "fake")[0].signed_in
                && client
                    .thread(connection)
                    .entries()
                    .iter()
                    .any(|entry| {
                        matches!(entry, Entry::AgentMessage(text) if text.contains("sign-in to \"fake\""))
                    })
        })
        .await;
}

/// A wait's ten minutes end the call the same way Not Now does.
#[tokio::test(flavor = "multi_thread")]
async fn the_wait_times_out_as_not_now_does() {
    let server = start_server_with(false);
    let fake = FakeOAuth::start(Registration::Dcr)
        .await
        .expect("the fake OAuth server");
    let mut client = connect(&server).await;
    save(&mut client, remote("fake", &fake.mcp_url, &[])).await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::NeedsSignIn).await;

    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    busy_turn(&mut client, connection).await;

    let (answer, result) = wait_for_sign_in_call(&server, thread_id, "call-1", "fake");
    result.await.expect("answered").expect("the wait took");
    client
        .wait_until(|client| !cards(client, connection, "fake").is_empty())
        .await;

    expire_sign_in_wait(&server, thread_id, "call-1");
    let answer = answer.await.expect("the call's answer");
    assert_eq!(answer["signedIn"], json!(false), "{answer}");
    client
        .wait_until(|client| {
            !cards(client, connection, "fake")[0].waiting
                && !client.thread(connection).is_awaiting_input()
        })
        .await;
    client.ok(Request::Cancel(connection)).await;
}

/// A server already signed in takes no wait — the call answers at once, with no card.
#[tokio::test(flavor = "multi_thread")]
async fn a_signed_in_server_answers_without_a_card() {
    let server = start_server_with(false);
    let fake = FakeOAuth::start(Registration::Dcr)
        .await
        .expect("the fake OAuth server");
    let mut client = connect(&server).await;
    signed_in(&mut client, &fake, "fake").await;

    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;

    let (answer, result) = wait_for_sign_in_call(&server, thread_id, "call-1", "fake");
    result.await.expect("answered").expect("the wait took");
    let answer = answer.await.expect("the call's answer");
    assert_eq!(answer["signedIn"], json!(true), "{answer}");
    assert!(
        !raised_a_card(&server, thread_id).await,
        "no card for a sign-in that already was"
    );
}

/// A relayed call that finds the sign-in dead (a 401 whose renewal came back
/// `invalid_grant`) shows the card in the thread's turn — once per turn, holding
/// nothing — and the next turn's failure moves that card down to it, never a second.
#[tokio::test(flavor = "multi_thread")]
async fn a_mid_thread_401_shows_the_card_once_per_turn() {
    let server = start_server_with(true);
    let fake = FakeOAuth::start(Registration::Dcr)
        .await
        .expect("the fake OAuth server");
    let mut client = connect(&server).await;
    signed_in(&mut client, &fake, "fake").await;
    // The session gets its relay route; the thread id comes of the session's entry.
    let (_entry, thread_id) = session_server_entry(&mut client, &server, "fake").await;
    let connection = ConnectionId::Thread(thread_id);

    // The token dies and the renewal is refused: the call's 401 shows the card.
    fake.fail_mcp(2);
    fake.set_refresh_error(Some("invalid_grant"));
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("mcp-http fake echo {}"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::Expired).await;
    client
        .wait_until(|client| cards(client, connection, "fake").len() == 1)
        .await;
    let card = &cards(&client, connection, "fake")[0];
    assert_eq!(
        card.requested_by, None,
        "the notice holds no call: {card:?}"
    );
    assert!(!card.waiting && !card.signed_in, "{card:?}");
    assert!(card.turn_started_at.is_some(), "{card:?}");

    // A second failing call in the same turn adds no card; the next turn's moves it.
    let first_turn = card.turn_started_at;
    let first_entry = card.entry;
    fake.fail_mcp(2);
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("mcp-http fake echo {}"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    client
        .wait_until(|client| {
            cards(client, connection, "fake")
                .first()
                .is_some_and(|card| card.turn_started_at != first_turn)
        })
        .await;
    let cards = cards(&client, connection, "fake");
    assert_eq!(cards.len(), 1, "one card, moved: {cards:?}");
    assert!(cards[0].entry > first_entry, "{cards:?}");
}

/// Nothing a card carries is secret: its URL is the display one — query, fragment and
/// credentials a configured address held stay server-side.
#[tokio::test(flavor = "multi_thread")]
async fn the_card_carries_no_secret() {
    let server = start_server_with(false);
    let fake = FakeOAuth::start(Registration::Dcr)
        .await
        .expect("the fake OAuth server");
    let mut client = connect(&server).await;
    save(
        &mut client,
        remote("fake", &format!("{}?token=sekrit#frag", fake.mcp_url), &[]),
    )
    .await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::NeedsSignIn).await;

    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    busy_turn(&mut client, connection).await;

    let (_answer, result) = wait_for_sign_in_call(&server, thread_id, "call-1", "fake");
    result.await.expect("answered").expect("the wait took");
    client
        .wait_until(|client| !cards(client, connection, "fake").is_empty())
        .await;
    let serialized =
        serde_json::to_string(&cards(&client, connection, "fake")[0]).expect("the card serializes");
    assert_eq!(
        cards(&client, connection, "fake")[0].url,
        fake.mcp_url,
        "no query or fragment on the card: {serialized}"
    );
    assert!(!serialized.contains("sekrit"), "{serialized}");
    assert!(!serialized.contains("frag"), "{serialized}");
    client.ok(Request::Cancel(connection)).await;
}

/// Whether the actor still holds a sign-in message for the thread to send.
async fn sign_in_notice_pending(server: &TestServer, thread_id: ThreadId) -> bool {
    let (seen, pending) = oneshot::channel();
    server
        .handle
        .inputs
        .unbounded_send(Input::Run(Box::new(move |server| {
            if seen
                .send(server.mcp_sign_in_notice_pending(thread_id))
                .is_err()
            {
                panic!("the test dropped the answer");
            }
        })))
        .expect("the actor's inbox");
    pending.await.expect("the actor answered")
}

/// A save that changed nothing the sign-in sees — Configure's client-registration
/// save — keeps the card and the promise a declined wait was given: the sign-in still
/// sends the agent its message.
#[tokio::test(flavor = "multi_thread")]
async fn an_unchanged_save_keeps_the_card_and_the_late_sign_in_still_tells() {
    let server = start_server_with(false);
    let fake = FakeOAuth::start(Registration::Dcr)
        .await
        .expect("the fake OAuth server");
    let mut client = connect(&server).await;
    save(&mut client, remote("fake", &fake.mcp_url, &[])).await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::NeedsSignIn).await;

    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    busy_turn(&mut client, connection).await;

    let (answer, result) = wait_for_sign_in_call(&server, thread_id, "call-1", "fake");
    result.await.expect("answered").expect("the wait took");
    client
        .wait_until(|client| !cards(client, connection, "fake").is_empty())
        .await;

    client
        .ok(Request::McpSignIn(McpSignInRequest::NotNow {
            thread_id,
            server: "fake".into(),
            tool_call_id: "call-1".into(),
        }))
        .await;
    let answer = answer.await.expect("the call's answer");
    assert_eq!(answer["signedIn"], json!(false), "{answer}");

    // The same configuration saved again — a Configure save that only touched the
    // client registration — keeps the card and what it was promised.
    resave(&mut client, remote("fake", &fake.mcp_url, &[])).await;
    client
        .wait_until(|client| cards(client, connection, "fake").len() == 1)
        .await;

    client.ok(Request::Cancel(connection)).await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    sign_in_now(&mut client, "fake").await;
    client
        .wait_until(|client| {
            cards(client, connection, "fake")[0].signed_in
                && client
                    .thread(connection)
                    .entries()
                    .iter()
                    .any(|entry| {
                        matches!(entry, Entry::AgentMessage(text) if text.contains("sign-in to \"fake\""))
                    })
        })
        .await;
}

/// A save that changes the server's address — even only its query — ends the waits
/// and cards made on the old one, and the sign-in that lands after sends the released
/// call nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_address_releases_the_wait_and_sends_no_message() {
    let server = start_server_with(false);
    let fake = FakeOAuth::start(Registration::Dcr)
        .await
        .expect("the fake OAuth server");
    let mut client = connect(&server).await;
    save(&mut client, remote("fake", &fake.mcp_url, &[])).await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::NeedsSignIn).await;

    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    busy_turn(&mut client, connection).await;

    let (answer, result) = wait_for_sign_in_call(&server, thread_id, "call-1", "fake");
    result.await.expect("answered").expect("the wait took");
    client
        .wait_until(|client| !cards(client, connection, "fake").is_empty())
        .await;

    // Only the query changed — the wait and its card were made on the old address.
    resave(
        &mut client,
        remote("fake", &format!("{}?v=2", fake.mcp_url), &[]),
    )
    .await;
    let answer = answer.await.expect("the call's answer");
    assert_eq!(answer["signedIn"], json!(false), "{answer}");
    assert!(
        answer["note"]
            .as_str()
            .is_some_and(|note| note.contains("changed or was removed")),
        "{answer}"
    );
    client
        .wait_until(|client| {
            cards(client, connection, "fake").is_empty()
                && !client.thread(connection).is_awaiting_input()
        })
        .await;

    // The address saved back, the sign-in landing now still sends the released call
    // no message — the promise died with the card it was marked on.
    resave(&mut client, remote("fake", &fake.mcp_url, &[])).await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::NeedsSignIn).await;
    sign_in_now(&mut client, "fake").await;
    assert!(!sign_in_notice_pending(&server, thread_id).await);
    client.ok(Request::Cancel(connection)).await;
}

/// A configured `Authorization` header IS the server's answer to auth — it takes no
/// sign-in wait — and a save that adds one releases a wait that held.
#[tokio::test(flavor = "multi_thread")]
async fn a_static_authorization_takes_no_wait_and_releases_one_it_replaces() {
    let server = start_server_with(false);
    let fake = FakeOAuth::start(Registration::Dcr)
        .await
        .expect("the fake OAuth server");
    let mut client = connect(&server).await;
    save(
        &mut client,
        remote("fake", &fake.mcp_url, &[("Authorization", "Bearer static")]),
    )
    .await;

    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;

    let (_answer, result) = wait_for_sign_in_call(&server, thread_id, "call-1", "fake");
    let error = result
        .await
        .expect("answered")
        .expect_err("no wait on static auth");
    assert!(
        format!("{error:#}").contains("can't take a sign-in"),
        "{error:#}"
    );
    assert!(
        !raised_a_card(&server, thread_id).await,
        "no card for a server that signs nothing in"
    );

    // Removing the header makes the sign-in possible again; a wait takes — and the
    // save that puts a static header back releases it and takes its card.
    resave(&mut client, remote("fake", &fake.mcp_url, &[])).await;
    wait_for_sign_in(&mut client, "fake", McpSignInState::NeedsSignIn).await;
    let (answer, result) = wait_for_sign_in_call(&server, thread_id, "call-2", "fake");
    result.await.expect("answered").expect("the wait took");
    client
        .wait_until(|client| !cards(client, connection, "fake").is_empty())
        .await;
    resave(
        &mut client,
        remote("fake", &fake.mcp_url, &[("Authorization", "Bearer static")]),
    )
    .await;
    let answer = answer.await.expect("the call's answer");
    assert_eq!(answer["signedIn"], json!(false), "{answer}");
    client
        .wait_until(|client| {
            cards(client, connection, "fake").is_empty()
                && !client.thread(connection).is_awaiting_input()
        })
        .await;
    assert!(!sign_in_notice_pending(&server, thread_id).await);
}
