//! What Claude Code blocks by itself: the notice that says so, and whether Claude stopped there.

use serde_json::{Value, json};

use super::*;

/// The tool call `id` as Claude Agent reports it, before it runs.
fn call(id: &str, tool: &str) -> Value {
    json!({"toolCallId": id, "title": id, "status": "pending",
           "_meta": {"claudeCode": {"toolName": tool}}})
}

fn ended(id: &str, status: &str) -> Value {
    json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": status})
}

/// Claude Agent's report of a call Claude Code blocked (`AcpToolCallRenderer.permissionDenied`).
fn blocked(id: &str, reason: &str) -> Value {
    json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "failed",
           "content": [{"type": "content", "content": {
               "type": "text", "text": format!("Permission denied: {reason}")}}],
           "_meta": {"claudeCode": {"toolName": "Bash", "toolResponse": {
               "decisionReasonType": "classifier", "decisionReason": reason,
               "message": "Permission for this action was denied."}}}})
}

/// A turn in which the agent reports `calls`.
async fn turn(thread: &mut TestThread, calls: Value) {
    thread.update(|thread| thread.send(format!("tool-call {calls}")));
    thread.wait_until(|thread| !thread.is_working()).await;
}

fn notices(thread: &TestThread) -> Vec<(acp::NoticeSeverity, String, Option<String>)> {
    thread
        .thread
        .notices()
        .iter()
        .map(|notice| {
            (
                notice.severity.clone(),
                notice.title.clone(),
                notice.description.clone(),
            )
        })
        .collect()
}

async fn ready_thread() -> Option<TestThread> {
    let mut thread = start_asking(mock_agent(&[])?, None, false);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    Some(thread)
}

/// A turn that ends on a blocked call says what was blocked and why, and needs the user until
/// they send something. A call sent along with it, or one that only looks up tools, isn't a way
/// past it, and one that worked after it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_that_ends_on_a_blocked_action_needs_the_user() {
    let Some(mut thread) = ready_thread().await else {
        return;
    };
    let reason = "Deploys to production";
    let title = "Claude Code blocked Bash".to_string();
    turn(
        &mut thread,
        json!([
            call("deploy", "Bash"),
            call("read", "Read"),
            blocked("deploy", reason),
            ended("read", "completed"),
            call("tools", "ToolSearch"),
            ended("tools", "completed"),
            call("again", "Bash"),
            blocked("again", reason),
        ]),
    )
    .await;
    assert!(thread.thread.stopped_at_blocked_action());
    assert_eq!(
        notices(&thread),
        [(
            acp::NoticeSeverity::Warning,
            title.clone(),
            Some(reason.to_string())
        )],
        "one notice for the same block twice"
    );
    assert_eq!(
        thread.thread.blocked_action_words().as_deref(),
        Some("Claude Code blocked Bash: Deploys to production")
    );

    turn(
        &mut thread,
        json!([
            call("install", "Bash"),
            blocked("install", "Runs a downloaded script"),
            call("write", "Write"),
            ended("write", "completed"),
        ]),
    )
    .await;
    assert!(!thread.thread.stopped_at_blocked_action());
    // The turn before's is gone, and this one's stays quiet.
    assert_eq!(
        notices(&thread),
        [(
            acp::NoticeSeverity::Info,
            title,
            Some("Runs a downloaded script".to_string())
        )]
    );

    // A command that ran and failed for the same words wasn't blocked.
    turn(
        &mut thread,
        json!([{
            "toolCallId": "ls", "title": "ls /root", "kind": "execute", "status": "pending"
        }, {
            "sessionUpdate": "tool_call_update", "toolCallId": "ls", "status": "failed",
            "content": [{"type": "content", "content": {
                "type": "text", "text": "Permission denied: /root"}}]
        }]),
    )
    .await;
    assert!(thread.thread.notices().is_empty());
    assert!(!thread.thread.stopped_at_blocked_action());
}

/// What Claude Code blocks in a subagent is said in its parent's thread, which goes on from it.
#[tokio::test(flavor = "multi_thread")]
async fn a_subagents_blocked_action_is_said_and_asks_for_nothing() {
    let Some(mut thread) = ready_thread().await else {
        return;
    };
    let session = "child".to_string();
    let generation = thread.thread.generation;
    thread.update(|thread| {
        thread.add_subagent_card(
            &Subagent {
                session: session.clone(),
                parent_session: None,
                name: "Run the installer".into(),
                task: None,
                stoppable: false,
            },
            projects::ThreadId(7),
        );
        thread.subagent_sessions.insert(session.clone(), true);
        let notification = serde_json::from_value(
            json!({"sessionId": session, "update": blocked("install", "Runs a script")}),
        )
        .expect("an update");
        thread.handle(ThreadMessage {
            generation,
            kind: MessageKind::Incoming(Incoming::Notification(notification)),
        });
    });
    turn(&mut thread, json!([])).await;
    assert!(!thread.thread.stopped_at_blocked_action());
    // The user's message above was sent after it; another agent's isn't the user's.
    assert!(thread.thread.notices().is_empty());

    thread.update(|thread| {
        let notification = serde_json::from_value(
            json!({"sessionId": session, "update": blocked("install", "No")}),
        )
        .expect("an update");
        thread.handle(ThreadMessage {
            generation,
            kind: MessageKind::Incoming(Incoming::Notification(notification)),
        });
        thread.send_from(
            "tool-call []".into(),
            projects::ThreadCreator::Thread(projects::ThreadId(1)),
        );
    });
    thread.wait_until(|thread| !thread.is_working()).await;
    assert!(!thread.thread.stopped_at_blocked_action());
    assert_eq!(
        notices(&thread),
        [(
            acp::NoticeSeverity::Info,
            "Claude Code blocked Bash in subagent “Run the installer”".to_string(),
            Some("No".to_string())
        )]
    );
}
