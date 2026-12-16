//! Tests of delegated subthreads in the parent's conversation: their shared cards, results,
//! where they belong and folded tasks.

use super::*;

/// The subthreads a thread started together share a card where it started them
/// (`design/subthreads-machines/decisions.md`, topic 4): "Started 2 subthreads · 1
/// running", then a row each with the agent's logo, its latest line or its result under the
/// title, how long it ran, Stop while it runs, and Open (`design/composer-subthreads`, topic
/// 8 A). A click opens it as a tab beside the parent, ⌘-click in the main view
/// (`design/panels`, topic 7 A).
#[gpui::test]
fn subthreads_started_together_share_a_card(cx: &mut TestAppContext) {
    use std::cell::RefCell;

    let mut snapshot = subthreads_snapshot(&[10]);
    if let Some(outcome) = snapshot
        .threads
        .iter_mut()
        .find(|thread| thread.id == ThreadId(11))
        .and_then(|thread| thread.task.as_mut())
        .and_then(|task| task.outcome.as_mut())
    {
        outcome.summary = Some("The **delegation tests** pass.".into());
    }
    let (view, cx) = open_in(snapshot, 2, false, cx);
    let opened = opened_threads(&view, cx);
    let in_panel = opened_in_panel(&view, cx);
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            Some(Response::Ok)
        });
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Delegate it".into()),
                mcp_call(
                    "agentz___delegate_tasks",
                    r#"{"tasks": [{"task": "Look into it"}, {"task": "Test it"}]}"#,
                    r#"{"tasks": [{"taskId": 10, "childThreadId": 10},
                            {"taskId": 11, "childThreadId": 11}]}"#,
                ),
                Entry::AgentMessage("They're on it.".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("subthread-batch-1").is_some());
    assert!(cx.debug_bounds("tool-call-row-1").is_none());
    let first = cx
        .debug_bounds("subthread-batch-row-10")
        .expect("the first row");
    let second = cx
        .debug_bounds("subthread-batch-row-11")
        .expect("the second row");
    assert!(first.top() < second.top());
    // The one still at work has Stop; the one that ended doesn't.
    assert!(cx.debug_bounds("subthread-batch-stop-11").is_none());
    click("subthread-batch-stop-10", cx);
    assert!(
        requests
            .borrow()
            .contains(&Request::Cancel(agentz_protocol::ConnectionId::Thread(
                ThreadId(10)
            )))
    );
    assert!(opened.borrow().is_empty());
    // The ended one shows its result's first line, as plain text.
    assert!(cx.debug_bounds("subthread-batch-line-11").is_some());
    assert!(cx.debug_bounds("subthread-batch-ran-10").is_some());

    view.update(cx, |view, cx| {
        view.subthread_changes.insert(
            ThreadId(11),
            ChangeStat {
                files: 2,
                additions: 12,
                deletions: 3,
            },
        );
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("subthread-batch-changes-11").is_some());
    click("subthread-batch-row-11", cx);
    assert_eq!(*in_panel.borrow(), vec![ThreadId(11)]);
    assert!(opened.borrow().is_empty());
    click_for_other_place("subthread-batch-open-11", cx);
    assert_eq!(*opened.borrow(), vec![ThreadId(11)]);
}

/// A row's "· model" sits on its title's baseline: both are one size, as the subthread card's
/// header has them, so centering them together doesn't lift the smaller one.
#[gpui::test]
fn a_subthread_rows_model_sits_on_its_titles_baseline(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Delegate it".into()),
                mcp_call(
                    "agentz___delegate_tasks",
                    r#"{"tasks": [{"task": "Look into it"}, {"task": "Test it"}]}"#,
                    r#"{"tasks": [{"taskId": 10, "childThreadId": 10},
                            {"taskId": 11, "childThreadId": 11}]}"#,
                ),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    for id in [10, 11] {
        let title = cx
            .debug_bounds(format!("subthread-batch-title-{id}").leak())
            .expect("the title");
        let model = cx
            .debug_bounds(format!("subthread-batch-model-{id}").leak())
            .expect("the model");
        assert_eq!(model.top(), title.top(), "row {id}");
        assert_eq!(model.size.height, title.size.height, "row {id}");
    }
}

