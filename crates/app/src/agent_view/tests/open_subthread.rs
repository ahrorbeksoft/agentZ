//! Tests of an open subthread (`design/small-and-wide`, topic 42 A): its breadcrumb's state,
//! time and Stop, its task on a line, and its result with the files it changed over its work.

use super::*;

/// [`subthreads_snapshot`] with 10 done, with a result of several lines and two files changed.
fn done_snapshot() -> ProjectsSnapshot {
    let mut snapshot = subthreads_snapshot(&[]);
    if let Some(task) = snapshot
        .threads
        .iter_mut()
        .find(|thread| thread.id == ThreadId(10))
        .and_then(|thread| thread.task.as_mut())
    {
        task.changes = Some(projects::TaskChanges {
            files: 2,
            additions: 6,
            deletions: 2,
        });
        if let Some(outcome) = task.outcome.as_mut() {
            outcome.summary = Some("Added **nine** tests; all pass.\n\n- The cart\n- Pay".into());
        }
    }
    snapshot
}

fn work(steps: usize) -> Vec<Entry> {
    [Entry::UserMessage(
        "## Write **tests** for the checkout\n\nUse the fixtures we have.\n\nDon't change the page."
            .into(),
    )]
    .into_iter()
    .chain((0..steps).map(|step| Entry::AgentMessage(format!("Step {step}"))))
    .collect()
}

fn set_work(view: &Entity<AgentView>, steps: usize, cx: &mut VisualTestContext) {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(work(steps), cx);
        thread.set_status_for_test(ConnectionStatus::Ready, cx);
    });
    cx.run_until_parked();
}

fn bounds(selector: &'static str, cx: &mut VisualTestContext) -> gpui::Bounds<gpui::Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"))
}

/// The view in a column of a wide window, as a panel's tab is: a window this narrow by itself
/// is a phone's.
struct Column {
    view: Entity<AgentView>,
    width: f32,
}

impl Render for Column {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().h_full().w(px(self.width)).child(self.view.clone())
    }
}

/// The task is one line under the header, in plain text, that opens to the whole task, and no
/// message of the conversation's.
#[gpui::test]
fn the_task_is_a_line_that_opens(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 10, false, cx);
    set_work(&view, 2, cx);
    let line = bounds("subthread-task-line", cx);
    assert_eq!(line.size.height, px(32.));
    assert!(line.bottom() <= bounds("agent-conversation", cx).top());
    assert!(cx.debug_bounds("subthread-task-body").is_none());
    assert!(cx.debug_bounds("folded-message-0").is_none());

    // The line answers the pointer over its whole width.
    cx.simulate_mouse_move(
        gpui::point(px(-10.), px(-10.)),
        None,
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    let before = painted_hovers(cx, "subthread-task-line");
    hover("subthread-task-line", cx);
    assert!(painted_hovers(cx, "subthread-task-line") > before);

    click_on("subthread-task-line", cx);
    let body = bounds("subthread-task-body", cx);
    assert!(body.top() >= line.bottom());
    assert!(body.size.height > line.size.height);
    assert_eq!(bounds("subthread-task-line", cx), line);
    click_on("subthread-task-line", cx);
    assert!(cx.debug_bounds("subthread-task-body").is_none());
}

/// While the message that brought the task isn't fetched, the line asks the server for it.
#[gpui::test]
fn a_long_subthreads_task_is_fetched_for_its_line(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::TaskDetails(threads) => Some(Response::TaskDetails(
                threads
                    .iter()
                    .map(|thread| {
                        let details = agentz_protocol::TaskDetails {
                            prompt: "Look into it".into(),
                            summary: None,
                        };
                        (*thread, details)
                    })
                    .collect(),
            )),
            _ => None,
        })
    });
    let store = view.read_with(cx, |view, _| view.store.clone());
    store.update(cx, |store, cx| store.fetch_task_prompt(ThreadId(10), cx));
    cx.run_until_parked();
    store.read_with(cx, |store, _| {
        assert_eq!(store.task_prompt(ThreadId(10)), Some("Look into it"));
    });
}

/// Once done, the result comes over the work, with its files under it in a narrow
/// conversation and beside it in a wide one, and the conversation opens at it.
#[gpui::test]
fn an_ended_subthread_opens_at_its_result(cx: &mut TestAppContext) {
    let (view, cx) = open_in(done_snapshot(), 10, false, cx);
    set_work(&view, 60, cx);
    let result = bounds("subthread-result-Done", cx);
    assert!(bounds("subthread-task", cx).bottom() <= result.top());
    assert!(result.bottom() <= bounds("parent-divider", cx).top());
    assert!(cx.debug_bounds("subthread-state-Done").is_some());
    assert!(cx.debug_bounds("subthread-stop").is_none());
    // Rows hold the files' place until the server says which.
    let place = bounds("subthread-result-file-1", cx);
    view.update(cx, |view, cx| {
        view.changed_files_for_test(&["tests/checkout.test.tsx", "tests/fixtures/cart.ts"], cx)
    });
    cx.run_until_parked();
    assert_eq!(bounds("subthread-result-file-1", cx), place);
    assert_eq!(bounds("subthread-result-Done", cx), result);

    for (width, place, other) in [
        (1440., "beside", "under"),
        (3440., "beside", "under"),
        (560., "under", "beside"),
    ] {
        cx.simulate_resize(gpui::size(px(width), px(900.)));
        cx.run_until_parked();
        let shown = format!("subthread-result-files-{place}").leak();
        let hidden = format!("subthread-result-files-{other}").leak();
        let files = bounds(shown, cx);
        assert!(cx.debug_bounds(hidden).is_none(), "at {width}");
        let text = bounds("subthread-result-text", cx);
        if place == "beside" {
            assert!(text.right() <= files.left(), "at {width}");
        } else {
            assert!(text.bottom() <= files.top(), "at {width}");
        }
        let card = bounds("subthread-result-Done", cx);
        assert!(card.right() >= files.right(), "at {width}");
    }
}

