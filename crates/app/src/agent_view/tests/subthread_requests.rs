//! Tests of what subthreads need from the user, asked and answered at the end of their
//! parent's conversation: permissions, plans, questions and changes to agentZ to allow
//! (`secret_requests` has the secrets).

use agentz_protocol::ConnectionId;
use agentz_protocol::thread::{Elicitation, PermissionRequest, SetupAnswer, SetupCard, SetupKind};

use super::*;

const SUBTHREAD: ConnectionId = ConnectionId::Thread(ThreadId(10));

/// Thread 2, whose conversation went on long after it started subthread 10, and 10's thread,
/// which waits for a permission (`blocked`) or an answer.
fn open_asking<'a>(
    blocked: bool,
    cx: &'a mut TestAppContext,
) -> (
    Entity<AgentView>,
    Entity<AgentThread>,
    &'a mut VisualTestContext,
) {
    let mut snapshot = subthreads_snapshot(&[10]);
    if blocked {
        snapshot.blocked_threads = vec![ThreadId(10)];
    } else {
        snapshot.awaiting_input_threads = vec![ThreadId(10)];
    }
    let (view, cx) = open_in(snapshot, 2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    let entries = [
        Entry::UserMessage("Delegate it".into()),
        mcp_call(
            "agentz___delegate_task",
            r#"{"task": "Look into it"}"#,
            r#"{"taskId": 10, "childThreadId": 10}"#,
        ),
    ]
    .into_iter()
    .chain((0..60).map(|step| Entry::AgentMessage(format!("Step {step}"))))
    .collect();
    thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
    let subthread = cx.update(|_, cx| AgentThread::shared(&client, ThreadId(10), cx));
    cx.run_until_parked();
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    (view, subthread, cx)
}

/// `call` as the subthread's step that waits for a permission.
fn ask_permission(
    subthread: &Entity<AgentThread>,
    mut call: Entry,
    title: &str,
    cx: &mut VisualTestContext,
) {
    let Entry::ToolCall(tool_call) = &mut call else {
        panic!("a tool call");
    };
    tool_call.status = acp::ToolCallStatus::Pending;
    let request = PermissionRequest {
        tool_call_id: tool_call.id.clone(),
        title: title.into(),
        options: run_tests_options(),
        subagent_card: None,
    };
    subthread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Look into it".into()), call], cx);
        thread.set_permission_requests_for_test(vec![request], cx);
    });
    cx.run_until_parked();
}

fn allow_once(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-y"
    } else {
        "shift-alt-a"
    });
    cx.run_until_parked();
}

/// `selector` shows inside the conversation, where the user is: at its end.
fn assert_in_view(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    let conversation = cx
        .debug_bounds("agent-conversation")
        .expect("the conversation");
    assert!(
        bounds.top() >= conversation.top() && bounds.bottom() <= conversation.bottom(),
        "{selector} is at {bounds:?}, out of {conversation:?}"
    );
}

