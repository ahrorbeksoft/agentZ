//! Tests of getting around the conversation: drawing only what's in view, the turn rail,
//! scrolling evenly, scroll pills and dividers.

use super::*;

/// A long thread draws only the rows in view, at its end, and follows new output.
#[gpui::test]
fn a_long_thread_draws_only_the_rows_in_view(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let entries: Vec<Entry> = (0..300)
        .map(|index| Entry::AgentMessage(format!("Message {index}")))
        .collect();
    thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("conversation-row-300").is_some());
    assert!(cx.debug_bounds("conversation-row-1").is_none());

    let mut entries: Vec<Entry> = (0..301)
        .map(|index| Entry::AgentMessage(format!("Message {index}")))
        .collect();
    entries.push(Entry::AgentMessage("The newest".into()));
    thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("conversation-row-302").is_some());
}

/// Three turns of the user's, with a delegated task's notice in the second, each turn long
/// enough that only one shows at a time. Returns the entries of the user's messages.
fn turns_with_a_notice(thread: &Entity<AgentThread>, cx: &mut VisualTestContext) -> [usize; 3] {
    let mut entries = Vec::new();
    let mut turns = Vec::new();
    let mut notice = 0;
    for (turn, message) in ["Fix the login", "Now the tests", "Ship it"]
        .into_iter()
        .enumerate()
    {
        turns.push(entries.len());
        entries.push(Entry::UserMessage(message.into()));
        for line in 0..40 {
            entries.push(Entry::AgentMessage(format!("Working on it, step {line}.")));
        }
        if turn == 1 {
            notice = entries.len();
            entries.push(Entry::UserMessage(
                "Delegated task 7 reached a terminal state. Use agentz_subthread_status with threadId 7 \
                 to read the result."
                    .into(),
            ));
        }
        entries.push(Entry::AgentMessage(format!("Done with “{message}”.")));
    }
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.task_notices = vec![notice], cx);
        thread.set_entries_for_test(entries, cx);
    });
    cx.run_until_parked();
    [turns[0], turns[1], turns[2]]
}

/// t3code's timeline minimap: a strip for each of the user's messages, a preview of the
/// one under the mouse, and buttons to the previous and next one.
#[gpui::test]
fn the_turn_rail_goes_between_the_users_messages(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let turns = turns_with_a_notice(&thread, cx);
    // Drawn again once the conversation's width is known.
    cx.run_until_parked();
    let scroll_top = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| view.list_state.logical_scroll_top().item_ix)
    };

    // The notice isn't one of the user's turns.
    assert!(cx.debug_bounds("turn-strip-2").is_some());
    assert!(cx.debug_bounds("turn-strip-3").is_none());
    // At the end, the last turn is the one being read, and there's none after it.
    let button = cx
        .debug_bounds("previous-turn")
        .expect("the previous turn button");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(scroll_top(cx), turns[1] + 1);
    let button = cx
        .debug_bounds("previous-turn")
        .expect("the previous turn button");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(scroll_top(cx), turns[0] + 1);
    let button = cx.debug_bounds("next-turn").expect("the next turn button");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(scroll_top(cx), turns[1] + 1);

    // Over the last strip, its turn shows: the message and the agent's last reply.
    assert!(cx.debug_bounds("turn-preview").is_none());
    let last_strip = cx.debug_bounds("turn-strip-2").expect("the last strip");
    // Its center is on the rail's bottom edge.
    let over_last_strip = last_strip.center() - gpui::point(px(0.), px(1.));
    cx.simulate_mouse_move(over_last_strip, None, gpui::Modifiers::none());
    cx.run_until_parked();
    let preview = cx.debug_bounds("turn-preview").expect("the turn's preview");
    assert!(preview.left() > last_strip.right());
    // It hangs above the last strip, inside the conversation.
    assert!(preview.bottom() <= last_strip.bottom() + px(2.));
    // Clicking the strip goes to its turn.
    cx.simulate_click(over_last_strip, gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(scroll_top(cx), turns[2] + 1);
}