/// The card's header "· 1 running" sits on its title's baseline, as its rows' models do.
#[gpui::test]
fn a_delegation_headers_counts_sit_on_its_titles_baseline(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Delegate it".into()),
                mcp_call(
                    "agentz___delegate_tasks",
                    r#"{"tasks": [{"task": "Look into it"}, {"task": "Test it"}]}"#,
                    r#"{"tasks": [{"taskId": 10, "childThreadId": 10},
                            {"taskId": 11, "childThreadId": 11}]}"#,
                ),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    let title = cx
        .debug_bounds("subthread-batch-1-title")
        .expect("the title");
    let running = cx
        .debug_bounds("subthread-batch-1-1-running")
        .expect("the running count");
    assert_eq!(running.top(), title.top());
    assert_eq!(running.size.height, title.size.height);
}

/// Thread 2's subthreads 10 (running) and 11 (done), and copies of 10 for each of `more`.
fn many_subthreads_snapshot(more: std::ops::RangeInclusive<u64>) -> ProjectsSnapshot {
    let mut snapshot = subthreads_snapshot(&[10]);
    let running = snapshot
        .threads
        .iter()
        .find(|thread| thread.id == ThreadId(10))
        .cloned()
        .expect("subthread 10");
    for id in more {
        let mut copy = running.clone();
        copy.id = ThreadId(id);
        copy.title = format!("Task {id}");
        snapshot.threads.push(copy);
    }
    snapshot
}

