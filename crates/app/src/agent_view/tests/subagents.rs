//! Tests of subagents: their rows, Stop, and opening a subthread's parent.

use super::*;

/// [`subthreads_snapshot`], with one of the agent's own subagents (12) that runs or ended.
fn subagent_snapshot(running: bool) -> ProjectsSnapshot {
    let mut snapshot = subthreads_snapshot(&[]);
    let mut subagent = thread(12, None);
    subagent.title = "Find where the login view is drawn".into();
    subagent.task = Some(projects::Task {
        parent: ThreadId(2),
        prompt: "Find the code that draws the login view.".into(),
        client_request_id: None,
        outcome: (!running).then(|| projects::TaskOutcome {
            summary_cut: false,
            end: TaskEnd::Completed,
            summary: None,
            ended_at: crate::clock::now(),
        }),
        delivered: true,
        agent_session: Some("subagent-session".into()),
        runs_on: None,
        workflow: None,
        parent_machine: None,
        stoppable: false,
        can_delegate: false,
        changes: None,
    });
    snapshot.threads.push(subagent);
    snapshot
}

fn subagent_call(id: &str, title: &str, status: acp::ToolCallStatus) -> ToolCall {
    ToolCall::new(
        acp::ToolCallId::new(id.to_string()),
        title.into(),
        acp::ToolKind::Other,
        status,
    )
}

/// The agent's own subagent has a line in the same card as agentZ's subthreads
/// (`design/small-and-wide`, topics 38 A and 40 A): what it does now or asks for, which is
/// answered at the conversation's end, and, kept once it ends, what it found.
#[gpui::test]
fn subagents_have_a_line_in_the_subthreads_card(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subagent_snapshot(true), 2, false, cx);
    let in_panel = opened_in_panel(&view, cx);
    let requests = record_requests(&view, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let subthread = cx.update(|_, cx| AgentThread::shared(&client, ThreadId(12), cx));
    cx.run_until_parked();
    subthread.update(cx, |thread, cx| {
        let mut read = subagent_call(
            "step-1",
            "Read crates/app/src/agent_login.rs",
            acp::ToolCallStatus::InProgress,
        );
        read.kind = acp::ToolKind::Read;
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Find the code that draws the login view.".into()),
                Entry::ToolCall(read),
            ],
            cx,
        )
    });
    let claude = |status: acp::ToolCallStatus| {
        let mut claude = subagent_call(
            "subagent:subagent-session",
            "Find where the login view is drawn",
            status,
        );
        claude.subthread = Some(ThreadId(12));
        claude.duration = Some(Duration::from_secs(41));
        claude.text = vec!["It's drawn in `agent_login.rs`.".into()];
        claude
    };
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let set_entries = |claude: ToolCall, cx: &mut VisualTestContext| {
        thread.update(cx, |thread, cx| {
            thread.set_entries_for_test(
                vec![
                    Entry::UserMessage("Build it".into()),
                    mcp_call(
                        "agentz___agentz_subthread_start",
                        r#"{"task": "Look into it"}"#,
                        r#"{"threadId": 10, "childThreadId": 10}"#,
                    ),
                    Entry::ToolCall(claude),
                ],
                cx,
            )
        });
        cx.run_until_parked();
    };
    set_entries(claude(acp::ToolCallStatus::InProgress), cx);

    // One card, a line each, in the order they started.
    assert!(cx.debug_bounds("subthread-batch-1").is_some());
    assert!(cx.debug_bounds("subthread-batch-2").is_none());
    let first = cx
        .debug_bounds("subthread-batch-row-10")
        .expect("agentZ's subthread");
    let row = cx
        .debug_bounds("subthread-batch-row-12")
        .expect("the agent's own");
    assert!(first.top() < row.top());
    for selector in ["subthread-batch-subagent-12", "subthread-batch-line-12"] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector} is shown");
    }
    assert!(cx.debug_bounds("subthread-batch-subagent-10").is_none());
    // The agent runs it and doesn't let it be stopped.
    hover("subthread-batch-row-12", cx);
    assert!(cx.debug_bounds("subthread-batch-stop-12").is_none());
    click("subthread-batch-title-12", cx);
    assert_eq!(*in_panel.borrow(), vec![ThreadId(12)]);

    // A step that asks for permission says so in its line, whose place doesn't change, and is
    // answered at the end.
    thread.update(cx, |thread, cx| {
        thread.set_permission_requests_for_test(
            vec![agentz_protocol::thread::PermissionRequest {
                tool_call_id: acp::ToolCallId::new("step-2"),
                title: "Edit .env".into(),
                options: run_tests_options(),
                subagent_card: Some(acp::ToolCallId::new("subagent:subagent-session")),
            }],
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("subthread-count-1 needs you").is_some());
    assert_eq!(cx.debug_bounds("subthread-batch-row-12"), Some(row));
    let card = cx
        .debug_bounds("subthread-permission-0")
        .expect("the request");
    assert!(card.top() >= row.bottom());
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-y"
    } else {
        "shift-alt-a"
    });
    assert!(requests.borrow().iter().any(|request| matches!(
        request,
        Request::RespondToPermission { option_id, .. }
            if *option_id == acp::PermissionOptionId::new("allow-once")
    )));
    thread.update(cx, |thread, cx| {
        thread.set_permission_requests_for_test(Vec::new(), cx)
    });

    // It keeps its line and its place once it ends.
    let store = view.read_with(cx, |view, _| view.store.clone());
    store.update(cx, |store, cx| {
        store.set_snapshot(subagent_snapshot(false), cx)
    });
    set_entries(claude(acp::ToolCallStatus::Completed), cx);
    assert_eq!(cx.debug_bounds("subthread-batch-row-12"), Some(row));
    assert!(cx.debug_bounds("subthread-batch-line-12").is_some());
    hover("subthread-batch-row-10", cx);
    assert!(cx.debug_bounds("subthread-batch-ran-12").is_some());
}