/// Zed's ScrollOutputToPreviousMessage and ScrollOutputToNextMessage: Shift-PageUp and
/// Shift-PageDown go to the user's message above or below the conversation's top, past
/// the notices that aren't the user's.
#[gpui::test]
fn shift_page_keys_go_between_the_users_messages(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let turns = turns_with_a_notice(&thread, cx);
    cx.run_until_parked();
    let scroll_top = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| view.list_state.logical_scroll_top().item_ix)
    };
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    view.update(cx, |view, cx| view.scroll_to_turn(turns[2], cx));
    cx.run_until_parked();

    for expected in [turns[1], turns[0], turns[0]] {
        cx.simulate_keystrokes("shift-pageup");
        cx.run_until_parked();
        assert_eq!(scroll_top(cx), expected + 1);
    }
    for expected in [turns[1], turns[2]] {
        cx.simulate_keystrokes("shift-pagedown");
        cx.run_until_parked();
        assert_eq!(scroll_top(cx), expected + 1);
    }
}

/// The notice of delegated tasks that ended goes to the agent in the user's place, but it
/// isn't the user's, so it isn't shown.
#[gpui::test]
fn a_delegated_tasks_notice_is_not_shown(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    turns_with_a_notice(&thread, cx);
    let notice = thread.read_with(cx, |thread, _| thread.state.task_notices[0]);
    view.update(cx, |view, cx| view.scroll_to_turn(notice, cx));
    cx.run_until_parked();
    let row = cx
        .debug_bounds(format!("conversation-row-{}", notice + 1).leak())
        .expect("the notice's row");
    assert_eq!(row.size.height, px(0.));
}

/// Each as one run of words, without its Markdown (t3code's `markdownText`).
#[test]
fn the_turn_rails_preview_has_the_message_and_the_last_reply() {
    let entries = vec![
        Entry::UserMessage("Fix\n  the   login".into()),
        Entry::AgentMessage("Looking.".into()),
        Entry::AgentMessage("## Fixed it.\n\nThe **test** passes.".into()),
        Entry::UserMessage("   ".into()),
    ];
    assert_eq!(
        turn_preview(&entries, &[], &[0, 3], 0),
        (
            SharedString::from("Fix the login"),
            Some(SharedString::from("Fixed it. The test passes."))
        )
    );
    assert_eq!(
        turn_preview(&entries, &[], &[0, 3], 1),
        (SharedString::from("User message"), None)
    );
}

#[test]
fn the_turn_rail_points_at_the_nearest_strip() {
    let rail = Bounds::new(gpui::point(px(12.), px(100.)), gpui::size(px(40.), px(16.)));
    assert_eq!(turn_at(px(90.), rail, 3), Some(0));
    assert_eq!(turn_at(px(103.), rail, 3), Some(0));
    assert_eq!(turn_at(px(105.), rail, 3), Some(1));
    assert_eq!(turn_at(px(113.), rail, 3), Some(2));
    assert_eq!(turn_at(px(140.), rail, 3), Some(2));
    assert_eq!(turn_at(px(105.), rail, 0), None);
}

/// A long thread's rail stays at most a quarter of the window high, and past a strip every
/// 5 pixels neighbouring turns share one, the first and last turns keeping the ends.
#[test]
fn a_long_threads_rail_is_short_and_groups_its_turns() {
    let rem = px(16.);
    // A few turns: a strip every 8 pixels, one each.
    assert_eq!(turn_rail_height(5, px(800.), rem), px(32.));
    assert_eq!(strip_count(5, px(32.)), 5);
    assert_eq!(strip_of(3, 5, 5), 3);
    // Sixty turns in an 800-pixel window: 200 pixels, 41 strips.
    let height = turn_rail_height(60, px(800.), rem);
    assert_eq!(height, px(200.));
    let strips = strip_count(60, height);
    assert_eq!(strips, 41);
    assert_eq!(strip_of(0, 60, strips), 0);
    assert_eq!(strip_of(59, 60, strips), strips - 1);
    assert!((0..60).all(|turn| strip_of(turn, 60, strips) < strips));
    // A short window still leaves 4 rem.
    assert_eq!(turn_rail_height(60, px(100.), rem), px(64.));
}