/// A card of 9 keeps the agent's start order for good (`design/planned-ui/decisions.md`,
/// topic 4 A): its first 6, then "Show 3 more", each row's state changing in place, and the
/// header counts "· 7 running · 1 queued".
#[gpui::test]
fn a_card_of_many_subthreads_keeps_its_start_order(cx: &mut TestAppContext) {
    let with_states = |running_10: bool| {
        let mut snapshot = many_subthreads_snapshot(12..=18);
        for thread in &mut snapshot.threads {
            let Some(task) = thread.task.as_mut() else {
                continue;
            };
            match thread.id.0 {
                10 if !running_10 => {
                    task.outcome = Some(projects::TaskOutcome {
                        summary_cut: false,
                        end: TaskEnd::Failed,
                        summary: None,
                        ended_at: SystemTime::UNIX_EPOCH + Duration::from_secs(1_095),
                    })
                }
                13 => task.queued = Some(projects::QueuedStart::default()),
                _ => {}
            }
        }
        snapshot
    };
    let (view, cx) = open_in(with_states(true), 2, false, cx);
    let ids: Vec<u64> = [10, 11].into_iter().chain(12..=18).collect();
    let tasks: Vec<String> = ids.iter().map(|_| r#"{"task": "Do it"}"#.into()).collect();
    let results: Vec<String> = ids
        .iter()
        .map(|id| format!(r#"{{"taskId": {id}, "childThreadId": {id}}}"#))
        .collect();
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Delegate it".into()),
                mcp_call(
                    "agentz___delegate_tasks",
                    &format!(r#"{{"tasks": [{}]}}"#, tasks.join(", ")),
                    &format!(r#"{{"tasks": [{}]}}"#, results.join(", ")),
                ),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    let tops = |cx: &mut VisualTestContext, ids: &[u64]| -> Vec<gpui::Pixels> {
        ids.iter()
            .map(|id| {
                cx.debug_bounds(format!("subthread-batch-row-{id}").leak())
                    .unwrap_or_else(|| panic!("row {id} shows"))
                    .top()
            })
            .collect()
    };
    let first_six = [10, 11, 12, 13, 14, 15];
    let before = tops(cx, &first_six);
    assert!(before.is_sorted(), "in the order the agent started them");
    for row in ["subthread-batch-row-16", "subthread-batch-row-18"] {
        assert!(cx.debug_bounds(row).is_none(), "{row} is hidden");
    }
    assert!(cx.debug_bounds("subthread-batch-1-7-running").is_some());
    assert!(cx.debug_bounds("subthread-batch-1-1-queued").is_some());
    assert!(cx.debug_bounds("subthread-batch-stop-10").is_some());
    assert!(cx.debug_bounds("subthread-batch-ran-11").is_some());
    assert!(cx.debug_bounds("subthread-batch-stop-13").is_none());

    // 10 fails: it stays first, its Stop giving way to how it ended.
    let store = view.read_with(cx, |view, _| view.store.clone());
    store.update(cx, |store, cx| store.set_snapshot(with_states(false), cx));
    cx.run_until_parked();
    assert_eq!(tops(cx, &first_six), before);
    assert!(cx.debug_bounds("subthread-batch-stop-10").is_none());
    assert!(cx.debug_bounds("subthread-batch-ran-10").is_some());
    assert!(cx.debug_bounds("subthread-batch-1-6-running").is_some());

    click("subthread-batch-show-more-1", cx);
    assert!(cx.debug_bounds("subthread-batch-show-more-1").is_none());
    assert!(tops(cx, &ids).is_sorted());
}

/// `design/subthreads-3/decisions.md`, topic 3: a row of 8 results opens to 6, then
/// "Show 2 more".
#[gpui::test]
fn many_results_open_to_6_then_more(cx: &mut TestAppContext) {
    let (view, cx) = open_in(many_subthreads_snapshot(12..=17), 2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.task_notices = vec![1];
                state.announced_tasks = vec![(
                    1,
                    [10, 11].into_iter().chain(12..=17).map(ThreadId).collect(),
                )];
            },
            cx,
        );
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Spawn some".into()),
                Entry::UserMessage("Subthreads ended.".into()),
            ],
            cx,
        );
    });
    cx.run_until_parked();
    click("task-results-1", cx);
    assert!(cx.debug_bounds("task-result-1-15").is_some());
    assert!(cx.debug_bounds("task-result-1-16").is_none());
    click("task-results-show-more-1", cx);
    assert!(cx.debug_bounds("task-result-1-17").is_some());
    assert!(cx.debug_bounds("task-results-show-more-1").is_none());
}
/// Subthreads started by calls one after another share the first one's card.
#[gpui::test]
fn calls_one_after_another_share_a_card(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10, 11]), 2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let delegate = |id: u64| {
        let mut entry = mcp_call(
            "agentz___delegate_task",
            r#"{"task": "Look into it"}"#,
            &format!(r#"{{"taskId": {id}, "childThreadId": {id}}}"#),
        );
        if let Entry::ToolCall(tool_call) = &mut entry {
            tool_call.id = acp::ToolCallId::new(format!("delegate-{id}"));
        }
        entry
    };
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Delegate it".into()),
                delegate(10),
                delegate(11),
                Entry::AgentMessage("They're on it.".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    let card = cx.debug_bounds("subthread-batch-1").expect("the card");
    assert!(cx.debug_bounds("subthread-batch-2").is_none());
    for selector in ["subthread-batch-row-10", "subthread-batch-row-11"] {
        let row = cx.debug_bounds(selector).expect("a row");
        assert!(card.contains(&row.center()), "{selector} is in the card");
    }
}

/// Where a thread heard its subthreads ended, their results show
/// (`design/subthreads-machines/decisions.md`, topic 5): one result as its own row,
/// opening to its summary, and several that came together as one row opening to theirs.
#[gpui::test]
fn subthreads_results_show_where_they_came_back(cx: &mut TestAppContext) {
    let mut snapshot = subthreads_snapshot(&[]);
    for thread in &mut snapshot.threads {
        let Some(outcome) = thread.task.as_mut().and_then(|task| task.outcome.as_mut()) else {
            continue;
        };
        match thread.id {
            ThreadId(10) => outcome.end = TaskEnd::Failed,
            _ => outcome.summary = Some("All **green**.".into()),
        }
    }
    let (view, cx) = open_in(snapshot, 2, false, cx);
    let opened = opened_threads(&view, cx);
    let in_panel = opened_in_panel(&view, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.task_notices = vec![1, 3];
                state.announced_tasks = vec![
                    (1, vec![ThreadId(11)]),
                    (3, vec![ThreadId(10), ThreadId(11)]),
                ];
            },
            cx,
        );
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Spawn some".into()),
                Entry::UserMessage("Subthreads ended: 11.".into()),
                Entry::AgentMessage("The tests pass.".into()),
                Entry::UserMessage("Subthreads ended: 10, 11.".into()),
                Entry::AgentMessage("One failed.".into()),
            ],
            cx,
        );
    });
    cx.run_until_parked();

    assert!(cx.debug_bounds("task-result-1-11-summary").is_none());
    click("task-result-1-11", cx);
    assert!(cx.debug_bounds("task-result-1-11-summary").is_some());
    // Its Open opens it where a click opens subthreads: as a tab beside the parent.
    click("task-result-1-11-open", cx);
    assert_eq!(*in_panel.borrow(), vec![ThreadId(11)]);
    click_for_other_place("task-result-1-11-open", cx);
    assert_eq!(*opened.borrow(), vec![ThreadId(11)]);

    assert!(cx.debug_bounds("task-result-3-10").is_none());
    click("task-results-3", cx);
    let failed = cx.debug_bounds("task-result-3-10").expect("the failed one");
    let done = cx.debug_bounds("task-result-3-11").expect("the done one");
    assert!(failed.top() < done.top());
}

