//! What agentZ allows without asking in a mode that approves everything, and what stays the
//! user's to answer there.

use serde_json::json;

use super::*;

/// A thread in `mode`, which its agent may still ask in, allowed what it asks there.
async fn approving_in(mode: &str) -> Option<TestThread> {
    let mut command = mock_agent(&[])?;
    command
        .env
        .insert(REMOVAL_CHECK_VARIABLE.into(), "setting".into());
    approving_with(command, mode).await
}

async fn approving_with(command: AgentCommand, mode: &str) -> Option<TestThread> {
    let mut thread = start_asking(command, None, false);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.set_approves_in_bypass(true));
    choose_mode(&mut thread, mode);
    taken(&mut thread, mode).await;
    Some(thread)
}

fn choose_mode(thread: &mut TestThread, mode: &str) {
    thread.update(|thread| {
        thread.set_config_option(
            acp::SessionConfigId::new("mode"),
            acp::SessionConfigOptionValue::value_id(mode.to_string()),
        )
    });
}

/// Waits until the agent says it's in `mode`.
async fn taken(thread: &mut TestThread, mode: &str) {
    thread
        .wait_until(|thread| thread.confirmed_mode.as_deref() == Some(mode))
        .await;
}

/// A request to approve `tool_call`, with every kind of answer Claude Agent offers.
fn asks(tool_call: serde_json::Value) -> acp::RequestPermissionRequest {
    asks_with(
        tool_call,
        json!([
            {"optionId": "always", "name": "Always", "kind": "allow_always"},
            {"optionId": "once", "name": "Yes", "kind": "allow_once"},
            {"optionId": "no", "name": "No", "kind": "reject_once"},
        ]),
    )
}

fn asks_with(
    tool_call: serde_json::Value,
    options: serde_json::Value,
) -> acp::RequestPermissionRequest {
    serde_json::from_value(json!({"sessionId": "s", "toolCall": tool_call, "options": options}))
        .expect("a permission request")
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
        choose_mode(&mut thread, mode);
        taken(&mut thread, mode).await;
        thread.update(|thread| {
            thread.set_approves_in_bypass(approves);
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
    let command = asks(json!({"toolCallId": "c", "kind": "execute"}));
    let named =
        |name: &str| json!({"toolCallId": "c", "_meta": {"claudeCode": {"toolName": name}}});
    for request in [&command, &asks(named("mcp__github__merge"))] {
        let allowed = thread.thread.approval_without_asking(request);
        assert_eq!(allowed, Some(acp::PermissionOptionId::new("once")));
    }

    let answers = json!([
        {"optionId": "postgres", "name": "Postgres", "kind": "allow_once"},
        {"optionId": "sqlite", "name": "SQLite", "kind": "allow_once"},
    ]);
    for request in [
        asks(json!({"toolCallId": "c", "kind": "switch_mode"})),
        asks(named("ExitPlanMode")),
        asks(named("AskUserQuestion")),
        // An MCP server's, as Codex's adapter asks it, which could be refused.
        asks(json!({"toolCallId": "c", "kind": "other", "title": "Question from MCP server"})),
        asks_with(json!({"toolCallId": "c", "kind": "fetch"}), answers),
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
    let plan = asks(json!({"toolCallId": "plan"}));
    assert_eq!(thread.thread.approval_without_asking(&plan), None);

    // Its highest autonomy, which still asks before some commands, isn't such a mode.
    for (mode, approves) in [("auto-high", false), ("bypass", true)] {
        choose_mode(&mut thread, mode);
        taken(&mut thread, mode).await;
        let allowed = thread.thread.approval_without_asking(&command);
        assert_eq!(allowed.is_some(), approves, "{mode}");
    }
}

/// The mode holds once the agent has taken it, and no longer than the user or the agent has it:
/// a request on its way as it changes is asked.
#[tokio::test(flavor = "multi_thread")]
async fn allows_only_in_a_mode_the_user_and_the_agent_are_in() {
    let Some(mut thread) = approving_in("default").await else {
        return;
    };
    let command = asks(json!({"toolCallId": "c", "kind": "execute"}));
    let allows = |thread: &TestThread| thread.thread.approval_without_asking(&command).is_some();
    choose_mode(&mut thread, "agent-full-access");
    assert!(!allows(&thread), "the agent hasn't taken it yet");
    taken(&mut thread, "agent-full-access").await;
    assert!(allows(&thread));
    choose_mode(&mut thread, "default");
    assert!(!allows(&thread), "the user left it");

    // The agent leaves it by itself, as Claude does to plan, and reports the mode first and its
    // settings after.
    choose_mode(&mut thread, "agent-full-access");
    taken(&mut thread, "agent-full-access").await;
    let generation = thread.thread.generation;
    thread.update(|thread| {
        let notification = serde_json::from_value(json!({"sessionId": "s", "update": {
            "sessionUpdate": "current_mode_update", "currentModeId": "plan"}}))
        .expect("an update");
        thread.handle(ThreadMessage {
            generation,
            kind: MessageKind::Incoming(Incoming::Notification(notification)),
        });
    });
    assert!(!allows(&thread), "the agent left it");

    // Changed as a mode, which Codex doesn't report in its settings.
    choose_mode(&mut thread, "agent-full-access");
    taken(&mut thread, "agent-full-access").await;
    thread.update(|thread| {
        thread.view.state.modes = Some(acp::SessionModeState::new(
            "agent-full-access",
            vec![acp::SessionMode::new("plan", "Plan")],
        ));
        thread.set_mode(acp::SessionModeId::new("plan"));
    });
    assert!(
        !allows(&thread),
        "the user left it for another of its modes"
    );
}

/// Where nothing refuses the deletes Claude Code finds dangerous, Claude's commands, which can
/// be those, stay the user's.
#[tokio::test(flavor = "multi_thread")]
async fn leaves_claudes_commands_to_the_user_without_the_removal_check() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let Some(mut thread) = approving_with(command, "bypassPermissions").await else {
        return;
    };
    for (kind, approves) in [("execute", false), ("edit", true)] {
        let request = asks(json!({"toolCallId": "c", "kind": kind}));
        let allowed = thread.thread.approval_without_asking(&request);
        assert_eq!(allowed.is_some(), approves, "{kind}");
    }
    // Codex has no such check.
    choose_mode(&mut thread, "agent-full-access");
    taken(&mut thread, "agent-full-access").await;
    let request = asks(json!({"toolCallId": "c", "kind": "execute"}));
    assert!(thread.thread.approval_without_asking(&request).is_some());
}