/// As in Zed's threads, a mermaid block in a reply is drawn as a diagram.
#[gpui::test]
fn a_mermaid_block_in_a_reply_is_a_diagram(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Draw the login".into()),
                Entry::AgentMessage("```mermaid\nflowchart TD\n  A[Login] --> B[Home]\n```".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    let diagram = cx
        .debug_bounds("mermaid-diagram")
        .expect("the diagram is drawn");
    assert!(diagram.size.height > px(0.));
}

/// t3code's Scroll to End: scrolled up from the end, a pill over the composer goes back
/// down and follows the end again; at the end there's none.
#[gpui::test]
fn scrolled_up_a_pill_scrolls_to_the_end(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut entries = vec![Entry::UserMessage("Go".into())];
    entries.extend((0..80).map(|index| Entry::AgentMessage(format!("Message {index}"))));
    thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("scroll-to-end").is_none());

    for _ in 0..10 {
        cx.simulate_event(gpui::ScrollEvent {
            position: gpui::point(px(400.), px(300.)),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(120.))),
            ..Default::default()
        });
        cx.run_until_parked();
    }
    let pill = cx.debug_bounds("scroll-to-end").expect("the pill");
    let composer = cx.debug_bounds("composer").expect("the composer");
    assert!(pill.bottom() <= composer.top());

    click_on("scroll-to-end", cx);
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.list_state.is_following_tail()));
    assert!(cx.debug_bounds("scroll-to-end").is_none());
    assert!(cx.debug_bounds("conversation-row-81").is_some());
}

/// t3code's model switch divider, over the message whose turn went on with another model.
#[gpui::test]
fn a_model_switch_shows_a_divider_over_its_turn(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let agent = ThreadAgent {
        agent_id: "mock".into(),
        name: "Mock".into(),
        account: None,
    };
    let turn = |range: Range<usize>, model: &str| TurnTime {
        entries_start: range.start,
        entries_end: range.end,
        duration: Duration::from_secs(3),
        agent: Some(agent.clone()),
        model: Some(model.into()),
        effort: None,
        model_changes: Vec::new(),
        outcome: TurnOutcome::Completed,
        ended_at: None,
        failure: None,
    };
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Plan it".into()),
                Entry::AgentMessage("Planned.".into()),
                Entry::UserMessage("Build it".into()),
                Entry::AgentMessage("Built.".into()),
            ],
            cx,
        );
        thread.update_state_for_test(
            |state| state.finished_turns = vec![turn(0..2, "Sonnet 5.5"), turn(2..4, "Opus 5.5")],
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-switch-divider-0").is_none());
    let divider = cx
        .debug_bounds("model-switch-divider-2")
        .expect("the divider");
    let message = cx
        .debug_bounds("conversation-row-3")
        .expect("the message's row");
    assert!(message.contains(&divider.center()));
}