/// Changes opens everything the subthread changed.
#[gpui::test]
fn a_results_changes_open(cx: &mut TestAppContext) {
    let (view, cx) = open_in(done_snapshot(), 10, false, cx);
    set_work(&view, 2, cx);
    let opened: Rc<std::cell::Cell<bool>> = Rc::default();
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            if matches!(event, AgentViewEvent::OpenChanges) {
                opened.set(true);
            }
        })
        .detach();
    });
    click_on("subthread-result-changes", cx);
    assert!(opened.get());
}

/// A running subthread is followed at its end; as it ends there, its result comes in over the
/// work and what's read stays where it is.
#[gpui::test]
fn a_result_coming_in_moves_nothing_in_view(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 10, false, cx);
    set_work(&view, 60, cx);
    assert!(cx.debug_bounds("subthread-state-Working").is_some());
    assert!(cx.debug_bounds("subthread-stop").is_some());
    let last_row = view.read_with(cx, |view, _| view.entry_row(60));
    let last = format!("conversation-row-{last_row}").leak();
    let before = bounds(last, cx);
    let store = view.read_with(cx, |view, _| view.store.clone());
    store.update(cx, |store, cx| store.set_snapshot(done_snapshot(), cx));
    cx.run_until_parked();
    settle_motion(cx);
    assert!(cx.debug_bounds("subthread-state-Done").is_some());
    assert_eq!(bounds(last, cx), before);
    assert!(view.read_with(cx, |view, _| view.shows_result()));
    // Sent more work, it has no result until it ends again.
    let mut again = done_snapshot();
    again.working_threads.push(ThreadId(10));
    store.update(cx, |store, cx| store.set_snapshot(again, cx));
    cx.run_until_parked();
    assert!(!view.read_with(cx, |view, _| view.shows_result()));
}

/// The work under the result is fetched whole, and the result stays where it is as it comes.
#[gpui::test]
fn older_work_comes_in_under_the_result(cx: &mut TestAppContext) {
    let (view, cx) = open_in(done_snapshot(), 10, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    let all = work(200);
    client.update(cx, |client, _| {
        let all = all.clone();
        client.answer_for_test(move |request| match request {
            Request::ThreadEntries { before, from, .. } => {
                let start = from.unwrap_or_else(|| before.saturating_sub(40));
                Some(Response::ThreadEntries(
                    agentz_protocol::thread::EntryPage {
                        start,
                        entries: all[start..*before].to_vec(),
                        elided: Vec::new(),
                        turns: Vec::new(),
                        revision: 0,
                    },
                ))
            }
            _ => None,
        })
    });
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(all.clone(), cx);
        thread.hold_from_for_test(150, Vec::new(), Vec::new());
        cx.notify();
    });
    cx.run_until_parked();
    let result = bounds("subthread-result-Done", cx);
    assert_eq!(thread.read_with(cx, |thread, _| thread.first_loaded()), 0);
    assert!(result.top() < bounds("agent-conversation", cx).center().y);
    assert_eq!(
        view.read_with(cx, |view, _| view.list_state.logical_scroll_top().item_ix),
        0
    );
}

/// In a tab, which has no header, the breadcrumb is a line over the conversation, at the
/// panel's width too: the parent, which a click goes to, the state and Stop.
#[gpui::test]
fn a_tab_has_the_breadcrumb_as_a_line(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 10, false, cx);
    set_work(&view, 2, cx);
    view.update(cx, |view, cx| view.show_in_panel_tab(cx));
    let requests = record_requests(&view, cx);
    for width in [460., 900.] {
        let view = view.clone();
        cx.update(|window, cx| window.replace_root(cx, |_, _| Column { view, width }));
        cx.run_until_parked();
        let line = bounds("subthread-crumb-line", cx);
        assert_eq!(line.size.width, px(width));
        assert_eq!(line.size.height, px(34.));
        assert!(line.bottom() <= bounds("subthread-task-line", cx).top());
        let (parent, title) = (
            bounds("thread-header-parent", cx),
            bounds("thread-header-child-title", cx),
        );
        let (state, stop) = (
            bounds("subthread-state-Working", cx),
            bounds("subthread-stop", cx),
        );
        assert!(parent.right() <= title.left(), "at {width}");
        assert!(title.right() <= state.left(), "at {width}");
        assert!(state.right() <= stop.left(), "at {width}");
        assert!(stop.right() <= line.right(), "at {width}");
    }
    let opened = opened_threads(&view, cx);
    click_on("thread-header-parent", cx);
    assert_eq!(*opened.borrow(), vec![ThreadId(2)]);
    click_on("subthread-stop", cx);
    assert!(
        requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::Cancel(_)))
    );
}

/// The main header keeps its breadcrumb, with the mark, the state and Stop, whole at a small
/// window's width too.
#[gpui::test]
fn the_header_has_the_state(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 10, false, cx);
    set_work(&view, 2, cx);
    for width in [700., 1440., 3440.] {
        cx.simulate_resize(gpui::size(px(width), px(900.)));
        cx.run_until_parked();
        let crumbs = bounds("thread-lineage-crumbs", cx);
        let stop = bounds("subthread-stop", cx);
        assert!(stop.right() <= crumbs.right() + px(1.), "at {width}");
        assert!(
            bounds("thread-header-child-title", cx).right()
                <= bounds("subthread-status", cx).left(),
            "at {width}"
        );
        assert!(cx.debug_bounds("subthread-mark-Working").is_some());
    }
    assert!(cx.debug_bounds("subthread-crumb-line").is_none());
}
