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
        parent_machine: None,
        stoppable: false,
        queued: None,
        can_delegate: false,
        changes: None,
        started_at: None,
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

/// The agent's own subagent works in a subthread (ACP's subagent sessions): while it runs
/// it's Zed's card, with the step it's on and the strip that opens it full screen, opening
/// to Zed's preview of its work; once it ends, it's a row with how long it ran, ending in
/// Open again.
#[gpui::test]
fn subagents_are_rows_of_their_own(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subagent_snapshot(true), 2, false, cx);
    let opened = opened_threads(&view, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let subthread = cx.update(|_, cx| AgentThread::shared(&client, ThreadId(12), cx));
    cx.run_until_parked();
    subthread.update(cx, |thread, cx| {
        let mut search = subagent_call(
            "step-0",
            "Search for \"render_centered\"",
            acp::ToolCallStatus::Completed,
        );
        search.kind = acp::ToolKind::Search;
        let mut read = subagent_call(
            "step-1",
            "Read crates/app/src/agent_login.rs",
            acp::ToolCallStatus::InProgress,
        );
        read.kind = acp::ToolKind::Read;
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Find the code that draws the login view.".into()),
                Entry::ToolCall(search),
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
                    Entry::ToolCall(claude),
                ],
                cx,
            )
        });
        cx.run_until_parked();
    };
    set_entries(claude(acp::ToolCallStatus::InProgress), cx);

    // It's a card: it doesn't fold into a run of work.
    assert!(cx.debug_bounds("work-group-1").is_none());
    assert!(cx.debug_bounds("turn-head-1").is_none());
    for selector in [
        "subthread-card-1",
        "subagent-step-1",
        "subagent-full-screen-1",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector} is shown");
    }
    // The agent runs it, so it has no Stop.
    for selector in [
        "tool-call-row-1",
        "tool-call-open-1",
        "subthread-card-stop-1",
    ] {
        assert!(cx.debug_bounds(selector).is_none(), "{selector} is hidden");
    }

    let full_screen = cx
        .debug_bounds("subagent-full-screen-1")
        .expect("the strip");
    cx.simulate_click(full_screen.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(*opened.borrow(), vec![ThreadId(12)]);

    let title = cx
        .debug_bounds("subthread-card-title-1")
        .expect("the card's title");
    cx.simulate_click(title.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("subagent-steps-1").is_some());
    assert!(cx.debug_bounds("subagent-step-1").is_none());
    assert!(cx.debug_bounds("subagent-full-screen-1").is_some());
    cx.simulate_click(title.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("subagent-steps-1").is_none());

    // A step that asks for permission asks at the end of the thread, naming the subagent,
    // and the subagent's card says it waits in place of its step.
    thread.update(cx, |thread, cx| {
        thread.set_permission_requests_for_test(
            vec![agentz_protocol::thread::PermissionRequest {
                tool_call_id: acp::ToolCallId::new("step-2"),
                title: "Edit .env".into(),
                options: vec![agentz_protocol::thread::PermissionOption {
                    id: acp::PermissionOptionId::new("allow"),
                    name: "Allow once".into(),
                    kind: acp::PermissionOptionKind::AllowOnce,
                }],
                subagent_card: Some(acp::ToolCallId::new("subagent:subagent-session")),
            }],
            cx,
        )
    });
    cx.run_until_parked();
    let card = cx.debug_bounds("subthread-card-1").expect("Claude's card");
    let request = cx
        .debug_bounds("subagent-permission-0")
        .expect("the request at the end");
    assert!(card.bottom() <= request.top());
    assert!(cx.debug_bounds("permission-buttons-1").is_none());
    assert!(cx.debug_bounds("permission-buttons-2").is_some());
    assert!(cx.debug_bounds("subagent-waiting-1").is_some());
    assert!(cx.debug_bounds("subagent-step-1").is_none());
    thread.update(cx, |thread, cx| {
        thread.set_permission_requests_for_test(Vec::new(), cx)
    });

    // Once it ends, it's the row again, with its time, a check and Open.
    set_entries(claude(acp::ToolCallStatus::Completed), cx);
    for selector in ["tool-call-row-1", "tool-call-open-1", "subagent-time-1"] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector} is shown");
    }
    assert!(cx.debug_bounds("subthread-card-1").is_none());
    // Open opens it where a click opens subthreads, ⌘-click in the main view.
    click_for_other_place("tool-call-open-1", cx);
    assert_eq!(*opened.borrow(), vec![ThreadId(12), ThreadId(12)]);
    let claude_row = cx.debug_bounds("tool-call-row-1").expect("Claude's row");
    // Its title, away from Open.
    cx.simulate_click(
        gpui::point(claude_row.left() + px(40.), claude_row.center().y),
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("subagent-preview-1").is_some());
    assert!(cx.debug_bounds("subagent-report-1").is_some());
}

#[gpui::test]
fn an_agents_own_subagent_has_no_stop(cx: &mut TestAppContext) {
    let (_, cx) = open_in(subagent_snapshot(true), 12, false, cx);
    assert!(cx.debug_bounds("thread-lineage-crumbs").is_some());
    assert!(cx.debug_bounds("subthread-stop").is_none());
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

/// Its subthread has Stop too.
#[gpui::test]
fn the_subthread_of_a_stoppable_subagent_has_stop(cx: &mut TestAppContext) {
    let (_, cx) = open_in(stoppable_subagent_snapshot(), 12, false, cx);
    assert!(cx.debug_bounds("subthread-stop").is_some());
}

/// And its card in the parent has Stop while it runs, which asks its server to stop it.
#[gpui::test]
fn the_card_of_a_stoppable_subagent_has_stop(cx: &mut TestAppContext) {
    use std::cell::RefCell;

    let (view, cx) = open_parent(stoppable_subagent_snapshot(), cx);
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            Some(Response::Ok)
        });
    });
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
    assert!(cx.debug_bounds("subthread-card-1").is_some());
    let stop = cx.debug_bounds("subthread-card-stop-1").expect("Stop");
    cx.simulate_click(stop.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(
        requests
            .borrow()
            .contains(&Request::Cancel(agentz_protocol::ConnectionId::Thread(
                ThreadId(12)
            )))
    );
}

/// Ctrl-minus and Minimize both open the parent, and the command palette offers it only in
/// a subthread.
#[gpui::test]
fn ctrl_minus_opens_the_parent(cx: &mut TestAppContext) {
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
    cx.simulate_keystrokes("ctrl--");
    assert_eq!(*opened.borrow(), vec![ThreadId(2)]);
    let minimize = cx
        .debug_bounds("thread-header-parent")
        .expect("the way back");
    cx.simulate_click(minimize.center(), gpui::Modifiers::none());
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
