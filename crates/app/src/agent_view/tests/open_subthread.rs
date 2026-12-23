//! Tests of an open subthread: its breadcrumb's state, time and Stop (`design/small-and-wide`,
//! topic 42 A), over a conversation like any other, from its task to its result.

use super::*;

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

/// The task is the conversation's first message, folded to a line like any other from another
/// thread's agent, and an ended subthread opens at its end, where its result is, with nothing
/// over its work.
#[gpui::test]
fn an_ended_subthread_opens_at_its_last_message(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[]), 10, false, cx);
    set_work(&view, 2, cx);
    assert!(bounds("folded-message-0", cx).top() >= bounds("agent-conversation", cx).top());
    set_work(&view, 60, cx);
    let last_row = view.read_with(cx, |view, _| view.entry_row(60));
    let last = bounds(format!("conversation-row-{last_row}").leak(), cx);
    let conversation = bounds("agent-conversation", cx);
    assert!(last.top() >= conversation.top() && last.bottom() <= conversation.bottom());
    assert!(cx.debug_bounds("subthread-state-Done").is_some());
    assert!(cx.debug_bounds("subthread-stop").is_none());
}

/// In a tab, which has no header, the breadcrumb is a line over the conversation, at the
/// panel's width too: the parent, which a click goes to, the state and Stop.
#[gpui::test]
fn a_tab_has_the_breadcrumb_as_a_line(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 10, false, cx);
    set_work(&view, 2, cx);
    view.update(cx, |view, cx| view.show_in_panel_tab(cx));
    let requests = record_requests(&view, cx);
    for width in [375., 460., 900.] {
        let view = view.clone();
        cx.update(|window, cx| window.replace_root(cx, |_, _| Column { view, width }));
        cx.run_until_parked();
        let line = bounds("subthread-crumb-line", cx);
        assert_eq!(line.size.width, px(width));
        assert_eq!(line.size.height, px(34.));
        assert!(line.bottom() <= bounds("agent-conversation", cx).top());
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