/// The rows above the view are measured before they're drawn, while their messages may
/// still be parsing; scrolling up to them must move the conversation by the scroll alone.
#[gpui::test]
fn scrolling_up_moves_the_rows_evenly(cx: &mut TestAppContext) {
    const STEP: f32 = 12.;
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let messages = [
        "Now the tests.",
        "Now the requests that start an agent take the account, and the server keeps \
         them apart across restarts and machines.",
        "This failure is in a terminal test the change doesn't touch: the screen showed \
         the echoed command before the pid was printed, so it's rerun to see whether it's \
         flaky, and the rest of the suite runs once it passes.",
        // The chat's own sizes: a heading, bold text, inline code a size down, a code block
        // and a table with t3code's padding.
        "## Results\n\n**Passed:** `cargo test -p app`, after `cargo fmt`.\n\n\
         ```sh\ncargo clippy -p app\n```\n\n\
         | Crate | Tests |\n| --- | --- |\n| `app` | 1,204 |\n| **server** | 312 |",
    ];
    let mut entries = Vec::new();
    let mut headers = Vec::new();
    for run in 0..80 {
        entries.push(Entry::UserMessage(format!("Go {run}")));
        headers.push(&*format!("work-run-{}", entries.len()).leak());
        entries.push(work(&format!("run-{run}"), acp::ToolKind::Execute, None));
        entries.push(work(&format!("read-{run}"), acp::ToolKind::Read, None));
        entries.push(Entry::AgentMessage(messages[run % messages.len()].into()));
    }
    thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
    cx.run_until_parked();

    let tops = |cx: &mut VisualTestContext| -> Vec<Option<f32>> {
        headers
            .iter()
            .map(|name| cx.debug_bounds(name).map(|bounds| f32::from(bounds.top())))
            .collect()
    };
    let mut before = tops(cx);
    // Past the 2048 pixels above the first view, which were measured with it.
    for step in 0..200 {
        cx.simulate_event(gpui::ScrollEvent {
            position: gpui::point(px(400.), px(300.)),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(STEP))),
            ..Default::default()
        });
        cx.run_until_parked();
        let after = tops(cx);
        for (header, (before, after)) in headers.iter().zip(before.iter().zip(&after)) {
            if let (Some(before), Some(after)) = (before, after) {
                assert_eq!(after - before, STEP, "{header} at step {step}");
            }
        }
        before = after;
    }
    let top = view.read_with(cx, |view, _| view.list_state.logical_scroll_top());
    assert!(top.item_ix > 0, "the scroll stopped at the top");
}

/// A tool call's image above the view loads after its row was measured; its row is measured
/// again, so scrolling up to it moves the conversation by the scroll alone.
#[gpui::test]
fn an_image_above_the_view_keeps_the_scroll_even(cx: &mut TestAppContext) {
    const STEP: f32 = 25.;
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    serve_image(&client, TALL_PNG, cx);
    let Entry::ToolCall(mut screenshot) = tool_call(acp::ToolCallStatus::Completed) else {
        panic!("a tool call");
    };
    screenshot.text.clear();
    screenshot.images = vec![image_id()];
    let screenshot_id = screenshot.id.clone();
    // The messages are a turn of their own, so the screenshot's turn folds only it.
    let mut entries = vec![
        Entry::UserMessage("Take a screenshot".into()),
        Entry::ToolCall(screenshot),
        Entry::UserMessage("Go on".into()),
    ];
    entries.extend((0..30).map(|index| Entry::AgentMessage(format!("Message {index}"))));
    thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
    cx.run_until_parked();
    open_work(&view, cx);
    // Opened, as the user left it (opening its group leaves its rows as they first were).
    view.update(cx, |view, cx| {
        view.toggled_tool_calls.insert(screenshot_id);
        view.list_state.remeasure();
        cx.notify();
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("tool-image-1-0").is_none(),
        "above the view"
    );

    let rows: Vec<&'static str> = (1..=33)
        .map(|row| &*format!("conversation-row-{row}").leak())
        .collect();
    let tops = |cx: &mut VisualTestContext| -> Vec<Option<f32>> {
        rows.iter()
            .map(|name| cx.debug_bounds(name).map(|bounds| f32::from(bounds.top())))
            .collect()
    };
    let mut before = tops(cx);
    for step in 0..120 {
        cx.simulate_event(gpui::ScrollEvent {
            position: gpui::point(px(400.), px(300.)),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(STEP))),
            ..Default::default()
        });
        cx.run_until_parked();
        let after = tops(cx);
        for (row, (before, after)) in rows.iter().zip(before.iter().zip(&after)) {
            if let (Some(before), Some(after)) = (before, after) {
                assert_eq!(after - before, STEP, "{row} at step {step}");
            }
        }
        before = after;
        // Drawn at last, as it comes into view.
        if cx.debug_bounds("tool-image-1-0").is_some() {
            return;
        }
    }
    panic!("never scrolled up to the image");
}