/// A subthread's permission is a card at the end of its parent's conversation, however far up
/// the line of the subthread is: what it's for with the edit to look at, answered there over
/// the subthread's own thread. Its header opens the subthread.
#[gpui::test]
fn a_subthreads_permission_is_answered_at_the_end(cx: &mut TestAppContext) {
    let (view, subthread, cx) = open_asking(true, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    ask_permission(
        &subthread,
        work("edit-1", acp::ToolKind::Edit, Some("/tmp/demo/.env")),
        "Edit .env",
        cx,
    );
    assert!(
        cx.debug_bounds("subthread-batch-row-10").is_none(),
        "the subthread's line is far above"
    );
    for selector in [
        "subthread-permission-0",
        "subthread-permission-line-0",
        "subthread-permission-details-0",
    ] {
        assert_in_view(selector, cx);
    }
    assert!(cx.debug_bounds("waiting-pill").is_none());

    let opened = opened_in_panel(&view, cx);
    click("subthread-permission-header-0", cx);
    assert_eq!(*opened.borrow(), vec![ThreadId(10)]);

    allow_once(cx);
    let answers: Vec<Request> = sent(&client, cx)
        .into_iter()
        .filter(|request| matches!(request, Request::RespondToPermission { .. }))
        .collect();
    assert_eq!(
        answers,
        vec![Request::RespondToPermission {
            connection: SUBTHREAD,
            tool_call_id: acp::ToolCallId::new("edit-1"),
            option_id: acp::PermissionOptionId::new("allow-once"),
        }]
    );
}

/// A command of several lines is read whole in the card, and one of a line in its header.
#[gpui::test]
fn a_long_command_is_read_whole_before_its_answered(cx: &mut TestAppContext) {
    let (_, subthread, cx) = open_asking(true, cx);
    let command = |command: &str| {
        let mut entry = work("run-1", acp::ToolKind::Execute, None);
        if let Entry::ToolCall(tool_call) = &mut entry {
            tool_call.title = command.into();
            tool_call.raw_input = Some(format!(
                "```json\n{}\n```",
                serde_json::json!({"command": command})
            ));
        }
        entry
    };
    ask_permission(&subthread, command("npm test"), "npm test", cx);
    assert!(cx.debug_bounds("subthread-permission-0").is_some());
    assert!(cx.debug_bounds("subthread-permission-details-0").is_none());
    let long = "npm ci\nnpm test\nrm -rf node_modules";
    ask_permission(&subthread, command(long), "npm ci", cx);
    assert_in_view("subthread-permission-details-0", cx);
}

/// A plan a subthread asks to approve is read in the card over its choices, and on a phone in
/// the dock.
#[gpui::test]
fn a_subthreads_plan_is_read_and_approved_in_its_parent(cx: &mut TestAppContext) {
    let (_, subthread, cx) = open_asking(true, cx);
    let mut plan = work("plan-1", acp::ToolKind::SwitchMode, None);
    if let Entry::ToolCall(tool_call) = &mut plan {
        tool_call.title = "Ready to code?".into();
        tool_call.text = vec!["## Port the icon picker\n\n1. Copy it.\n2. Wire it.".into()];
    }
    ask_permission(&subthread, plan, "Ready to code?", cx);
    assert_in_view("subthread-permission-details-0", cx);
    let plan = cx
        .debug_bounds("subthread-permission-details-0")
        .expect("the plan");
    assert!(plan.size.height > px(60.), "its text is drawn: {plan:?}");

    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(390.), px(660.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("phone-approval-plan").is_some());
}

/// An edit's diff is in the phone's dock too: it isn't in the conversation under it.
#[gpui::test]
fn a_subthreads_edit_is_read_on_a_phone(cx: &mut TestAppContext) {
    let (_, subthread, cx) = open_asking(true, cx);
    let edit = work("edit-1", acp::ToolKind::Edit, Some("/tmp/demo/.env"));
    ask_permission(&subthread, edit, "Edit .env", cx);
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(390.), px(660.)));
    cx.run_until_parked();
    let dock = cx.debug_bounds("phone-dock").expect("the dock");
    let diff = cx.debug_bounds("phone-approval-diff").expect("the diff");
    let buttons = cx
        .debug_bounds("phone-approval-buttons")
        .expect("the choices");
    assert!(diff.size.height > px(20.), "{diff:?}");
    assert!(diff.bottom() <= buttons.top() && buttons.bottom() <= dock.bottom());
}

/// A subthread's question shows in its parent with no line of the subthread there (it was
/// started by another subthread, say), and is answered to the subthread, on a phone in the dock.
#[gpui::test]
fn a_subthreads_question_is_answered_in_its_parent(cx: &mut TestAppContext) {
    let (view, subthread, cx) = open_asking(false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Delegate it".into())], cx)
    });
    let request = serde_json::from_value(serde_json::json!({
        "mode": "form",
        "sessionId": "session",
        "message": "Which test runner should the tests use?",
        "requestedSchema": {"type": "object", "properties": {
            "runner": {"type": "string", "title": "Test runner", "oneOf": [
                {"const": "Vitest", "title": "Vitest"},
                {"const": "Jest", "title": "Jest"},
            ]},
        }},
    }))
    .expect("a question");
    subthread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.elicitations = vec![Elicitation {
                    id: 1,
                    request,
                    opened: false,
                }]
            },
            cx,
        )
    });
    cx.run_until_parked();
    assert_in_view("elicitation-card-1", cx);
    click("elicitation-select-1-runner-Jest", cx);
    click("elicitation-submit-1", cx);
    assert!(sent(&client, cx).iter().any(|request| matches!(
        request,
        Request::RespondToElicitation {
            connection: SUBTHREAD,
            action: acp::ElicitationAction::Accept(_),
            ..
        }
    )));

    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(390.), px(660.)));
    cx.run_until_parked();
    let dock = cx.debug_bounds("phone-dock").expect("the dock");
    let card = cx.debug_bounds("elicitation-card-1").expect("the question");
    assert!(card.top() >= dock.top(), "{card:?} is in {dock:?}");
}

/// A change to agentZ a subthread asks for is allowed in its parent, with Zed's keys too.
#[gpui::test]
fn a_subthreads_change_is_allowed_in_its_parent(cx: &mut TestAppContext) {
    let (view, subthread, cx) = open_asking(false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    subthread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.setup_cards = vec![SetupCard {
                    id: 7,
                    after_entry: 0,
                    machine: String::new(),
                    because: String::new(),
                    raised_at: SystemTime::UNIX_EPOCH,
                    kind: SetupKind::Confirm {
                        title: "Install Codex?".into(),
                        lines: vec!["Installs Codex 0.40 from the ACP Registry".into()],
                        can_always_allow: true,
                    },
                    outcome: None,
                }]
            },
            cx,
        )
    });
    cx.run_until_parked();
    assert_in_view("setup-card-7", cx);
    allow_once(cx);
    assert!(sent(&client, cx).contains(&Request::AnswerSetupCard {
        thread_id: ThreadId(10),
        id: 7,
        answer: SetupAnswer::Allow,
    }));
}

