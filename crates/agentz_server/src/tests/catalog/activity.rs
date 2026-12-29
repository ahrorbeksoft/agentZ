//! The activity log: every change a catalog tool makes lands in `activity.jsonl` with an id
//! and where in Settings it shows, and the list reaches it.

use agentz_protocol::setup::{Activity, SettingsPlace};

use super::*;

/// The activities the app last listed, or would list now.
async fn activities(client: &mut TestClient) -> Vec<Activity> {
    match client.ok(Request::Activity { since: None }).await {
        Response::Activity(entries) => entries,
        response => panic!("unexpected response: {response:?}"),
    }
}

/// A change lands in the log with its id and where in Settings it shows, which its result
/// names too; the list request and `agentz_activity_list` both reach it, and the log is on
/// disk.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_logs_where_it_shows() {
    let Some(server) = catalog_server() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let caller = tool_token(&server, thread_id).await;
    let mut app = server.connect().await;
    app.ok(Request::SubscribeSession).await;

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
    assert_eq!(created.value["setting"], json!("Settings › Skills"));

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
    assert_eq!(entries[0].place, Some(SettingsPlace::Skills));
    assert_eq!(entries[0].thread_id, Some(thread_id));
    let listed = client
        .call_tool(caller.clone(), "agentz_activity_list", json!({}))
        .await;
    assert_eq!(listed.value["activity"][0]["id"], json!(activity_id));

    // An account's change links to its agent's page.
    let renamed = client
        .call_tool(
            caller.clone(),
            "agentz_account_rename",
            json!({"agentId": "mock", "account": 1, "name": "Work"}),
        )
        .await;
    assert!(!renamed.is_error, "{}", renamed.value);
    assert_eq!(renamed.value["setting"], json!("Settings › Agents › Mock"));
    let entries = activities(&mut app).await;
    assert_eq!(entries[1].summary, "Rename Mock's account 1 to \"Work\"");
    assert_eq!(
        entries[1].place,
        Some(SettingsPlace::Agent(AgentId::new("mock")))
    );

    // An agent reads it a page at a time, newest first: the log holds 2,000 changes.
    let page = async |client: &mut TestClient, cursor: Value| {
        let arguments = json!({"limit": 1, "cursor": cursor});
        let page = client
            .call_tool(caller.clone(), "agentz_activity_list", arguments)
            .await;
        let id = page.value["activity"][0]["id"].clone();
        (
            id,
            page.value["nextCursor"].clone(),
            page.value["total"].clone(),
        )
    };
    let (newest, next, total) = page(&mut client, json!(0)).await;
    assert_eq!((newest, total), (json!(entries[1].id), json!(2)));
    let (oldest, next, _) = page(&mut client, next).await;
    assert_eq!((oldest, next), (json!(activity_id), Value::Null));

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