/// An open tool call's output scrolls on its own: a scroll gesture over it stays with it,
/// even at its end, and only one that starts there once it's at its end goes on to the
/// conversation. A gesture on the conversation stays with it as the output comes under the
/// mouse.
#[gpui::test]
fn scrolling_over_a_tool_calls_output_scrolls_only_the_output(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut read = tool_call(acp::ToolCallStatus::Completed);
    if let Entry::ToolCall(tool_call) = &mut read {
        tool_call.kind = acp::ToolKind::Other;
        tool_call.title = "Check the cart".into();
        tool_call.text = vec![
            (1..=200)
                .map(|line| format!("const line{line} = {line};"))
                .collect::<Vec<_>>()
                .join("\n"),
        ];
    }
    let mut entries = vec![Entry::UserMessage("Read it".into())];
    entries.extend((0..30).map(|index| Entry::AgentMessage(format!("Message {index}"))));
    entries.push(read);
    entries.push(Entry::AgentMessage("Done.".into()));
    thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
    cx.run_until_parked();
    open_work(&view, cx);
    let row = cx
        .debug_bounds("tool-call-row-31")
        .expect("the tool call's row");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
    // The output opened downward, past the conversation's end.
    click_on("scroll-to-end", cx);

    let scroll_at = |position: gpui::Point<Pixels>, delta: f32, cx: &mut VisualTestContext| {
        cx.simulate_event(gpui::ScrollEvent {
            position,
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(delta))),
            ..Default::default()
        });
        cx.run_until_parked();
    };
    let scroll = |name: &'static str, delta: f32, cx: &mut VisualTestContext| {
        let bounds = cx.debug_bounds(name).expect(name);
        scroll_at(bounds.center(), delta, cx);
    };
    // A wheel's scrolls have no phase, so a pause ends their gesture.
    let end_gesture = |cx: &mut VisualTestContext| {
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
    };
    let row_top = |cx: &mut VisualTestContext| {
        f32::from(
            cx.debug_bounds("tool-call-row-31")
                .expect("the tool call's row")
                .top(),
        )
    };
    // Up from the end, so the conversation can scroll both ways.
    scroll("conversation-row-33", 100., cx);
    let top = row_top(cx);
    scroll("tool-call-output-31", -40., cx);
    assert_eq!(
        row_top(cx),
        top,
        "the conversation scrolled with the output"
    );
    // Back at the output's top, the rest of the gesture stays with the output.
    scroll("tool-call-output-31", 40., cx);
    assert_eq!(row_top(cx), top);
    scroll("tool-call-output-31", 40., cx);
    assert_eq!(row_top(cx), top, "the scroll went on to the conversation");
    // A gesture that starts there at the output's top goes to the conversation.
    end_gesture(cx);
    scroll("tool-call-output-31", 40., cx);
    assert_eq!(row_top(cx), top + 40.);

    // Scrolled down, the output could take a scroll down too, but not one of a gesture
    // that started above it.
    end_gesture(cx);
    scroll("tool-call-output-31", -40., cx);
    assert_eq!(row_top(cx), top + 40.);
    end_gesture(cx);
    let output = cx
        .debug_bounds("tool-call-output-31")
        .expect("the tool call's output");
    let above = gpui::point(output.center().x, output.top() - px(15.));
    for step in 0..10 {
        let before = row_top(cx);
        scroll_at(above, -10., cx);
        assert_eq!(
            row_top(cx),
            before - 10.,
            "the output caught the scroll at step {step}"
        );
    }
}

