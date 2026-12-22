//! Tests of the calls that aren't files or commands (`design/small-and-wide`, topics 9, 10 and
//! 32 to 35): where their words sit, what they open to, and what a click in it does.

use gpui::size;

use super::tool_calls::completed_call;
use super::*;

/// A MacBook's window and an ultrawide one's.
const WIDTHS: [f32; 2] = [1_440., 3_440.];

fn show(
    entries: Vec<Entry>,
    cx: &mut TestAppContext,
) -> (Entity<AgentView>, &mut VisualTestContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            std::iter::once(Entry::UserMessage("Go".into()))
                .chain(entries)
                .chain([Entry::AgentMessage("Done.".into())])
                .collect(),
            cx,
        )
    });
    cx.run_until_parked();
    open_work(&view, cx);
    (view, cx)
}

fn bounds(name: &'static str, cx: &mut VisualTestContext) -> gpui::Bounds<Pixels> {
    cx.debug_bounds(name)
        .unwrap_or_else(|| panic!("{name} isn't drawn"))
}

fn click(name: &'static str, cx: &mut VisualTestContext) {
    let at = bounds(name, cx).center();
    cx.simulate_click(at, gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
}

fn search(results: usize) -> Entry {
    let links: Vec<_> = (0..results)
        .map(|result| {
            serde_json::json!({
                "title": format!("Result {result}"),
                "url": format!("https://www.site{result}.dev/page"),
            })
        })
        .collect();
    Entry::ToolCall(completed_call(
        "search",
        "Search \"gpui lists\"",
        acp::ToolKind::Fetch,
        Some(&format!("Links: {}", serde_json::Value::from(links))),
    ))
}

/// An MCP call's row is a sentence whose parts follow one another, and it opens to the
/// answer's fields, with what was asked at the foot, folded until it's clicked.
#[gpui::test]
fn an_mcp_call_opens_to_its_answer_in_words(cx: &mut TestAppContext) {
    let issue = mcp_call(
        "mcp__linear__create_issue",
        r#"{"title": "Cart total is wrong", "team": "Store"}"#,
        r#"{"identifier": "STO-142", "status": "Todo", "url": "https://linear.app/store/issue/STO-142"}"#,
    );
    let (_, cx) = show(vec![issue], cx);
    for width in WIDTHS {
        let window = cx.update(|window, _| window.window_handle());
        cx.simulate_window_resize(window, size(px(width), px(900.)));
        cx.run_until_parked();
        // Its chevron is right after its words, however wide the window is.
        let row = bounds("tool-call-row-1", cx);
        cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
        cx.run_until_parked();
        let chevron = bounds("tool-call-chevron-1", cx);
        assert!(
            chevron.right() < row.left() + px(560.),
            "{chevron:?} in {row:?}"
        );
    }
    click("tool-call-row-1", cx);
    let facts = bounds("tool-call-facts-1", cx);
    let request = bounds("tool-call-request-1", cx);
    assert!(request.top() >= facts.bottom());
    assert!(cx.debug_bounds("tool-call-request-lines-1").is_none());

    let card = bounds("tool-call-card-1", cx);
    click("tool-call-request-1", cx);
    let lines = bounds("tool-call-request-lines-1", cx);
    assert!(lines.size.height > px(36.));
    let unfolded = bounds("tool-call-card-1", cx);
    assert_eq!(unfolded.top(), card.top(), "the card grows downward");
    assert!(unfolded.size.height > card.size.height);

    click("tool-call-fact-link-1-2", cx);
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://linear.app/store/issue/STO-142")
    );
    // Clicking in the card doesn't fold it.
    assert!(cx.debug_bounds("tool-call-facts-1").is_some());

    click("tool-call-request-1", cx);
    assert!(cx.debug_bounds("tool-call-request-lines-1").is_none());
    assert_eq!(bounds("tool-call-card-1", cx), card);
}

