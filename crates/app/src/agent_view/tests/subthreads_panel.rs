//! Tests of where subthreads open and how their family shows (`design/composer-subthreads`,
//! topics 7 A and 8 A; `design/panels`, topic 7 A): a tab beside the parent, the panel's
//! groups of subthreads with the rows of `design/small-and-wide`, topic 41 B, and the latest
//! line of one at work.

use super::*;

/// Thread 2's subthreads: 10 running with a child 14, its child 15, its child 16 and its child
/// 17, four levels down; 11 done; and 19, the agent's own subagent at work.
fn family_snapshot() -> ProjectsSnapshot {
    let mut snapshot = subthreads_snapshot(&[10]);
    // The finished one's parent still works, so it starts at Previous agents' top level.
    if let Some(task) = snapshot
        .threads
        .iter_mut()
        .find(|thread| thread.id == ThreadId(11))
        .and_then(|thread| thread.task.as_mut())
    {
        task.parent = ThreadId(10);
    }
    let running = snapshot
        .threads
        .iter()
        .find(|thread| thread.id == ThreadId(10))
        .cloned()
        .expect("subthread 10");
    for (id, parent, own) in [
        (14, 10, false),
        (15, 14, false),
        (16, 15, false),
        (17, 16, false),
        (19, 2, true),
    ] {
        let mut copy = running.clone();
        copy.id = ThreadId(id);
        copy.title = format!("Task {id}");
        if let Some(task) = copy.task.as_mut() {
            task.parent = ThreadId(parent);
            task.agent_session = own.then(|| "its-agents-session".to_string());
        }
        snapshot.threads.push(copy);
    }
    snapshot
}

/// The top of what `selector` names.
fn top(selector: impl Into<String>, cx: &mut VisualTestContext) -> gpui::Pixels {
    let selector = selector.into().leak();
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"))
        .top()
}

fn row_tops(ids: &[u64], cx: &mut VisualTestContext) -> Vec<gpui::Pixels> {
    ids.iter()
        .map(|id| top(format!("inspector-subthread-{id}"), cx))
        .collect()
}

/// The subthreads at work are under Working, and the ended fold under Previous agents, the agent's
/// own subagents too. One line each; within a group each child is under its parent, up to three
/// levels in.
#[gpui::test]
fn the_panel_groups_working_and_ended_subthreads(cx: &mut TestAppContext) {
    let (view, cx) = open_parent(family_snapshot(), cx);
    cx.simulate_resize(gpui::size(px(1440.), px(1000.)));
    cx.run_until_parked();
    let running = [10, 14, 15, 16, 17, 19];
    let tops = row_tops(&running, cx);
    assert!(
        tops.windows(2).all(|pair| pair[1] - pair[0] == px(28.)),
        "one line each: {tops:?}"
    );
    let order = [
        top("inspector-heading-Working", cx),
        tops[0],
        tops[5],
        top("inspector-previous", cx),
    ];
    assert!(order.is_sorted(), "{order:?}");
    assert!(cx.debug_bounds("subthread-count-6 working").is_some());
    let left = |id: u64, cx: &mut VisualTestContext| {
        cx.debug_bounds(format!("inspector-title-{id}").leak())
            .unwrap_or_else(|| panic!("{id}'s title is shown"))
            .left()
    };
    let lefts: Vec<_> = [10, 14, 15, 16]
        .into_iter()
        .map(|id| left(id, cx))
        .collect();
    assert!(lefts.windows(2).all(|pair| pair[0] < pair[1]), "{lefts:?}");
    // Deeper than three levels, it indents no further.
    assert_eq!(left(17, cx), left(16, cx));
    assert!(cx.debug_bounds("inspector-subagent-19").is_some());
    assert!(cx.debug_bounds("inspector-subagent-10").is_none());

    // Previous agents is folded until it's opened; there an ended child of a running parent
    // starts at the group's top level.
    assert!(cx.debug_bounds("inspector-subthread-11").is_none());
    assert!(cx.debug_bounds("inspector-previous-1").is_some());
    click_on("inspector-previous", cx);
    assert_eq!(left(11, cx), left(10, cx));
    assert!(top("inspector-subthread-11", cx) > top("inspector-previous", cx));
    assert_eq!(row_tops(&running, cx), tops);

    // One that started others folds, and says how many it hides.
    click_on("inspector-fold-10", cx);
    assert!(cx.debug_bounds("inspector-subthread-14").is_none());
    assert!(cx.debug_bounds("inspector-folded-10").is_some());
    click_on("inspector-fold-10", cx);
    assert_eq!(row_tops(&running, cx), tops);

    // The agent's own subagent stays once it ends, and one that failed says why.
    let mut later = family_snapshot();
    for thread in &mut later.threads {
        if let 17 | 19 = thread.id.0
            && let Some(task) = thread.task.as_mut()
        {
            thread.failure = (thread.id.0 == 17).then_some(projects::TurnFailure::ConnectionLost);
            task.outcome = Some(projects::TaskOutcome {
                summary_cut: false,
                end: TaskEnd::Failed,
                summary: None,
                ended_at: crate::clock::now(),
            });
        }
    }
    let store = view.read_with(cx, |view, _| view.store.clone());
    store.update(cx, |store, cx| store.set_snapshot(later, cx));
    cx.run_until_parked();
    let previous = top("inspector-previous", cx);
    for selector in [
        "inspector-trailing-17-Connection lost",
        "inspector-trailing-19-Turn failed",
        "inspector-subagent-19",
    ] {
        assert!(top(selector, cx) > previous, "{selector} is under it");
    }
    assert_eq!(row_tops(&running[..4], cx), tops[..4]);
}

