//! The activity log: every change a catalog tool makes lands in `activity.jsonl` with an id
//! and its inverse, the list and `agentz_activity_undo` reach it, the user's own
//! `Request::UndoActivity` does too, and a change is taken back only once.

use agentz_protocol::setup::Activity;
use agentz_protocol::thread::SetupAnswer;

use super::*;

/// The activities the app last listed, or would list now.
async fn activities(client: &mut TestClient) -> Vec<Activity> {
    match client.ok(Request::Activity { since: None }).await {
        Response::Activity(entries) => entries,
        response => panic!("unexpected response: {response:?}"),
    }
}

/// A change lands in the log with `activityId` and `canUndo`; `agentz_activity_undo` runs
/// its inverse — a removal, which asks again — and the undone change can't be undone twice.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_logs_and_undoes_once() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let mut app = server.connect().await;
    app.ok(Request::SubscribeSession).await;
    let connection = ConnectionId::Thread(thread_id);
    app.subscribe_thread(connection).await;

    let created = client
        .call_tool(
            caller.clone(),
            "agentz_skill_create",
            json!({"name": "the-skill", "description": "d", "body": "b"}),
        )
        .await;
    assert!(!created.is_error, "{}", created.value);
    let activity_id = created.value["activityId"]
        .as_u64()
        .expect("the change logged an activity");
    assert_eq!(created.value["canUndo"], json!(true));

    // The app's event says the log changed; the request and the tool both list the change.
    app.wait_until(|client| {
        client
            .events
            .iter()
            .any(|event| matches!(event, Event::ActivityChanged))
    })
    .await;
    let entries = activities(&mut app).await;
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0].id, activity_id);
    assert_eq!(entries[0].tool, "agentz_skill_create");
    assert!(entries[0].can_undo);
    assert_eq!(entries[0].thread_id, thread_id);
    let listed = client
        .call_tool(caller.clone(), "agentz_activity_list", json!({}))
        .await;
    assert_eq!(listed.value["activity"][0]["id"], json!(activity_id));

    // The undo's inverse is the skill's removal, which asks again — an undo never bypasses
    // an approval.
    let id = call_started(
        &mut client,
        caller.clone(),
        "agentz_activity_undo",
        json!({"activityId": activity_id}),
    )
    .await;
    let card_id = wait_for_card(&mut app, connection).await;
    app.ok(Request::AnswerSetupCard {
        thread_id,
        id: card_id,
        answer: SetupAnswer::Allow,
    })
    .await;
    let result = call_answered(&mut client, id).await;
    assert!(!result.is_error, "{}", result.value);
    assert_eq!(result.value["undid"], json!(activity_id));
    let skills = client
        .call_tool(caller.clone(), "agentz_skill_list", json!({}))
        .await;
    assert_eq!(skills.value["skills"], json!([]));

    // The undo is its own log entry, and the first change can't be taken back again.
    let entries = activities(&mut app).await;
    assert_eq!(entries.len(), 2, "{entries:?}");
    assert!(!entries[0].can_undo, "undone already");
    let failure = client
        .call_tool(
            caller.clone(),
            "agentz_activity_undo",
            json!({"activityId": activity_id}),
        )
        .await;
    assert!(failure.is_error);

    // The log is on disk — `activity.jsonl`, newest last. Its write is queued, so poll.
    let log = server.data_dir.path().join("activity.jsonl");
    let mut lines = String::new();
    for _ in 0..100 {
        if log.is_file() {
            lines = std::fs::read_to_string(&log).expect("read the log");
            if lines.lines().count() >= 2 {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(lines.lines().count() >= 2, "{lines}");
}

/// The user's own `Request::UndoActivity` — the app's button — runs the inverse at once
/// when it asks for nothing; a client that isn't the app undoes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_users_undo_runs_and_only_the_apps() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let mut app = server.connect().await;

    // A change whose inverse needs nothing — the account's rename.
    let renamed = client
        .call_tool(
            caller.clone(),
            "agentz_account_rename",
            json!({"agentId": "mock", "account": 1, "name": "Work"}),
        )
        .await;
    assert!(!renamed.is_error, "{}", renamed.value);
    assert_eq!(renamed.value["canUndo"], json!(true));
    let activity_id = renamed.value["activityId"]
        .as_u64()
        .expect("the change logged an activity");

    // Not the app: nothing is undone.
    let mut cli = server.connect_as(ClientKind::Cli).await;
    cli.request(Request::UndoActivity(activity_id))
        .await
        .expect_err("only the app undoes activities");

    app.ok(Request::UndoActivity(activity_id)).await;
    let entries = activities(&mut app).await;
    assert!(
        entries
            .iter()
            .any(|entry| entry.id == activity_id && !entry.can_undo),
        "{entries:?}"
    );
}

/// Reads never log: the count of changes doesn't move.
#[tokio::test(flavor = "multi_thread")]
async fn reads_leave_no_trace() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;

    client
        .call_tool(caller.clone(), "agentz_skill_list", json!({}))
        .await;
    client
        .call_tool(caller.clone(), "agentz_activity_list", json!({}))
        .await;
    client
        .call_tool(
            caller.clone(),
            "agentz_tool_search",
            json!({"query": "skill"}),
        )
        .await;
    let mut app = server.connect().await;
    let entries = activities(&mut app).await;
    assert!(entries.is_empty(), "{entries:?}");
}