/// A subchat asks in the thread it was opened beside too: that one counts as waiting for the
/// user, so what it waits for has to be there.
#[gpui::test]
fn a_subchats_permission_is_answered_in_its_parent(cx: &mut TestAppContext) {
    let mut snapshot = subthreads_snapshot(&[]);
    let mut subchat = thread(12, Some("side"));
    subchat.title = "A tangent".into();
    subchat.subchat = Some(projects::Subchat {
        parent: ThreadId(2),
        entries: 1,
    });
    snapshot.threads.push(subchat);
    snapshot.blocked_threads = vec![ThreadId(12)];
    let (view, cx) = open_parent(snapshot, cx);
    let (store, client) = view.read_with(cx, |view, _| (view.store.clone(), view.client.clone()));
    assert_eq!(
        store.read_with(cx, |store, _| store.thread_status(ThreadId(2))),
        Some(crate::project_store::ThreadStatus::PendingApproval)
    );
    let subchat = cx.update(|_, cx| AgentThread::shared(&client, ThreadId(12), cx));
    let edit = work("edit-1", acp::ToolKind::Edit, Some("/tmp/demo/.env"));
    ask_permission(&subchat, edit, "Edit .env", cx);
    assert_in_view("subthread-permission-details-0", cx);
}

/// Thread 2 with the agent's own subagent 12, which waits for the permission to do `step`: one
/// of thread 2's agent, or of its subthread 10's (`nested`). The agent that runs it asks.
fn open_subagent_asking(
    step: Entry,
    nested: bool,
    cx: &mut TestAppContext,
) -> (Entity<AgentView>, &mut VisualTestContext) {
    let runner = ThreadId(if nested { 10 } else { 2 });
    let mut snapshot = subthreads_snapshot(if nested { &[10] } else { &[] });
    let mut subagent = thread(12, None);
    subagent.title = "Find where the login view is drawn".into();
    subagent.task = snapshot
        .threads
        .iter()
        .find_map(|thread| thread.task.clone())
        .map(|task| projects::Task {
            parent: runner,
            agent_session: Some("subagent-session".into()),
            outcome: None,
            ..task
        });
    snapshot.threads.push(subagent);
    snapshot.blocked_threads = vec![runner, ThreadId(12)];
    let (view, cx) = open_parent(snapshot, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let [runner, subagent] =
        cx.update(|_, cx| [runner, ThreadId(12)].map(|id| AgentThread::shared(&client, id, cx)));
    cx.run_until_parked();
    let Entry::ToolCall(mut step) = step else {
        panic!("a tool call");
    };
    step.status = acp::ToolCallStatus::Pending;
    let card = acp::ToolCallId::new("subagent:subagent-session");
    let request = PermissionRequest {
        tool_call_id: step.id.clone(),
        title: step.title.clone(),
        options: run_tests_options(),
        subagent_card: Some(card.clone()),
    };
    let mut call = ToolCall::new(
        card,
        "Find where the login view is drawn".into(),
        acp::ToolKind::Other,
        acp::ToolCallStatus::InProgress,
    );
    call.subthread = Some(ThreadId(12));
    subagent.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::ToolCall(step)], cx)
    });
    runner.update(cx, |thread, cx| {
        let task = Entry::UserMessage("Look into it".into());
        thread.set_entries_for_test(vec![task, Entry::ToolCall(call)], cx);
        thread.set_permission_requests_for_test(vec![request], cx);
    });
    cx.run_until_parked();
    (view, cx)
}

/// An agent's own subagent asks in the thread of the agent that runs it, for a step in its own:
/// the card has that step, and opens the subagent.
#[gpui::test]
fn a_subagents_edit_is_read_before_its_answered(cx: &mut TestAppContext) {
    assert_subagents_edit_is_read(false, cx);
}

/// So does one of a subthread's agent.
#[gpui::test]
fn a_subthreads_subagents_edit_is_read_before_its_answered(cx: &mut TestAppContext) {
    assert_subagents_edit_is_read(true, cx);
}

fn assert_subagents_edit_is_read(nested: bool, cx: &mut TestAppContext) {
    let edit = work("edit-1", acp::ToolKind::Edit, Some("/tmp/demo/.env"));
    let (view, cx) = open_subagent_asking(edit, nested, cx);
    assert_in_view("subthread-permission-details-0", cx);
    let opened = opened_in_panel(&view, cx);
    click("subthread-permission-header-0", cx);
    assert_eq!(*opened.borrow(), vec![ThreadId(12)]);
}

/// The plan a subagent asks to approve is read in the card too.
#[gpui::test]
fn a_subagents_plan_is_read_before_its_approved(cx: &mut TestAppContext) {
    let mut plan = work("plan-1", acp::ToolKind::SwitchMode, None);
    if let Entry::ToolCall(tool_call) = &mut plan {
        tool_call.text = vec!["## Port the icon picker\n\n1. Copy it.\n2. Wire it.".into()];
    }
    let (_, cx) = open_subagent_asking(plan, false, cx);
    assert_in_view("subthread-permission-details-0", cx);
}