/// Working keeps the order the subthreads started, oldest first.
#[gpui::test]
fn working_is_in_start_order(cx: &mut TestAppContext) {
    let now = crate::clock::now();
    let minutes_ago = |minutes: u64| now - Duration::from_secs(minutes * 60);
    let mut snapshot = subthreads_snapshot(&[10]);
    for thread in &mut snapshot.threads {
        if thread.id == ThreadId(10) {
            thread.created_at = Some(minutes_ago(10));
        }
    }
    let running = snapshot
        .threads
        .iter()
        .find(|thread| thread.id == ThreadId(10))
        .cloned()
        .expect("subthread 10");
    for (id, created) in [(14, 20), (15, 2)] {
        let mut copy = running.clone();
        copy.id = ThreadId(id);
        copy.created_at = Some(minutes_ago(created));
        snapshot.threads.push(copy);
    }
    let (_view, cx) = open_parent(snapshot, cx);
    cx.simulate_resize(gpui::size(px(1440.), px(900.)));
    cx.run_until_parked();
    let tops = row_tops(&[14, 10, 15], cx);
    assert!(tops.is_sorted(), "{tops:?}");
}

/// A subthread says which of the two it needs, a yes or an answer, and together they need the
/// user.
#[gpui::test]
fn a_subthread_says_what_it_waits_for(cx: &mut TestAppContext) {
    let mut snapshot = family_snapshot();
    snapshot.blocked_threads.push(ThreadId(14));
    snapshot.awaiting_input_threads.push(ThreadId(16));
    let (_view, cx) = open_parent(snapshot, cx);
    cx.simulate_resize(gpui::size(px(1440.), px(1000.)));
    cx.run_until_parked();
    for selector in [
        "inspector-trailing-14-Pending approval",
        "inspector-trailing-16-Awaiting input",
        "subthread-count-2 need you",
        "subthread-count-4 working",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector} is shown");
    }
}

/// A chat's row says how it stands in its card's words, and one at rest when it last did
/// something. One that waits on its background work goes on by itself, but isn't at work.
#[gpui::test]
fn a_chats_row_says_how_it_stands(cx: &mut TestAppContext) {
    let mut snapshot = subthreads_snapshot(&[]);
    for id in 21..=24 {
        let mut chat = thread(id, Some("side"));
        chat.last_activity_at = Some(crate::clock::now() - Duration::from_secs(3 * 60 * 60));
        chat.subchat = Some(projects::Subchat {
            parent: ThreadId(2),
            entries: 1,
        });
        snapshot.threads.push(chat);
    }
    snapshot.working_threads.push(ThreadId(21));
    snapshot.waiting_threads.push(ThreadId(22));
    snapshot.blocked_threads.push(ThreadId(23));
    let (_view, cx) = open_parent(snapshot, cx);
    cx.simulate_resize(gpui::size(px(1440.), px(1000.)));
    cx.run_until_parked();
    for selector in [
        "inspector-heading-Chats · 1 working",
        "inspector-trailing-21-Working",
        "inspector-trailing-22-Waiting",
        "inspector-trailing-23-Pending approval",
        "inspector-trailing-24-3h",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector} is shown");
    }
}

