//! What agentZ allows without asking in a mode that approves everything, and what stays the
//! user's to answer there.

use serde_json::json;

use super::*;

/// A thread in `mode`, which its agent may still ask in, allowed what it asks there.
async fn approving_in(mode: &str) -> Option<TestThread> {
    let mut thread = start_asking(mock_agent(&[])?, None, false);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| {
        thread.set_approves_in_bypass(true);
        thread.set_config_option(
            acp::SessionConfigId::new("mode"),
            acp::SessionConfigOptionValue::value_id(mode.to_string()),
        );
    });
    Some(thread)
}

/// Sends a prompt and waits for its turn to end, with no card shown on the way.
async fn finish_without_asking(thread: &mut TestThread, prompt: &str) {
    thread.update(|thread| thread.send(prompt.into()));
    thread
        .wait_until(|thread| {
            assert!(
                thread.state.permission_requests.is_empty(),
                "a card for a request allowed by itself"
            );
            !thread.is_working()
        })
        .await;
}

/// What the agent still asks in Bypass permissions is allowed once, with no card and no answer
/// on its call, a subagent's request too; in another mode, or with the setting off, the user is
/// asked.
#[tokio::test(flavor = "multi_thread")]
async fn allows_what_is_still_asked_in_bypass() {
    let Some(mut thread) = approving_in("bypassPermissions").await else {
        return;
    };
    finish_without_asking(&mut thread, "run-tests").await;
    assert!(
        last_agent_message(&thread.thread).is_some_and(|reply| reply.ends_with("Ran: allow-once"))
    );
    let command = thread
        .thread
        .entries()
        .iter()
        .find_map(|entry| match entry {
            Entry::ToolCall(tool_call) if tool_call.title == "npm test" => Some(tool_call),
            _ => None,
        });
    let command = command.expect("the call shows in the conversation");
    assert_eq!(command.status, acp::ToolCallStatus::Completed);
    assert!(command.answer.is_none(), "the user didn't answer");
    finish_without_asking(&mut thread, "subagents 0 permission").await;

    // It holds only in that mode, and while the setting is on.
    for (mode, approves) in [("default", true), ("bypassPermissions", false)] {
        thread.update(|thread| {
            thread.set_approves_in_bypass(approves);
            thread.set_config_option(
                acp::SessionConfigId::new("mode"),
                acp::SessionConfigOptionValue::value_id(mode),
            );
            thread.send("run-tests".into());
        });
        thread
            .wait_until(|thread| !thread.state.permission_requests.is_empty())
            .await;
        thread.update(|thread| thread.cancel());
        thread.wait_until(|thread| !thread.is_working()).await;
    }
}

/// Only an approval is allowed: a plan, another change of mode, a question and a choice with no
/// way to refuse it go to the user, and only where the mode is one that approves everything.
#[tokio::test(flavor = "multi_thread")]
async fn leaves_questions_and_plans_to_the_user() {
    let Some(mut thread) = approving_in("agent-full-access").await else {
        return;
    };
    let options = json!([
        {"optionId": "always", "name": "Always", "kind": "allow_always"},
        {"optionId": "once", "name": "Yes", "kind": "allow_once"},
        {"optionId": "no", "name": "No", "kind": "reject_once"},
    ]);
    let request = |tool_call: serde_json::Value, options: &serde_json::Value| {
        serde_json::from_value::<acp::RequestPermissionRequest>(json!({
            "sessionId": "s", "toolCall": tool_call, "options": options}))
        .expect("a permission request")
    };
    let command = request(json!({"toolCallId": "c", "kind": "execute"}), &options);
    let allowed = thread.thread.approval_without_asking(&command);
    assert_eq!(allowed, Some(acp::PermissionOptionId::new("once")));

    let named =
        |name: &str| json!({"toolCallId": "c", "_meta": {"claudeCode": {"toolName": name}}});
    let answers = json!([
        {"optionId": "postgres", "name": "Postgres", "kind": "allow_once"},
        {"optionId": "sqlite", "name": "SQLite", "kind": "allow_once"},
    ]);
    for request in [
        request(json!({"toolCallId": "c", "kind": "switch_mode"}), &options),
        request(named("ExitPlanMode"), &options),
        request(named("AskUserQuestion"), &options),
        request(json!({"toolCallId": "c", "kind": "other"}), &answers),
    ] {
        let allowed = thread.thread.approval_without_asking(&request);
        assert_eq!(allowed, None, "{request:?}");
    }

    // The kind can have come with the call, and not again with the request.
    thread.update(|thread| {
        thread.upsert_tool_call(
            acp::ToolCall::new("plan", "Approve Plan").kind(acp::ToolKind::SwitchMode),
        )
    });
    let plan = request(json!({"toolCallId": "plan"}), &options);
    assert_eq!(thread.thread.approval_without_asking(&plan), None);

    // Its highest autonomy, which still asks before some commands, isn't such a mode.
    for (mode, approves) in [("auto-high", false), ("bypass", true)] {
        thread.update(|thread| {
            thread.set_config_option(
                acp::SessionConfigId::new("mode"),
                acp::SessionConfigOptionValue::value_id(mode),
            )
        });
        let allowed = thread.thread.approval_without_asking(&command);
        assert_eq!(allowed.is_some(), approves, "{mode}");
    }
}