/// A result's row says how its subthread had ended when the notice came, as the notice told
/// the agent: one sent more work since runs again (or ended otherwise), and its earlier
/// result doesn't turn into a finished one.
#[gpui::test]
fn a_result_shows_how_its_subthread_ended_then(cx: &mut TestAppContext) {
    // Task 10 runs again; task 11 has completed since.
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.task_notices = vec![1, 3];
                state.announced_tasks = vec![
                    (1, vec![ThreadId(10)]),
                    (3, vec![ThreadId(10), ThreadId(11)]),
                ];
            },
            cx,
        );
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Spawn some".into()),
                Entry::UserMessage(
                    "Delegated task 10 (Research: UI for child tasks) [failed, 2h 7m]:\n\
                     API Error: Can't reach the API server"
                        .into(),
                ),
                Entry::AgentMessage("Resuming it.".into()),
                Entry::UserMessage(
                    "Delegated task 10 (Research: UI for child tasks) [interrupted, 3m 1s]. \
                     Use task_status with taskId 10 to read the result.\n\n\
                     Delegated task 11 (Test: run the delegation tests) [failed, 1m 2s]. Use \
                     task_status with taskId 11 to read the result."
                        .into(),
                ),
                Entry::AgentMessage("Both stopped.".into()),
            ],
            cx,
        );
    });
    cx.run_until_parked();

    assert!(cx.debug_bounds("task-result-1-10-failed").is_some());
    assert!(cx.debug_bounds("task-result-1-10-finished").is_none());
    click("task-results-3", cx);
    assert!(cx.debug_bounds("task-result-3-10-stopped").is_some());
    // The notice says how it ended then, not how it ended last.
    assert!(cx.debug_bounds("task-result-3-11-failed").is_some());
}