/// A list of thousands draws only the items in view, in a card no taller than any other.
#[gpui::test]
fn a_long_list_draws_what_is_in_view(cx: &mut TestAppContext) {
    let issues: Vec<_> = (0..5_000)
        .map(|issue| serde_json::json!({"title": format!("Issue {issue}"), "state": "open"}))
        .collect();
    let list = mcp_call(
        "mcp__linear__list_issues",
        "{}",
        &serde_json::json!({ "issues": issues }).to_string(),
    );
    let (_, cx) = show(vec![list], cx);
    click("tool-call-row-1", cx);
    assert!(cx.debug_bounds("tool-call-item-1-0").is_some());
    assert!(cx.debug_bounds("tool-call-item-1-400").is_none());
    let card = bounds("tool-call-card-1", cx);
    assert!(card.size.height <= px(24. * 16. + 2.), "{card:?}");

    // Scrolled, it goes on.
    cx.simulate_event(gpui::ScrollEvent {
        position: card.center(),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-8_800.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool-call-item-1-0").is_none());
    assert!(cx.debug_bounds("tool-call-item-1-402").is_some());
}

/// A search opens to its results, and a click on one opens it in the browser, not here.
#[gpui::test]
fn a_searchs_results_open_in_the_browser(cx: &mut TestAppContext) {
    let (view, cx) = show(vec![search(3)], cx);
    let opened = panel_files_asked_for(&view, cx);
    click("tool-call-row-1", cx);
    let first = bounds("tool-call-page-1-0", cx);
    let second = bounds("tool-call-page-1-1", cx);
    assert_eq!(second.top(), first.bottom());
    click("tool-call-page-1-1", cx);
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://www.site1.dev/page")
    );
    assert_eq!(*opened.borrow(), 0);
    assert!(cx.debug_bounds("tool-call-page-1-0").is_some());
}

/// Devin sends only how many results it found: the row says so and opens to nothing.
#[gpui::test]
fn a_search_that_says_only_its_count_has_nothing_to_open(cx: &mut TestAppContext) {
    let found = Entry::ToolCall(completed_call(
        "search",
        "Searched web for gpui",
        acp::ToolKind::Fetch,
        Some("Found 6 results"),
    ));
    let (_, cx) = show(vec![found], cx);
    let row = bounds("tool-call-row-1", cx);
    cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool-call-chevron-1").is_none());
    click("tool-call-row-1", cx);
    assert!(cx.debug_bounds("tool-call-card-1").is_none());
}

/// A call that says nothing to the user is a shorter line than the others, its words in line
/// with theirs, and still opens to its facts.
#[gpui::test]
fn a_quiet_call_is_a_smaller_line(cx: &mut TestAppContext) {
    let (_, cx) = show(
        vec![
            mcp_call(
                "ToolSearch",
                r#"{"query": "select:Monitor,TaskStop"}"#,
                "Tool: Monitor\n\nTool: TaskStop",
            ),
            mcp_call(
                "TaskStop",
                r#"{"task_id": "b1"}"#,
                r#"{"command": "npm run dev"}"#,
            ),
        ],
        cx,
    );
    let quiet = bounds("tool-call-row-1", cx);
    let plain = bounds("tool-call-row-2", cx);
    assert!(quiet.size.height < plain.size.height);
    assert_eq!(quiet.left(), plain.left());
    click("tool-call-row-1", cx);
    assert!(cx.debug_bounds("tool-call-facts-1").is_some());
    click("tool-call-row-2", cx);
    assert!(cx.debug_bounds("tool-call-facts-2").is_some());
}

fn panel_files_asked_for(
    view: &Entity<AgentView>,
    cx: &mut VisualTestContext,
) -> Rc<RefCell<usize>> {
    let opened = Rc::new(RefCell::new(0));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(view, move |_, event: &AgentViewEvent, _| {
            if matches!(event, AgentViewEvent::OpenFile { .. }) {
                *opened.borrow_mut() += 1;
            }
        })
        .detach();
    });
    opened
}

/// A file named in what a tool gave back never opens; the same link in a message does.
#[gpui::test]
fn a_file_in_a_tools_answer_never_opens(cx: &mut TestAppContext) {
    let answer = "## Findings\n\n[cart.rs](/tmp/demo/cart.rs)";
    let (view, cx) = show(vec![mcp_call("mcp__review__read_notes", "{}", answer)], cx);
    let opened = panel_files_asked_for(&view, cx);
    click("tool-call-row-1", cx);
    let prose = bounds("tool-call-prose-1", cx);
    // The link is the last line.
    for x in [20., 30., 40.] {
        let at = point(prose.left() + px(x), prose.bottom() - px(18.));
        cx.simulate_click(at, gpui::Modifiers::none());
        cx.run_until_parked();
    }
    assert_eq!(*opened.borrow(), 0);
    assert_eq!(cx.opened_url(), None);
    assert!(cx.debug_bounds("tool-call-prose-1").is_some());
}