/// A row's Stop takes the time's place with the pointer on it, and the row stays as it is.
#[gpui::test]
fn a_tree_rows_stop_shows_on_hover(cx: &mut TestAppContext) {
    let (view, cx) = open_parent(family_snapshot(), cx);
    cx.simulate_resize(gpui::size(px(1440.), px(1000.)));
    cx.run_until_parked();
    let requests = record_requests(&view, cx);
    let row = cx.debug_bounds("inspector-subthread-14");
    hover("inspector-subthread-14", cx);
    assert_eq!(cx.debug_bounds("inspector-subthread-14"), row);
    click_on("inspector-subthread-stop-14", cx);
    assert!(
        requests
            .borrow()
            .contains(&Request::Cancel(agentz_protocol::ConnectionId::Thread(
                ThreadId(14)
            )))
    );
    // One of the agent's own only when its agent lets it be stopped.
    assert!(cx.debug_bounds("inspector-subthread-stop-19").is_none());
}

/// Previous agents has the newest first, six of them and then twelve more a click.
#[gpui::test]
fn previous_agents_show_a_page_at_a_time(cx: &mut TestAppContext) {
    let mut snapshot = subthreads_snapshot(&[10]);
    let done = snapshot
        .threads
        .iter()
        .find(|thread| thread.id == ThreadId(11))
        .cloned()
        .expect("subthread 11");
    for id in 12..=39 {
        let mut copy = done.clone();
        copy.id = ThreadId(id);
        snapshot.threads.push(copy);
    }
    let (_view, cx) = open_parent(snapshot, cx);
    cx.simulate_resize(gpui::size(px(1440.), px(1200.)));
    cx.run_until_parked();
    click_on("inspector-previous", cx);
    let tops = row_tops(&[39, 38, 37, 36, 35, 34], cx);
    assert!(tops.is_sorted(), "{tops:?}");
    assert!(cx.debug_bounds("inspector-subthread-33").is_none());
    click_on("inspector-previous-more", cx);
    assert!(cx.debug_bounds("inspector-subthread-22").is_some());
    assert!(cx.debug_bounds("inspector-subthread-21").is_none());
}