/// A thread whose turn ended while its subthreads work goes on saying it's working
/// (`design/subthreads-3/decisions.md`, topic 1 B): its thinking row says how many it
/// waits on, until the turn that takes the last result ends.
#[gpui::test]
fn a_parent_works_while_its_subthreads_do(cx: &mut TestAppContext) {
    let since = SystemTime::UNIX_EPOCH + Duration::from_secs(990);
    let busy = |running: &[u64], busy: bool| {
        let mut snapshot = subthreads_snapshot(running);
        if busy {
            snapshot.busy_since = vec![(ThreadId(2), since)];
        }
        snapshot
    };
    let (view, cx) = open_parent(busy(&[10, 11], true), cx);
    let at_work = |view: &Entity<AgentView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.subthreads_at_work(cx))
    };
    assert_eq!(at_work(&view, cx), Some((since, 2)));
    assert!(cx.debug_bounds("thinking-live").is_some());

    // A turn meanwhile counts from the same start.
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| thread.set_working_for_test(true, cx));
    cx.run_until_parked();
    assert_eq!(at_work(&view, cx), Some((since, 2)));
    assert!(cx.debug_bounds("thinking-live").is_some());

    // The turn that takes the last result: still timed from the start, without the count.
    let store = view.read_with(cx, |view, _| view.store.clone());
    store.update(cx, |store, cx| store.set_snapshot(busy(&[], true), cx));
    cx.run_until_parked();
    assert_eq!(at_work(&view, cx), Some((since, 0)));

    // That turn ended, waiting on a command it left running: the thread is still busy, but
    // not thinking.
    thread.update(cx, |thread, cx| thread.set_working_for_test(false, cx));
    cx.run_until_parked();
    assert_eq!(at_work(&view, cx), None);
    assert!(view.read_with(cx, |view, _| !view.rows.contains(&Row::Thinking)));

    store.update(cx, |store, cx| store.set_snapshot(busy(&[], false), cx));
    cx.run_until_parked();
    assert_eq!(at_work(&view, cx), None);
    assert!(view.read_with(cx, |view, _| !view.rows.contains(&Row::Thinking)));
}

