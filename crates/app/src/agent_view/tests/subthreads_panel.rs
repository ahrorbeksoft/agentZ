//! Tests of where subthreads open and how their family shows (`design/composer-subthreads`,
//! topics 6 C, 7 A and 8 A): the side panel beside the parent, the panel's tree, and the
//! latest line of a subthread at work.

use super::*;
use crate::app_settings::{AppSettingsStore, SubthreadOpenTarget};

/// Thread 2's subthreads: 10 running with a child 14, its child 15, its child 16 and its child
/// 17, four levels down; 11 done; 18 waiting its turn; and 19, the agent's own subagent at work.
fn family_snapshot() -> ProjectsSnapshot {
    let mut snapshot = subthreads_snapshot(&[10]);
    let running = snapshot
        .threads
        .iter()
        .find(|thread| thread.id == ThreadId(10))
        .cloned()
        .expect("subthread 10");
    for (id, parent, queued, own) in [
        (14, 10, false, false),
        (15, 14, false, false),
        (16, 15, false, false),
        (17, 16, false, false),
        (18, 2, true, false),
        (19, 2, false, true),
    ] {
        let mut copy = running.clone();
        copy.id = ThreadId(id);
        copy.title = format!("Task {id}");
        if let Some(task) = copy.task.as_mut() {
            task.parent = ThreadId(parent);
            task.queued = queued.then(projects::QueuedStart::default);
            task.agent_session = own.then(|| "its-agents-session".to_string());
        }
        snapshot.threads.push(copy);
    }
    snapshot
}

/// t3code's `ThreadSubagentsPanel`: one tree, each child indented under its parent up to
/// three levels, those at work first, the finished after; each row's time or state, the
/// latest line of one at work, Subagent on the agent's own, and a dot on the one open.
#[gpui::test]
fn the_lineage_is_one_tree(cx: &mut TestAppContext) {
    let (view, cx) = open_parent(family_snapshot(), cx);
    cx.simulate_resize(gpui::size(px(1200.), px(1000.)));
    cx.run_until_parked();
    // Six rows show, then the rest a click.
    assert!(cx.debug_bounds("inspector-subthread-18").is_none());
    click_on("inspector-tree-more", cx);

    assert!(
        cx.debug_bounds("inspector-heading-Lineage · 6 running · 1 queued")
            .is_some()
    );
    let top = |id: u64, cx: &mut VisualTestContext| {
        cx.debug_bounds(format!("inspector-subthread-{id}").leak())
            .unwrap_or_else(|| panic!("{id} is shown"))
            .top()
    };
    let order: Vec<_> = [10, 14, 15, 16, 17, 19, 18, 11]
        .into_iter()
        .map(|id| top(id, cx))
        .collect();
    assert!(order.is_sorted(), "{order:?}");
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
    assert_eq!(left(11, cx), left(10, cx));
    for selector in [
        "inspector-trailing-18-Queued",
        "inspector-trailing-11-Done · 2m",
        "inspector-subagent-19",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector} is shown");
    }
    assert!(cx.debug_bounds("inspector-subagent-10").is_none());

    // One at work shows its latest line.
    let client = view.read_with(cx, |view, _| view.client.clone());
    let subthread = cx.update(|_, cx| AgentThread::shared(&client, ThreadId(15), cx));
    subthread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Look into it".into()),
                Entry::AgentMessage("Measuring.\n\nRunning source-map-explorer".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("inspector-line-15").is_some());
    assert!(cx.debug_bounds("inspector-open-10").is_none());
}

/// A subthread open full screen lists its whole family, from the top, with a dot on itself.
#[gpui::test]
fn a_subthreads_lineage_marks_it_open(cx: &mut TestAppContext) {
    let (_view, cx) = open_in(family_snapshot(), 15, false, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(1000.)));
    cx.run_until_parked();
    for selector in [
        "inspector-parent",
        "inspector-subthread-10",
        "inspector-subthread-15",
        "inspector-open-15",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector} is shown");
    }
    assert!(cx.debug_bounds("inspector-open-10").is_none());
}

/// Settings › Subthreads › Where they open (t3code's `sideThreadOpenTarget`): a click opens
/// the subthread in the side panel, in the thread panel's place, with its title, time, Open
/// Full Screen and ×, its conversation and its composer; ⌘-click opens it in the main view.
/// With Main view picked, it's the other way round.
#[gpui::test]
fn a_subthread_opens_beside_its_parent(cx: &mut TestAppContext) {
    let (view, cx) = open_parent(subthreads_snapshot(&[10]), cx);
    cx.simulate_resize(gpui::size(px(1300.), px(800.)));
    cx.run_until_parked();
    let opened = opened_threads(&view, cx);
    let conversation = cx
        .debug_bounds("agent-conversation")
        .expect("the conversation");

    click_on("inspector-subthread-11", cx);
    assert!(opened.borrow().is_empty());
    let side = cx.debug_bounds("side-thread").expect("the side panel");
    assert!(cx.debug_bounds("thread-inspector").is_none());
    for selector in [
        "side-thread-header",
        "side-thread-time-Done · 2m",
        "side-thread-full-screen",
        "side-thread-close",
    ] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        assert!(
            side.contains(&bounds.center()),
            "{selector} is in the panel"
        );
    }
    // It's the subthread's own view, which takes messages, without a header or panel.
    view.read_with(cx, |view, cx| {
        let side = view.side_thread.as_ref().expect("the side thread");
        let side_view = side.view.read(cx);
        assert!(side_view.is_in_pane && side_view.inspector.is_none());
        assert!(side_view.takes_messages(cx));
    });
    // It takes the panel's place at the right, and the parent's conversation the rest.
    assert_eq!(side.size.width, px(400.));
    assert!(side.left() >= conversation.right() - px(280.) - px(400.));
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.side_thread.as_ref().map(|side| side.thread_id),
            Some(ThreadId(11))
        )
    });

    // × gives the panel back; Open Full Screen opens it in the main view.
    click_on("side-thread-close", cx);
    assert!(cx.debug_bounds("side-thread").is_none());
    assert!(cx.debug_bounds("thread-inspector").is_some());
    click_on("inspector-subthread-11", cx);
    click_on("side-thread-full-screen", cx);
    assert_eq!(*opened.borrow(), vec![ThreadId(11)]);
    assert!(cx.debug_bounds("side-thread").is_none());

    // With Main view picked, a click opens it there and ⌘-click beside the parent.
    cx.update(|_, cx| {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| settings.subthread_open_target = SubthreadOpenTarget::MainView,
                cx,
            )
        })
    });
    cx.run_until_parked();
    click_on("inspector-subthread-10", cx);
    assert_eq!(*opened.borrow(), vec![ThreadId(11), ThreadId(10)]);
    click_for_other_place("inspector-subthread-10", cx);
    assert!(cx.debug_bounds("side-thread").is_some());
    assert_eq!(opened.borrow().len(), 2);
}

/// The card of subthreads started together shows the latest line of one at work, under its
/// title (`design/composer-subthreads`, topic 8 A).
#[gpui::test]
fn a_cards_row_shows_its_latest_line(cx: &mut TestAppContext) {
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
    assert!(cx.debug_bounds("subthread-batch-line-10").is_none());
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
}