/// A request of a subagent this machine has no subthread of shows at the thread's end too.
#[gpui::test]
fn a_request_without_a_line_shows_at_the_end(cx: &mut TestAppContext) {
    let (view, cx) = open_parent(subagent_snapshot(true), cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        let mut call = subagent_call(
            "subagent:unknown",
            "Find it",
            acp::ToolCallStatus::InProgress,
        );
        call.subthread = None;
        thread.set_entries_for_test(
            vec![Entry::UserMessage("Build it".into()), Entry::ToolCall(call)],
            cx,
        );
        thread.set_permission_requests_for_test(
            vec![agentz_protocol::thread::PermissionRequest {
                tool_call_id: acp::ToolCallId::new("step-2"),
                title: "Edit .env".into(),
                options: run_tests_options(),
                subagent_card: Some(acp::ToolCallId::new("subagent:unknown")),
            }],
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("subthread-permission-0").is_some());
}

#[gpui::test]
fn an_agents_own_subagent_has_no_stop(cx: &mut TestAppContext) {
    let (_, cx) = open_in(subagent_snapshot(true), 12, false, cx);
    assert!(cx.debug_bounds("read-only-bar").is_some());
    assert!(cx.debug_bounds("read-only-stop").is_none());
}

/// [`subagent_snapshot`] of a running subagent whose agent lets agentZ stop it (ACP's
/// subagent `cancel` capability).
fn stoppable_subagent_snapshot() -> ProjectsSnapshot {
    let mut snapshot = subagent_snapshot(true);
    for thread in &mut snapshot.threads {
        if let Some(task) = thread.task.as_mut().filter(|task| task.is_agents_own()) {
            task.stoppable = true;
        }
    }
    snapshot
}

/// Its subthread has Stop too, on the bar where another's composer is.
#[gpui::test]
fn the_subthread_of_a_stoppable_subagent_has_stop(cx: &mut TestAppContext) {
    let (view, cx) = open_in(stoppable_subagent_snapshot(), 12, false, cx);
    let requests = record_requests(&view, cx);
    click("read-only-stop", cx);
    assert!(
        requests
            .borrow()
            .contains(&Request::Cancel(agentz_protocol::ConnectionId::Thread(
                ThreadId(12)
            )))
    );
}

/// And its line in the parent has Stop while it runs, which asks its server to stop it.
#[gpui::test]
fn the_line_of_a_stoppable_subagent_has_stop(cx: &mut TestAppContext) {
    let (view, cx) = open_parent(stoppable_subagent_snapshot(), cx);
    let requests = record_requests(&view, cx);
    let mut call = subagent_call(
        "subagent:subagent-session",
        "Find where the login view is drawn",
        acp::ToolCallStatus::InProgress,
    );
    call.subthread = Some(ThreadId(12));
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![Entry::UserMessage("Find it".into()), Entry::ToolCall(call)],
            cx,
        )
    });
    cx.run_until_parked();
    hover("subthread-batch-row-12", cx);
    click("subthread-batch-stop-12", cx);
    assert!(
        requests
            .borrow()
            .contains(&Request::Cancel(agentz_protocol::ConnectionId::Thread(
                ThreadId(12)
            )))
    );
}

