//! Tests of delegated subthreads in the parent's conversation: their shared cards, results,
//! where they belong and folded tasks.

use super::*;

/// The subthreads a thread started together share a card where it started them
/// (`design/small-and-wide`, topic 38 A): how many and how they stand, then a line each with
/// its mark, its title, what it does now or what came of it, and how long it ran; Stop while
/// it runs and Open show with the pointer on it. A click opens it as a tab beside the parent,
/// ⌘-click in the main view (`design/panels`, topic 7 A).
#[gpui::test]
fn subthreads_started_together_share_a_card(cx: &mut TestAppContext) {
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
                    "agentz___agentz_subthread_start_many",
                    r#"{"tasks": [{"task": "Look into it"}, {"task": "Test it"}]}"#,
                    r#"{"tasks": [{"threadId": 10, "childThreadId": 10},
                            {"threadId": 11, "childThreadId": 11}]}"#,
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
    assert_eq!(first.size.height, px(36.));
    for selector in ["subthread-count-1 working", "subthread-count-1 completed"] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector} is shown");
    }
    // The ended one shows its result's first line, as plain text.
    assert!(cx.debug_bounds("subthread-batch-line-11").is_some());
    assert!(cx.debug_bounds("subthread-batch-ran-10").is_some());
    // The one still at work has Stop; the one that ended doesn't. With the pointer on the row
    // its line keeps its height and place.
    hover("subthread-batch-row-10", cx);
    assert_eq!(cx.debug_bounds("subthread-batch-row-10"), Some(first));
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
    click("subthread-batch-title-11", cx);
    assert_eq!(*in_panel.borrow(), vec![ThreadId(11)]);
    assert!(opened.borrow().is_empty());
    hover("subthread-batch-row-11", cx);
    click_for_other_place("subthread-batch-open-11", cx);
    assert_eq!(*opened.borrow(), vec![ThreadId(11)]);
}