/// A tool call's output has a scrollbar of its own: dragging its thumb scrolls the output.
#[gpui::test]
fn a_tool_calls_output_scrolls_with_its_scrollbar(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut read = tool_call(acp::ToolCallStatus::Completed);
    if let Entry::ToolCall(tool_call) = &mut read {
        tool_call.kind = acp::ToolKind::Other;
        tool_call.title = "Check the cart".into();
        tool_call.text = vec![
            (1..=200)
                .map(|line| format!("const line{line} = {line};"))
                .collect::<Vec<_>>()
                .join("\n"),
        ];
        tool_call.raw_input = Some("{\"path\": \"/tmp/demo/total.ts\"}".into());
    }
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Read it".into()), read], cx)
    });
    cx.run_until_parked();
    open_work(&view, cx);
    let row = cx
        .debug_bounds("tool-call-row-1")
        .expect("the tool call's row");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    // What the agent sent ends the output, and scrolls with it.
    view.update(cx, |view, cx| {
        view.toggle_sent(1, acp::ToolCallId::new("call-1"), cx)
    });
    cx.run_until_parked();
    settle_motion(cx);
    let input_top = |cx: &mut VisualTestContext| {
        f32::from(
            cx.debug_bounds("tool-call-sent-1")
                .expect("what the agent sent")
                .top(),
        )
    };
    let before = input_top(cx);
    let output = cx.debug_bounds("tool-call-output-1").expect("the output");
    let thumb = gpui::point(output.right() - px(5.), output.top() + px(10.));
    cx.simulate_mouse_move(thumb, None, gpui::Modifiers::none());
    cx.run_until_parked();
    cx.simulate_mouse_down(thumb, gpui::MouseButton::Left, gpui::Modifiers::none());
    let below = gpui::point(thumb.x, thumb.y + px(100.));
    cx.simulate_mouse_move(below, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_up(below, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(
        input_top(cx) < before - 100.,
        "the output didn't scroll: {before} to {}",
        input_top(cx)
    );
}

/// A thought's row, with Show thinking on: closed, opening on click.
#[gpui::test]
fn thoughts_are_closed_until_clicked(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Total it".into()),
                Entry::AgentThought("Sum first, then round once.".into()),
            ],
            cx,
        );
        thread.set_working_for_test(true, cx);
    });
    cx.run_until_parked();
    // Show thinking off, a thought has no row and the turn is only thinking.
    assert!(cx.debug_bounds("work-live-1").is_none());
    assert!(cx.debug_bounds("thinking-live").is_some());
    show_thinking(cx);
    // The running turn's last step is its live line, which opens to it.
    click_on("work-live-1", cx);
    let row = cx
        .debug_bounds("thinking-row-1")
        .expect("the thought's row");
    assert!(cx.debug_bounds("thinking-content-1").is_none());
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
    assert!(cx.debug_bounds("thinking-content-1").is_some());
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
    assert!(cx.debug_bounds("thinking-content-1").is_none());
}

/// While a request waits out of view, a pill over the composer says the agent waits for
/// the user, and takes the conversation to it.
#[gpui::test]
fn a_request_out_of_view_has_a_pill_to_it(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut entries = vec![
        Entry::UserMessage("Run the tests".into()),
        run_tests_call(acp::ToolCallStatus::Pending, None),
    ];
    for line in 0..60 {
        entries.push(Entry::AgentMessage(format!(
            "Line {line} of what the agent wrote while it waited."
        )));
    }
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.set_permission_requests_for_test(
            vec![agentz_protocol::thread::PermissionRequest {
                tool_call_id: acp::ToolCallId::new("run-1"),
                title: "npm test".into(),
                options: run_tests_options(),
                subagent_card: None,
            }],
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("permission-buttons-1").is_none());
    assert!(cx.debug_bounds("waiting-pill-Pending approval").is_some());
    click("waiting-pill", cx);
    assert!(cx.debug_bounds("permission-buttons-1").is_some());
    assert!(cx.debug_bounds("waiting-pill").is_none());
}