/// Zed's Go Back and the parent's name in the header both open the parent, and the command
/// palette offers it only in a subthread. Off macOS Ctrl-minus is the text size's.
#[gpui::test]
fn go_back_opens_the_parent(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 10, false, cx);
    let opened = opened_threads(&view, cx);
    cx.update(|window, cx| {
        let focus_handle = view.focus_handle(cx);
        window.focus(&focus_handle, cx);
        let actions: Vec<&str> = window
            .available_actions(cx)
            .iter()
            .map(|action| action.name())
            .collect();
        assert!(actions.contains(&"agent::OpenParentThread"));
    });
    if !cfg!(target_os = "macos") {
        cx.simulate_keystrokes("ctrl--");
        assert!(opened.borrow().is_empty(), "it makes the text smaller");
    }
    cx.simulate_keystrokes(crate::platform_keys("ctrl--", "ctrl-alt--"));
    assert_eq!(*opened.borrow(), vec![ThreadId(2)]);
    let parent = cx
        .debug_bounds("thread-header-parent")
        .expect("the way back");
    cx.simulate_click(parent.center(), gpui::Modifiers::none());
    assert_eq!(*opened.borrow(), vec![ThreadId(2); 2]);
}

#[gpui::test]
fn a_main_thread_has_no_parent_to_open(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 2, false, cx);
    cx.update(|window, cx| {
        let focus_handle = view.focus_handle(cx);
        window.focus(&focus_handle, cx);
        assert!(
            !window
                .available_actions(cx)
                .iter()
                .any(|action| action.name() == "agent::OpenParentThread")
        );
    });
    assert!(cx.debug_bounds("thread-lineage-crumbs").is_none());
}

/// A workflow's agents have lines in its card, under their phases: one whose agents are done is
/// folded. A click on a line opens the agent's conversation.
#[gpui::test]
fn a_workflows_agents_have_lines_under_their_phases(cx: &mut TestAppContext) {
    let mut snapshot = subthreads_snapshot(&[]);
    for (id, title, phase, running) in [
        (12, "look:cart", "Look", false),
        (13, "disprove:cart", "Disprove", true),
    ] {
        let template = subagent_snapshot(running);
        let mut agent = template.threads.last().expect("the subagent").clone();
        agent.id = ThreadId(id);
        agent.title = title.into();
        if let Some(task) = &mut agent.task {
            task.agent_session = Some(format!("workflow:wf_1:{id}"));
            task.workflow = Some(projects::WorkflowAgent {
                call: "wf".into(),
                phase: phase.into(),
                folder: "/runs/wf_1".into(),
            });
        }
        snapshot.threads.push(agent);
    }
    let (view, cx) = open_in(snapshot, 2, false, cx);
    let in_panel = opened_in_panel(&view, cx);
    let mut call = subagent_call("wf", "Workflow", acp::ToolCallStatus::InProgress);
    call.tool_name = Some("Workflow".to_string());
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Look it over".into()),
                Entry::ToolCall(call),
            ],
            cx,
        );
    });
    cx.run_until_parked();

    assert!(cx.debug_bounds("workflow-1").is_some());
    assert!(cx.debug_bounds("subthread-batch-row-13").is_some());
    assert!(
        cx.debug_bounds("subthread-batch-row-12").is_none(),
        "its phase is done"
    );
    let look = cx.debug_bounds("workflow-phase-1-Look").expect("the phase");
    cx.simulate_click(look.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let row = cx
        .debug_bounds("subthread-batch-row-12")
        .expect("its agent, once opened");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(*in_panel.borrow(), [ThreadId(12)]);
}

/// A workflow's call that failed before any agent started is a failed call's row, which opens to
/// the error: its card would only say "Started".
#[gpui::test]
fn a_workflow_that_never_started_shows_its_error(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[]), 2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let show = |status: acp::ToolCallStatus, cx: &mut VisualTestContext| {
        let mut call = subagent_call("wf", "Workflow", status);
        call.tool_name = Some("Workflow".to_string());
        call.text = vec!["Script error: phase is not defined".into()];
        thread.update(cx, |thread, cx| {
            thread.set_entries_for_test(
                vec![
                    Entry::UserMessage("Look it over".into()),
                    Entry::ToolCall(call),
                ],
                cx,
            );
        });
        cx.run_until_parked();
    };
    show(acp::ToolCallStatus::InProgress, cx);
    assert!(cx.debug_bounds("workflow-1").is_some());
    show(acp::ToolCallStatus::Failed, cx);
    assert!(cx.debug_bounds("workflow-1").is_none());
    let row = cx.debug_bounds("tool-call-row-1").expect("the call's row");
    if cx.debug_bounds("tool-call-output-1").is_none() {
        cx.simulate_click(row.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    }
    assert!(cx.debug_bounds("tool-call-output-1").is_some());
}