/// Opening a thread asked for the whole diff of every subthread it ever had. An ended one's
/// count comes with its task; the machine is asked of one that runs, and of an ended one the
/// user messaged since.
#[gpui::test]
fn only_what_an_ended_subthreads_task_doesnt_say_is_asked_for(cx: &mut TestAppContext) {
    fn task(snapshot: &mut ProjectsSnapshot, id: u64) -> &mut projects::Thread {
        snapshot
            .threads
            .iter_mut()
            .find(|thread| thread.id == ThreadId(id))
            .expect("the subthread")
    }
    let counted = Some(projects::TaskChanges {
        files: 2,
        additions: 12,
        deletions: 3,
    });
    let mut snapshot = subthreads_snapshot(&[10]);
    task(&mut snapshot, 11)
        .task
        .as_mut()
        .expect("a task")
        .changes = counted;
    // Without its subthreads yet, for the first ask to find an answer.
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.answer_for_test(move |request| match request {
            Request::ThreadChanges { .. } => Some(Response::ThreadChanges {
                changes: projects::TaskChanges::default(),
                base_ref: None,
            }),
            _ => None,
        });
    });
    let show = |snapshot: &ProjectsSnapshot, cx: &mut VisualTestContext| -> Vec<u64> {
        let store = client.read_with(cx, |client, _| client.projects().clone());
        store.update(cx, |store, cx| store.set_snapshot(snapshot.clone(), cx));
        cx.run_until_parked();
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .iter()
                .filter_map(|request| match request {
                    Request::ThreadChanges {
                        thread_id,
                        scope: DiffScope::All,
                    } => Some(thread_id.0),
                    _ => None,
                })
                .collect()
        })
    };
    let asked_here = |id: u64, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.subthread_changes.contains_key(&ThreadId(id))
        })
    };
    assert_eq!(show(&snapshot, cx), [10]);
    assert!(asked_here(10, cx));

    // Its end brings its last count, in place of the one it had while it ran.
    let outcome = task(&mut snapshot, 11)
        .task
        .as_ref()
        .expect("a task")
        .outcome
        .clone();
    let ended_at = outcome.as_ref().expect("an outcome").ended_at;
    let running = task(&mut snapshot, 10).task.as_mut().expect("a task");
    running.outcome = outcome;
    running.changes = counted;
    assert_eq!(show(&snapshot, cx), [10]);
    assert!(!asked_here(10, cx));

    task(&mut snapshot, 11).completed_at = Some(ended_at + Duration::from_secs(60));
    assert_eq!(show(&snapshot, cx), [10, 11]);
    assert!(asked_here(11, cx));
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
/// header counts "8 working · 1 done".
#[gpui::test]
fn a_card_of_many_subthreads_keeps_its_start_order(cx: &mut TestAppContext) {
    let with_states = |running_10: bool| {
        let mut snapshot = many_subthreads_snapshot(12..=18);
        for thread in &mut snapshot.threads {
            let Some(task) = thread.task.as_mut() else {
                continue;
            };
            if thread.id == ThreadId(10) && !running_10 {
                task.outcome = Some(projects::TaskOutcome {
                    summary_cut: false,
                    end: TaskEnd::Failed,
                    summary: None,
                    ended_at: SystemTime::UNIX_EPOCH + Duration::from_secs(1_095),
                });
            }
        }
        snapshot
    };
    let (view, cx) = open_in(with_states(true), 2, false, cx);
    let ids: Vec<u64> = [10, 11].into_iter().chain(12..=18).collect();
    let tasks: Vec<String> = ids.iter().map(|_| r#"{"task": "Do it"}"#.into()).collect();
    let results: Vec<String> = ids
        .iter()
        .map(|id| format!(r#"{{"threadId": {id}, "childThreadId": {id}}}"#))
        .collect();
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Delegate it".into()),
                mcp_call(
                    "agentz___agentz_subthread_start_many",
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
    assert!(cx.debug_bounds("subthread-count-8 working").is_some());
    assert!(cx.debug_bounds("subthread-batch-ran-11").is_some());
    hover("subthread-batch-row-10", cx);
    assert!(cx.debug_bounds("subthread-batch-stop-10").is_some());

    // 10 fails: it stays first, its Stop giving way to how it ended.
    let store = view.read_with(cx, |view, _| view.store.clone());
    store.update(cx, |store, cx| store.set_snapshot(with_states(false), cx));
    cx.run_until_parked();
    assert_eq!(tops(cx, &first_six), before);
    assert!(cx.debug_bounds("subthread-batch-stop-10").is_none());
    assert!(cx.debug_bounds("subthread-count-7 working").is_some());
    assert!(cx.debug_bounds("subthread-count-1 failed").is_some());

    click("subthread-batch-show-more-1", cx);
    assert!(cx.debug_bounds("subthread-batch-show-more-1").is_none());
    assert!(tops(cx, &ids).is_sorted());
}

/// 8 results that came together are 6 cards one under another, then "Show 2 more".
#[gpui::test]
fn many_results_show_6_then_more(cx: &mut TestAppContext) {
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
            "agentz___agentz_subthread_start",
            r#"{"task": "Look into it"}"#,
            &format!(r#"{{"threadId": {id}, "childThreadId": {id}}}"#),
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
/// (`design/small-and-wide`, topic 39 B), a small card each, one under another: never taller,
/// however long the result. A click opens the subthread, where the whole of it is, as a click
/// on its line in the card does.
#[gpui::test]
fn subthreads_results_show_where_they_came_back(cx: &mut TestAppContext) {
    let mut snapshot = subthreads_snapshot(&[]);
    for thread in &mut snapshot.threads {
        let Some(outcome) = thread.task.as_mut().and_then(|task| task.outcome.as_mut()) else {
            continue;
        };
        match thread.id {
            ThreadId(10) => outcome.end = TaskEnd::Failed,
            _ => {
                outcome.summary = Some(format!(
                    "All **green**. {}\n\n- One\n- Two\n- Three",
                    "The run took a while. ".repeat(40)
                ))
            }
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

    let height = cx
        .debug_bounds("task-result-1-11-card")
        .map(|card| card.size.height);
    click("task-result-1-11", cx);
    assert_eq!(*in_panel.borrow(), vec![ThreadId(11)]);
    click_for_other_place("task-result-1-11", cx);
    assert_eq!(*opened.borrow(), vec![ThreadId(11)]);
    assert_eq!(
        cx.debug_bounds("task-result-1-11-card")
            .map(|card| card.size.height),
        height,
        "nothing opened in the parent"
    );
    // One that left no message opens too.
    click("task-result-3-10", cx);
    assert_eq!(*in_panel.borrow(), vec![ThreadId(11), ThreadId(10)]);

    // It's as tall as one with a long message.
    let failed = cx.debug_bounds("task-result-3-10").expect("the failed one");
    let done = cx.debug_bounds("task-result-3-11").expect("the done one");
    assert!(failed.top() < done.top());
    assert_eq!(failed.size.height, done.size.height);
    assert!(done.size.height < px(64.), "{done:?}");
    // At any width.
    cx.simulate_resize(gpui::size(px(620.), px(900.)));
    cx.run_until_parked();
    let narrow = cx.debug_bounds("task-result-3-11").expect("the done one");
    assert_eq!(narrow.size.height, done.size.height);
    // At the largest text its two lines stay apart.
    cx.update(|window, _| {
        window.set_rem_size(px(24. * 16. / 14.));
        window.refresh();
    });
    cx.run_until_parked();
    let first = cx.debug_bounds("task-result-3-11-ran").expect("its state");
    let second = cx.debug_bounds("task-result-3-11-line").expect("its line");
    assert!(first.bottom() <= second.top(), "{first:?} {second:?}");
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
                     Use agentz_subthread_status with threadId 10 to read the result.\n\n\
                     Delegated task 11 (Test: run the delegation tests) [failed, 1m 2s]. Use \
                     agentz_subthread_status with threadId 11 to read the result."
                        .into(),
                ),
                Entry::AgentMessage("Both stopped.".into()),
            ],
            cx,
        );
    });
    cx.run_until_parked();

    assert!(cx.debug_bounds("task-result-1-10-Failed").is_some());
    assert!(cx.debug_bounds("task-result-1-10-Completed").is_none());
    assert!(cx.debug_bounds("task-result-3-10-Stopped").is_some());
    // The notice says how it ended then, not how it ended last.
    assert!(cx.debug_bounds("task-result-3-11-Failed").is_some());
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

/// An open subthread, in the thread's place, as t3code's subagent: its breadcrumb in the header (the
/// project, the parent, then the subthread, marked), with neither its state nor Stop, which
/// the composer has, "Subthread of · parent" at the top of the conversation, which opens the parent,
/// its task as the conversation's first message, folded, and a composer, as the user can
/// message it. The agent's own subagents are read-only: their conversation runs to the bottom.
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
        let (_, parent) = view.header_parent(cx).expect("the parent");
        assert_eq!(parent, ThreadId(2));
        assert_eq!(view.parent_title(cx).as_ref(), "Spawn some subthreads");
    });
    for selector in [
        "thread-lineage-crumbs",
        "thread-header-parent",
        "thread-header-child-title",
        "parent-divider",
        "folded-message-0",
        "stop-generation",
        "composer",
        "thread-header-child-kind-Subthread",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector} is shown");
    }
    for selector in [
        "read-only-bar",
        "thread-crumb-line",
        "subthread-mark-Working",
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
    // The task is under the divider, which opens the parent.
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
    assert!(cx.debug_bounds("stop-generation").is_none());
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

/// The header of a subthread's permission, which opens the subthread, answers the pointer as
/// the conversation's other clickable rows do.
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
        .debug_bounds("subthread-permission-header-0")
        .expect("the permission header");
    cx.simulate_mouse_move(
        gpui::point(px(-10.), px(-10.)),
        None,
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    let before = painted_hovers(cx, "subthread-permission-header-0");
    cx.simulate_mouse_move(header.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(painted_hovers(cx, "subthread-permission-header-0") > before);
}

/// Stop on a thread with subthreads running asks first (`design/planned-ui`, topic 6 A), with
/// the box ticked: ticked, its subthreads stop too; unticked, only its turn.
/// Without subthreads at work, Stop doesn't ask.
#[gpui::test]
fn stop_with_subthreads_at_work_asks_first(cx: &mut TestAppContext) {
    let (view, cx) = open_parent(subthreads_snapshot(&[10, 11]), cx);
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
    assert_eq!(check.detail, None);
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
    store.update(cx, |store, cx| {
        store.set_snapshot(subthreads_snapshot(&[]), cx)
    });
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

/// A message a connected app sent folds under the name the app gave itself, and a thread one
/// started says so.
#[gpui::test]
fn a_connected_apps_message_names_it(cx: &mut TestAppContext) {
    let app = |last: u8| -> projects::ConnectedAppId {
        serde_json::from_value(serde_json::json!(format!(
            "00000000-0000-0000-0000-00000000000{last}"
        )))
        .expect("an app's id")
    };
    let (id, other) = (app(7), app(8));
    let mut snapshot = snapshot(None);
    snapshot.connected_apps = vec![projects::ConnectedApp {
        id,
        name: "Claude Code".into(),
    }];
    let (view, cx) = open_in(snapshot, 2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Fix it".into()),
                Entry::UserMessage("Mine".into()),
            ],
            cx,
        );
        thread.update_state_for_test(
            |state| state.prompts_from_agents = vec![(0, projects::ThreadCreator::App(id))],
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("folded-message-0").is_some());
    assert!(cx.debug_bounds("folded-message-1").is_none());
    view.read_with(cx, |view, cx| {
        assert_eq!(view.message_sender(0, cx).as_deref(), Some("Claude Code"));
        let store = view.store.read(cx);
        assert_eq!(
            store.describe_creator(projects::ThreadCreator::App(id)),
            "Claude Code, a connected app"
        );
        assert_eq!(
            store.describe_creator(projects::ThreadCreator::App(other)),
            "a connected app"
        );
    });
}
