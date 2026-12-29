//! The catalog's app calls: what only the app can do goes to the latest app client as
//! `Event::AppCall` and its `Request::AppCallResult` answers the waiting call. A call for
//! another machine goes as `AppCall::Remote`, every change behind a card first.

use agentz_protocol::setup::{AppCall, MachineCall};
use agentz_protocol::thread::SetupKind;

use super::*;

/// The peers a same-device app sends, claiming the machines it reaches.
pub(super) fn peers(machines: Vec<PeerMachine>) -> Peers {
    Peers {
        this_machine: "mac".into(),
        is_remote: false,
        machines,
        checkouts: Vec::new(),
    }
}

/// A client that becomes the relaying app: it sends `SetPeers`, as the app does.
pub(super) async fn the_app(server: &TestServer, peers: Peers) -> TestClient {
    let mut app = server.connect().await;
    app.ok(Request::SetPeers(peers)).await;
    app
}

/// The next `Event::AppCall` the app gets — one an `ok` or `wait_until` already applied
/// counts (they read ahead), else the next message that is one.
pub(super) async fn next_app_call(app: &mut TestClient) -> (u64, AppCall) {
    tokio::time::timeout(TIMEOUT, async {
        loop {
            if let Some(index) = app
                .events
                .iter()
                .position(|event| matches!(event, Event::AppCall { .. }))
            {
                let Event::AppCall { call_id, call, .. } = app.events.remove(index) else {
                    unreachable!()
                };
                return (call_id, call);
            }
            match app.next_message().await {
                ServerMessage::Event(event) => app.apply(event),
                message => panic!("unexpected message: {message:?}"),
            }
        }
    })
    .await
    .expect("an app call")
}

/// The AppCallResult the app answers its call with.
pub(super) fn app_result(value: Value) -> ToolResult {
    ToolResult {
        value,
        is_error: false,
    }
}

/// Without an app, what only the app keeps can't be reached: the call says agentZ isn't
/// open, rather than pretending to change it.
#[tokio::test(flavor = "multi_thread")]
async fn app_calls_without_an_app_say_so() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;

    let failure = client
        .call_tool(
            ToolCaller::Thread(thread_id),
            "agentz_machine_list",
            json!({}),
        )
        .await;
    assert!(failure.is_error, "{}", failure.value);
    assert_eq!(failure.value["code"], json!("machine_unavailable"));
    assert!(
        failure.value["message"]
            .as_str()
            .unwrap_or_default()
            .contains("isn't open"),
        "{}",
        failure.value["message"]
    );
}

/// The latest app gets the call, its answer answers the caller, and an answer from a client
/// the call never went to is ignored.
#[tokio::test(flavor = "multi_thread")]
async fn the_relaying_app_answers_and_strangers_dont() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    // An earlier app and a client that never relays: neither may answer the call.
    let stale_app = the_app(&server, peers(Vec::new())).await;
    let mut app = the_app(&server, peers(Vec::new())).await;
    drop(stale_app);

    let id = call_started(
        &mut client,
        caller,
        "agentz_settings_get",
        json!({"key": "text_size"}),
    )
    .await;
    let (call_id, call) = next_app_call(&mut app).await;
    assert!(
        matches!(&call, AppCall::GetSetting { key } if key == "text_size"),
        "{call:?}"
    );

    // Another client's answer to the call is ignored.
    let mut stranger = server.connect_as(ClientKind::Mcp).await;
    stranger
        .ok(Request::AppCallResult {
            call_id,
            result: app_result(json!({"text_size": 99})),
        })
        .await;
    app.ok(Request::AppCallResult {
        call_id,
        result: app_result(json!({"text_size": 14})),
    })
    .await;
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);
    assert_eq!(result.value["text_size"], json!(14));
}