/// An ended subthread that works again is back among the working ones, as one that never
/// ended: its row, their count and its state.
#[gpui::test]
fn a_subthread_at_work_again_is_working(cx: &mut TestAppContext) {
    let mut snapshot = subthreads_snapshot(&[]);
    snapshot.working_threads.push(ThreadId(10));
    let (view, cx) = open_parent(snapshot, cx);
    cx.simulate_resize(gpui::size(px(1300.), px(800.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("inspector-subthread-10").is_some());
    assert!(cx.debug_bounds("subthread-count-1 working").is_some());
    let store = view.read_with(cx, |view, _| view.store.clone());
    store.read_with(cx, |store, _| {
        let thread = store.thread(ThreadId(10)).expect("the subthread");
        assert_eq!(
            crate::subthread_state::SubthreadState::of(store, thread),
            Some(crate::subthread_state::SubthreadState::Working)
        );
    });
}

/// One that asks to be allowed a step and one that asks a question have each its status's mark,
/// as a thread's tab has, and count together as needing the user.
#[gpui::test]
fn a_subthreads_mark_says_what_it_needs(cx: &mut TestAppContext) {
    let mut snapshot = subthreads_snapshot(&[10, 11]);
    snapshot.blocked_threads.push(ThreadId(10));
    snapshot.awaiting_input_threads.push(ThreadId(11));
    let (_view, cx) = open_parent(snapshot, cx);
    cx.simulate_resize(gpui::size(px(1300.), px(800.)));
    cx.run_until_parked();
    let approval = top("subthread-mark-PendingApproval", cx);
    let question = top("subthread-mark-AwaitingInput", cx);
    let rows = row_tops(&[10, 11], cx);
    assert!(rows[0] < approval && approval < rows[1] && rows[1] < question);
    assert!(cx.debug_bounds("subthread-count-2 need you").is_some());
}

/// In a narrow column a long parent's title gives way, so the pill that opens it stays inside.
#[gpui::test]
fn the_parents_pill_fits_a_narrow_column(cx: &mut TestAppContext) {
    let mut snapshot = subthreads_snapshot(&[10]);
    if let Some(parent) = snapshot.threads.iter_mut().find(|thread| thread.id.0 == 2) {
        parent.title = "Checkout page with a pay button and every way to pay".into();
    }
    let (view, cx) = open_in(snapshot, 10, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Look into it".into())], cx)
    });
    view.update(cx, |view, cx| view.show_in_panel_tab(cx));
    let width = 292.;
    cx.update(|window, cx| window.replace_root(cx, |_, _| Column { view, width }));
    cx.run_until_parked();
    let divider = cx.debug_bounds("parent-divider").expect("the divider");
    let pill = cx.debug_bounds("parent-divider-pill").expect("the pill");
    assert!(divider.right() <= px(width), "{divider:?}");
    assert!(pill.right() <= divider.right() - px(20.), "{pill:?}");
}

/// A subthread open in the thread's place lists its parent, then only its own subthreads: not itself,
/// its ancestors or siblings, or the top-level thread's other children.
#[gpui::test]
fn a_subthreads_lineage_shows_only_its_own_subthreads(cx: &mut TestAppContext) {
    let (_view, cx) = open_in(family_snapshot(), 15, false, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(1000.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("inspector-previous").is_none());
    let order = [
        top("inspector-parent", cx),
        top("inspector-subthread-16", cx),
        top("inspector-subthread-17", cx),
    ];
    assert!(order.is_sorted(), "{order:?}");
    for selector in [
        "inspector-subthread-10",
        "inspector-subthread-11",
        "inspector-subthread-14",
        "inspector-subthread-15",
        "inspector-subthread-19",
    ] {
        assert!(cx.debug_bounds(selector).is_none(), "{selector} is hidden");
    }
}

/// A click opens the subthread where the shell opens things, a tab beside its parent while the
/// side panel is open (`design/panels`, topic 7 A); ⌘-click opens it in its parent's place.
#[gpui::test]
fn a_subthread_opens_as_a_tab_beside_its_parent(cx: &mut TestAppContext) {
    let (view, cx) = open_parent(subthreads_snapshot(&[10]), cx);
    cx.simulate_resize(gpui::size(px(1300.), px(800.)));
    cx.run_until_parked();
    let opened = opened_threads(&view, cx);
    let in_panel = opened_in_panel(&view, cx);

    click_on("inspector-previous", cx);
    click_on("inspector-subthread-11", cx);
    assert!(opened.borrow().is_empty());
    assert_eq!(*in_panel.borrow(), vec![ThreadId(11)]);
    // The thread panel stays: the tab opens beside the whole view.
    assert!(cx.debug_bounds("thread-inspector").is_some());
    click_for_other_place("inspector-subthread-11", cx);
    assert_eq!(*opened.borrow(), vec![ThreadId(11)]);
}

/// The card of subthreads started together says what one at work does now, on its line
/// (`design/small-and-wide`, topic 38 A).
#[gpui::test]
fn a_cards_row_shows_its_latest_line(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 2, false, cx);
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
            ],
            cx,
        )
    });
    cx.run_until_parked();
    let client = view.read_with(cx, |view, _| view.client.clone());
    let subthread = cx.update(|_, cx| AgentThread::shared(&client, ThreadId(10), cx));
    subthread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Look into it".into()),
                Entry::AgentMessage("Moving the autocomplete into its own chunk…".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    let row = cx
        .debug_bounds("subthread-batch-row-10")
        .expect("the running row");
    let line = cx
        .debug_bounds("subthread-batch-line-10")
        .expect("its latest line");
    assert!(row.contains(&line.center()));
    assert_eq!(row.size.height, px(36.));
}

/// Clicking a hovered lineage row (subthread or parent) or leaving a kept view clears its
/// hover card so it isn't stuck on screen when returning to the thread.
#[gpui::test]
fn clicking_or_hiding_a_hovered_lineage_row_clears_its_card(cx: &mut TestAppContext) {
    let (view, cx) = open_parent(subthreads_snapshot(&[10]), cx);
    cx.simulate_resize(gpui::size(px(1300.), px(800.)));
    cx.run_until_parked();

    let row = cx
        .debug_bounds("inspector-subthread-10")
        .expect("the running subthread row");
    cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
    cx.executor().advance_clock(crate::sidebar::DETAILS_DELAY);
    cx.run_until_parked();
    assert!(cx.debug_bounds("inspector-lineage-card").is_some());

    // Clicking opens the subthread as a tab and dismisses the hover card.
    click_on("inspector-subthread-10", cx);
    assert!(cx.debug_bounds("inspector-lineage-card").is_none());

    // Leaving a kept view while a card is shown (or pending) also clears it.
    cx.simulate_mouse_move(gpui::point(px(1.), px(1.)), None, gpui::Modifiers::none());
    cx.run_until_parked();
    let row = cx
        .debug_bounds("inspector-subthread-10")
        .expect("the running subthread row");
    cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
    cx.executor().advance_clock(crate::sidebar::DETAILS_DELAY);
    cx.run_until_parked();
    assert!(cx.debug_bounds("inspector-lineage-card").is_some());

    view.update(cx, |view, cx| view.set_kept(true, cx));
    view.update(cx, |view, cx| view.set_kept(false, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("inspector-lineage-card").is_none());
}