/// An open subthread, full screen, as t3code's subagent: its breadcrumb in the header (the
/// project, the parent, then the subthread, marked, with the model, how long it works and
/// Stop), "Subthread of · parent" at the top of the conversation, which opens the parent,
/// its task folded to a line naming the parent, and a composer, as the user can message
/// it. The agent's own subagents are read-only: their conversation runs to the bottom.
#[gpui::test]
fn a_subthread_shows_where_it_belongs(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 10, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Look into it".into()),
                Entry::AgentMessage("Looking.".into()),
                Entry::UserMessage("Also this".into()),
            ],
            cx,
        );
        thread.set_status_for_test(ConnectionStatus::Ready, cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert_eq!(view.header_thread(cx).1, ThreadId(2));
        assert_eq!(view.header_title(cx).as_ref(), "Spawn some subthreads");
    });
    for selector in [
        "thread-lineage-crumbs",
        "thread-header-parent",
        "thread-header-child-title",
        "parent-divider",
        "folded-message-0",
        "composer",
        "thread-header-child-kind-Subthread",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector} is shown");
    }
    for selector in [
        "read-only-bar",
        "subthread-status",
        "subthread-stop",
        "subthread-done",
    ] {
        assert!(
            cx.debug_bounds(selector).is_none(),
            "{selector} is not shown on a subthread"
        );
    }
    assert!(
        cx.debug_bounds("parent-divider-label-Subthread-of")
            .is_some()
    );
    assert!(
        cx.debug_bounds("parent-divider-label-Subagent-of")
            .is_none()
    );
    // The divider is above the task, and opens the parent.
    assert!(
        cx.debug_bounds("parent-divider")
            .expect("the divider")
            .bottom()
            <= cx.debug_bounds("folded-message-0").expect("the task").top()
    );
    let opened = opened_threads(&view, cx);
    click_on("parent-divider-pill", cx);
    assert_eq!(opened.borrow().len(), 1);
    let crumbs = cx
        .debug_bounds("thread-lineage-crumbs")
        .expect("the breadcrumb");
    let project = cx
        .debug_bounds("thread-header-project")
        .expect("the header");
    let parent = cx.debug_bounds("thread-header-parent").expect("the parent");
    assert!(project.right() <= parent.left());
    assert!(crumbs.top() < project.bottom());
    let store = view.read_with(cx, |view, _| view.store.clone());
    store.update(cx, |store, cx| {
        store.set_snapshot(subthreads_snapshot(&[]), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("subthread-stop").is_none());
    // Ended, it still takes messages.
    assert!(cx.debug_bounds("composer").is_some());

    // The agent's own subagent has no composer: t3code's read-only bar says why, in the
    // agent's name, with Open Parent, and the crumb marks it Subagent
    // (`design/composer-subthreads`, topic 10 A).
    let mut own = subthreads_snapshot(&[10]);
    if let Some(task) = own
        .threads
        .iter_mut()
        .find(|thread| thread.id == ThreadId(10))
        .and_then(|thread| thread.task.as_mut())
    {
        task.agent_session = Some("its-agents-session".into());
    }
    store.update(cx, |store, cx| store.set_snapshot(own, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("composer").is_none());
    assert!(
        cx.debug_bounds("thread-header-child-kind-Subagent")
            .is_some()
    );
    assert!(
        cx.debug_bounds("parent-divider-label-Subagent-of")
            .is_some()
    );
    assert!(
        cx.debug_bounds("parent-divider-label-Subthread-of")
            .is_none()
    );
    let bar = cx.debug_bounds("read-only-bar").expect("the read-only bar");
    let conversation = cx
        .debug_bounds("agent-conversation")
        .expect("the conversation");
    assert!(conversation.bottom() <= bar.top());
    let opened_before = opened.borrow().len();
    click("read-only-open-parent", cx);
    assert_eq!(opened.borrow().len(), opened_before + 1);
    assert_eq!(opened.borrow().last(), Some(&ThreadId(2)));
}

/// A subthread's task folds to one line, its parent's title and the task's first line, as
/// t3code folds messages from agents, without its Markdown; a click opens the whole task and
/// another folds it.
#[gpui::test]
fn a_task_folds_to_one_line(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 10, false, cx);
    let rules: Vec<String> = (1..=12).map(|rule| format!("Rule {rule}.")).collect();
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![Entry::UserMessage(format!(
                "\n## **Goal**: fix `login`\n\n{}",
                rules.join("\n\n")
            ))],
            cx,
        )
    });
    cx.run_until_parked();
    // Its line is plain text, without the Markdown (t3code's `markdownText`).
    assert_eq!(
        view.read_with(cx, |view, cx| view.folded_summary(0, cx)),
        "Goal: fix login"
    );
    let folded = cx.debug_bounds("folded-message-0").expect("the task");
    assert!(cx.debug_bounds("folded-message-body-0").is_none());

    // The header answers the pointer over its whole click target.
    let header = cx
        .debug_bounds("folded-message-header-0")
        .expect("the folded header");
    cx.simulate_mouse_move(
        gpui::point(px(-10.), px(-10.)),
        None,
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    let before = painted_hovers(cx, "folded-message-header-0");
    cx.simulate_mouse_move(header.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(painted_hovers(cx, "folded-message-header-0") > before);

    click_on("folded-message-header-0", cx);
    let opened = cx.debug_bounds("folded-message-0").expect("the task");
    assert!(cx.debug_bounds("folded-message-body-0").is_some());
    assert!(
        folded.size.height * 2. < opened.size.height,
        "{folded:?} folds {opened:?}"
    );
    click_on("folded-message-header-0", cx);
    assert!(cx.debug_bounds("folded-message-body-0").is_none());
}

/// A permission asked inside a subthread is a card in its parent; the header that opens the
/// subthread answers the pointer as the conversation's other clickable rows do.
#[gpui::test]
fn a_subthread_permission_header_answers_hover(cx: &mut TestAppContext) {
    let mut snapshot = subthreads_snapshot(&[10]);
    snapshot.blocked_threads = vec![ThreadId(10)];
    let (view, cx) = open_in(snapshot, 2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let subthread = cx.update(|_, cx| AgentThread::shared(&client, ThreadId(10), cx));
    subthread.update(cx, |thread, cx| {
        thread.set_permission_requests_for_test(
            vec![agentz_protocol::thread::PermissionRequest {
                tool_call_id: acp::ToolCallId::new("edit-1"),
                title: "Edit .env".into(),
                options: run_tests_options(),
                subagent_card: None,
            }],
            cx,
        )
    });
    cx.run_until_parked();

    let header = cx
        .debug_bounds("subthread-permission-10")
        .expect("the permission header");
    cx.simulate_mouse_move(
        gpui::point(px(-10.), px(-10.)),
        None,
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    let before = painted_hovers(cx, "subthread-permission-10");
    cx.simulate_mouse_move(header.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(painted_hovers(cx, "subthread-permission-10") > before);
}

/// Stop on a thread with subthreads running or queued asks first (`design/planned-ui`,
/// topic 6 A), with the box ticked: ticked, its subthreads stop too; unticked, only its turn.
/// Without subthreads at work, Stop doesn't ask.
#[gpui::test]
fn stop_with_subthreads_at_work_asks_first(cx: &mut TestAppContext) {
    use std::cell::RefCell;

    let with_queued = |running: &[u64]| {
        let mut snapshot = subthreads_snapshot(running);
        let mut queued = snapshot
            .threads
            .iter()
            .find(|thread| thread.id == ThreadId(10))
            .cloned()
            .expect("subthread 10");
        queued.id = ThreadId(12);
        if let Some(task) = queued.task.as_mut() {
            task.queued = (!running.is_empty()).then(projects::QueuedStart::default);
        }
        snapshot.threads.push(queued);
        snapshot
    };
    let (view, cx) = open_parent(with_queued(&[10]), cx);
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            Some(Response::Ok)
        });
    });
    let confirms: Rc<RefCell<Vec<ConfirmRequest>>> = Rc::default();
    cx.update(|_, cx| {
        let confirms = confirms.clone();
        cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::Confirm(request) = event {
                confirms.borrow_mut().push(request.clone());
            }
        })
        .detach();
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| thread.set_working_for_test(true, cx));
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    let stops = |requests: &RefCell<Vec<Request>>| -> Vec<Request> {
        requests
            .borrow()
            .iter()
            .filter(|request| {
                matches!(
                    request,
                    Request::Cancel(_) | Request::CancelWithSubthreads(_)
                )
            })
            .cloned()
            .collect()
    };
    let parent = agentz_protocol::ConnectionId::Thread(ThreadId(2));

    let ask = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        confirms.borrow_mut().pop().expect("Stop asks first")
    };
    let confirm = ask(cx);
    assert!(stops(&requests).is_empty());
    assert_eq!(confirm.title.as_ref(), "Stop “Spawn some subthreads”?");
    assert_eq!(confirm.message.as_ref(), "Its turn stops now.");
    assert_eq!(confirm.confirm_label.as_ref(), "Stop");
    let check = confirm.check.clone().expect("the box");
    assert_eq!(check.label.as_ref(), "Also stop its 2 subthreads");
    assert_eq!(
        check.detail.as_ref().map(|detail| detail.as_ref()),
        Some("(1 running, 1 queued)")
    );
    assert!(check.ticked.get());
    cx.update(|window, cx| (confirm.on_confirm)(window, cx));
    cx.run_until_parked();
    assert_eq!(
        stops(&requests),
        vec![Request::CancelWithSubthreads(parent)]
    );

    // Unticked, only the turn stops.
    let confirm = ask(cx);
    confirm.check.as_ref().expect("the box").ticked.set(false);
    cx.update(|window, cx| (confirm.on_confirm)(window, cx));
    cx.run_until_parked();
    assert_eq!(stops(&requests).last(), Some(&Request::Cancel(parent)));

    // With every subthread ended, Stop stops at once.
    requests.borrow_mut().clear();
    let store = view.read_with(cx, |view, _| view.store.clone());
    store.update(cx, |store, cx| store.set_snapshot(with_queued(&[]), cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(confirms.borrow().is_empty());
    assert_eq!(stops(&requests), vec![Request::Cancel(parent)]);
}

/// A click on Stop stops the turn, as Escape does: the click mustn't take focus from the
/// composer, whose Cancel the button dispatches.
#[gpui::test]
fn a_click_on_stop_stops_the_turn(cx: &mut TestAppContext) {
    use std::cell::RefCell;

    let (view, cx) = open_parent(subthreads_snapshot(&[]), cx);
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            Some(Response::Ok)
        });
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| thread.set_working_for_test(true, cx));
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();

    let stop = cx.debug_bounds("stop-generation").expect("Stop");
    cx.simulate_click(stop.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let parent = agentz_protocol::ConnectionId::Thread(ThreadId(2));
    assert!(
        requests
            .borrow()
            .iter()
            .any(|request| *request == Request::Cancel(parent)),
        "{:?}",
        requests.borrow()
    );
}