/// A long page is drawn up to a point, and Show All goes on.
#[gpui::test]
fn a_long_page_goes_on_with_show_all(cx: &mut TestAppContext) {
    let page = format!(
        "# Lists\n\n{}",
        "A paragraph of the page.\n\n".repeat(3_000)
    );
    let read = Entry::ToolCall(ToolCall {
        raw_input: Some("```json\n{\"url\": \"https://gpui.rs/lists\"}\n```".into()),
        ..completed_call(
            "page",
            "Fetch https://gpui.rs/lists",
            acp::ToolKind::Fetch,
            Some(&page),
        )
    });
    let (view, cx) = show(vec![read], cx);
    click("tool-call-row-1", cx);
    let shown = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.markdowns[&(1, 1)].read(cx).source().len()
        })
    };
    let cut = shown(cx);
    assert!(cut < 41_000, "{cut}");
    let card = bounds("tool-call-output-1", cx);
    cx.simulate_event(gpui::ScrollEvent {
        position: card.center(),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-900_000.))),
        ..Default::default()
    });
    cx.run_until_parked();
    click("tool-call-show-all-1", cx);
    // Text that only grew is appended once more has had time to come.
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    assert!(shown(cx) > 60_000);
    assert!(cx.debug_bounds("tool-call-show-all-1").is_none());
}

fn running(started: Duration, output: &str) -> ToolCall {
    ToolCall {
        status: acp::ToolCallStatus::InProgress,
        started_at: crate::clock::now().checked_sub(started),
        raw_input: Some("```json\n{\"command\": \"npm run build\"}\n```".into()),
        ..completed_call(
            "build",
            "npm run build",
            acp::ToolKind::Execute,
            Some(output),
        )
    }
}

/// While a command runs its row says for how long, and under it is the last thing it printed,
/// changing in place; the line goes as the command ends, and nothing jumps on the way.
#[gpui::test]
fn a_running_command_shows_its_time_and_last_line(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let show = |call: ToolCall, cx: &mut VisualTestContext| {
        thread.update(cx, |thread, cx| {
            thread.replace_entry_for_test(1, Entry::ToolCall(call), cx)
        });
        cx.run_until_parked();
    };
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Build it".into()),
                Entry::ToolCall(running(Duration::ZERO, "Compiling a\n")),
                Entry::AgentMessage("Meanwhile.".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    open_work(&view, cx);
    let row = bounds("tool-call-row-1", cx);
    // One that just began says neither.
    assert!(cx.debug_bounds("tool-call-clock-1").is_none());
    assert!(cx.debug_bounds("tool-call-last-line-1").is_none());

    show(
        running(Duration::from_secs(76), "Compiling a\nCompiling b\n"),
        cx,
    );
    assert!(cx.debug_bounds("tool-call-clock-1").is_some());
    settle_motion(cx);
    let line = bounds("tool-call-last-line-1", cx);
    assert_eq!(line.top(), row.bottom());
    assert_eq!(line.size.height, px(18.));
    assert_eq!(bounds("tool-call-row-1", cx), row);
    assert_eq!(
        view.read_with(cx, |view, cx| {
            let Some(Entry::ToolCall(call)) = view.thread.read(cx).entries().get(1) else {
                return false;
            };
            view.has_live_line(&call.id)
        }),
        true
    );

    // Printing more changes the line in place.
    show(
        running(
            Duration::from_secs(77),
            "Compiling a\nCompiling b\nLinking\n",
        ),
        cx,
    );
    assert_eq!(bounds("tool-call-last-line-1", cx), line);

    let mut done = running(Duration::from_secs(78), "Compiling a\nLinking\nDone\n");
    done.status = acp::ToolCallStatus::Completed;
    show(done, cx);
    settle_motion(cx);
    cx.executor().advance_clock(Duration::from_millis(250));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool-call-last-line-1").is_none());
    assert!(cx.debug_bounds("tool-call-clock-1").is_none());
    assert_eq!(bounds("tool-call-row-1", cx), row);
}

/// Stop shows on the row under the pointer, where the agent can stop a single call.
#[gpui::test]
fn a_call_its_agent_can_stop_has_stop_on_hover(cx: &mut TestAppContext) {
    let mut call = running(Duration::from_secs(5), "");
    call.can_cancel = true;
    let mut other = running(Duration::from_secs(5), "");
    other.id = acp::ToolCallId::new("other");
    let (_, cx) = show(vec![Entry::ToolCall(call), Entry::ToolCall(other)], cx);
    assert!(cx.debug_bounds("tool-call-live-stop-2").is_none());
    let row = bounds("tool-call-row-1", cx);
    let stop = bounds("tool-call-live-stop-1", cx);
    let clock = bounds("tool-call-clock-1", cx);
    assert!(stop.left() >= clock.right());
    assert!(stop.top() >= row.top() && stop.bottom() <= row.bottom());
    // It stops the call rather than opening its row.
    cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
    click("tool-call-live-stop-1", cx);
    assert!(cx.debug_bounds("tool-call-card-1").is_none());
}