/// A call for another machine goes to the app as `AppCall::Remote` — and every change there
/// asks the user first, a `Runs` tier notwithstanding.
#[tokio::test(flavor = "multi_thread")]
async fn remote_calls_go_through_the_app_and_changes_ask() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let mut app = the_app(
        &server,
        peers(vec![PeerMachine {
            name: "devbox".into(),
            id: None,
            host: None,
            online: true,
        }]),
    )
    .await;

    // A remote read is relayed at once.
    let id = call_started(
        &mut client,
        caller.clone(),
        "agentz_skill_list",
        json!({"machine": "devbox"}),
    )
    .await;
    let (call_id, call) = tokio::select! {
        call = next_app_call(&mut app) => call,
        result = call_answered(&mut client, id) => {
            panic!("the call answered without the app: {}", result.value)
        }
    };
    assert!(
        matches!(&call, AppCall::Remote { machine, name, .. }
            if machine == "devbox" && name == "agentz_skill_list"),
        "{call:?}"
    );
    app.ok(Request::AppCallResult {
        call_id,
        result: app_result(json!({"skills": []})),
    })
    .await;
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);

    // A remote change — Runs here — raises a card naming the machine.
    let connection = ConnectionId::Thread(thread_id);
    app.subscribe_thread(connection).await;
    let id = call_started(
        &mut client,
        caller.clone(),
        "agentz_account_rename",
        json!({"agentId": "mock", "account": 1, "name": "Work", "machine": "devbox"}),
    )
    .await;
    let card_id = wait_for_card(&mut app, connection).await;
    let card = app
        .thread(connection)
        .state
        .setup_cards
        .iter()
        .find(|card| card.id == card_id)
        .expect("the card");
    let SetupKind::Confirm { title, lines, .. } = &card.kind else {
        panic!("a confirm card: {card:?}");
    };
    assert!(
        title.contains("devbox") && lines.iter().any(|line| line == "Name: Work"),
        "{title} {lines:?}"
    );
    app.ok(Request::AnswerSetupCard {
        thread_id,
        id: card_id,
        answer: SetupAnswer::Allow,
    })
    .await;
    let (call_id, call) = next_app_call(&mut app).await;
    assert!(
        matches!(&call, AppCall::Remote { machine, name, .. }
            if machine == "devbox" && name == "agentz_account_rename"),
        "{call:?}"
    );
    app.ok(Request::AppCallResult {
        call_id,
        result: app_result(json!({"renamed": "Work"})),
    })
    .await;
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);

    // What the app itself does has no other machine to run on, so nobody is asked first.
    for (name, arguments) in [
        (
            "agentz_settings_set",
            json!({"key": "text_size", "value": 20, "machine": "devbox"}),
        ),
        (
            "agentz_skill_delete",
            json!({"name": "a", "scope": "shared", "machine": "devbox"}),
        ),
    ] {
        assert_eq!(
            client.tool_failure(caller.clone(), name, arguments).await,
            "invalid_request"
        );
    }
    assert_eq!(app.thread(connection).state.setup_cards.len(), 1);
}

/// `Request::RunApprovedTool` is the app's relay of an approved call: only it may send one,
/// the call is checked as a direct call's, and it can never name a third machine.
#[tokio::test(flavor = "multi_thread")]
async fn approved_calls_relay_app_only_and_never_onward() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut app = the_app(
        &server,
        peers(vec![PeerMachine {
            name: "devbox".into(),
            id: None,
            host: None,
            online: true,
        }]),
    )
    .await;

    // A client that isn't the app relays nothing.
    let mut cli = server.connect_as(ClientKind::Cli).await;
    let error = cli
        .request(Request::RunApprovedTool {
            name: "agentz_skill_list".into(),
            arguments: json!({}),
        })
        .await
        .expect_err("a non-app relays nothing");
    assert!(error.message.contains("app"), "{}", error.message);

    // A relayed call naming a third machine is refused.
    let error = app
        .request(Request::RunApprovedTool {
            name: "agentz_skill_list".into(),
            arguments: json!({"machine": "laptop"}),
        })
        .await
        .expect_err("a relayed call goes no further");
    assert!(
        error.message.contains("another machine"),
        "{}",
        error.message
    );

    // A wrong argument fails as a direct call's does.
    let error = app
        .request(Request::RunApprovedTool {
            name: "agentz_skill_delete".into(),
            arguments: json!({}),
        })
        .await
        .expect_err("missing required arguments fail");
    assert!(error.message.contains("required"), "{}", error.message);

    // The relayed call itself runs and answers as a tool result.
    let response = app
        .ok(Request::RunApprovedTool {
            name: "agentz_skill_list".into(),
            arguments: json!({}),
        })
        .await;
    match response {
        Response::ToolResult(result) => {
            assert!(!result.is_error, "{}", result.value);
            assert_eq!(result.value["skills"], json!([]));
        }
        response => panic!("unexpected response: {response:?}"),
    }
}

/// `agentz_machine_list` goes to the app as `MachineCall::List`; its answer is the caller's.
#[tokio::test(flavor = "multi_thread")]
async fn machine_calls_reach_the_app() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let mut app = the_app(&server, peers(Vec::new())).await;

    let id = call_started(
        &mut client,
        ToolCaller::Thread(thread_id),
        "agentz_machine_list",
        json!({}),
    )
    .await;
    let (call_id, call) = next_app_call(&mut app).await;
    assert!(
        matches!(call, AppCall::Machine(MachineCall::List)),
        "{call:?}"
    );
    app.ok(Request::AppCallResult {
        call_id,
        result: app_result(json!({"machines": [{"name": "mac"}]})),
    })
    .await;
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);
    assert_eq!(result.value["machines"][0]["name"], json!("mac"));
}

/// An app that stops answering fails the call instead of leaving it hanging.
#[tokio::test(flavor = "multi_thread")]
async fn an_unanswered_app_call_times_out() {
    let Some(server) = catalog_server() else {
        return;
    };
    server
        .handle
        .on_server(|server| {
            server.set_app_call_times(Duration::from_millis(50), Duration::from_secs(60));
        })
        .await;
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let mut app = the_app(&server, peers(Vec::new())).await;

    let id = call_started(
        &mut client,
        ToolCaller::Thread(thread_id),
        "agentz_machine_list",
        json!({}),
    )
    .await;
    let (_call_id, _call) = next_app_call(&mut app).await;
    // The app never answers; the wait's own deadline ends it.
    let result = call_answered(&mut client, id).await;
    assert!(result.is_error, "{}", result.value);
    assert_eq!(result.value["code"], json!("machine_unavailable"));
}