/// The pill is a question's once the user has scrolled a little up from one.
#[gpui::test]
fn a_question_out_of_view_has_its_own_pill(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut entries = vec![Entry::UserMessage("Go".into())];
    entries.extend((0..80).map(|index| Entry::AgentMessage(format!("Message {index}"))));
    let request = serde_json::from_value(serde_json::json!({
        "mode": "form",
        "sessionId": "session",
        "message": "Which test runner should the tests use?",
        "requestedSchema": {"type": "object", "properties": {
            "runner": {"type": "string", "title": "Test runner", "enum": ["Vitest", "Jest"]},
        }},
    }))
    .expect("a question");
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.update_state_for_test(
            |state| {
                state.elicitations = vec![agentz_protocol::thread::Elicitation {
                    id: 1,
                    request,
                    opened: false,
                }]
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("waiting-pill").is_none());
    for _ in 0..10 {
        cx.simulate_event(gpui::ScrollEvent {
            position: gpui::point(px(400.), px(300.)),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(120.))),
            ..Default::default()
        });
        cx.run_until_parked();
    }
    assert!(cx.debug_bounds("waiting-pill-Awaiting input").is_some());
}

/// Scrolled up, sending a message, or queueing one and steering it into the turn, goes back to the end and
/// follows the reply as it comes.
fn send_from_up_the_conversation(steers: bool, cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let mut entries = vec![Entry::UserMessage("Go".into())];
    entries.extend((0..80).map(|index| Entry::AgentMessage(format!("Message {index}"))));
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries.clone(), cx);
        if steers {
            thread.set_working_for_test(true, cx);
            thread.update_state_for_test(|state| state.supports_steering = true, cx);
        }
    });
    cx.run_until_parked();
    for _ in 0..10 {
        cx.simulate_event(gpui::ScrollEvent {
            position: gpui::point(px(400.), px(300.)),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(120.))),
            ..Default::default()
        });
        cx.run_until_parked();
    }
    assert!(!view.read_with(cx, |view, _| view.list_state.is_following_tail()));

    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("Next");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(sent(&client, cx).iter().any(|request| matches!(
        request,
        Request::Prompt { .. } | Request::QueueMessage { .. }
    )));
    if steers {
        // While it works, Enter queues the message, and Enter again steers it in.
        thread.update(cx, |thread, cx| {
            thread.set_queued_messages_for_test(
                vec![QueuedMessage {
                    id: 1,
                    prompt: PromptPart::text("Next"),
                    message_id: None,
                }],
                false,
                cx,
            )
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(
            sent(&client, cx)
                .iter()
                .any(|request| matches!(request, Request::SteerQueuedMessage { .. }))
        );
    }
    // The reply comes in, longer and longer.
    entries.push(Entry::UserMessage("Next".into()));
    for words in 1..=6 {
        entries.truncate(82);
        entries.push(Entry::AgentMessage("More words. ".repeat(words * 40)));
        thread.update(cx, |thread, cx| {
            thread.set_entries_for_test(entries.clone(), cx)
        });
        cx.run_until_parked();
        assert!(
            view.read_with(cx, |view, _| view.list_state.is_following_tail()),
            "steers: {steers}"
        );
    }
    let composer = cx.debug_bounds("composer").expect("the composer");
    let reply = cx
        .debug_bounds("conversation-row-83")
        .expect("the reply in view");
    assert!(reply.bottom() <= composer.top(), "steers: {steers}");
    assert!(cx.debug_bounds("scroll-to-end").is_none());
}

#[gpui::test]
fn sending_from_up_the_conversation_follows_the_reply(cx: &mut TestAppContext) {
    send_from_up_the_conversation(false, cx);
}

#[gpui::test]
fn steering_from_up_the_conversation_follows_the_reply(cx: &mut TestAppContext) {
    send_from_up_the_conversation(true, cx);
}
