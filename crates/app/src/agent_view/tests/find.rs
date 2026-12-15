//! Tests of find in the conversation: going through matches, its options, Escape, and matches
//! out of view or in the plan.

use super::*;

fn find_state(
    view: &Entity<AgentView>,
    cx: &mut VisualTestContext,
) -> Option<(usize, Option<usize>)> {
    view.read_with(cx, |view, _| {
        view.find
            .as_ref()
            .map(|find| (find.matches.len(), find.active))
    })
}

fn active_target(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> Option<FindTarget> {
    view.read_with(cx, |view, _| {
        view.find
            .as_ref()
            .and_then(ThreadFind::active_match)
            .map(|found| found.target.clone())
    })
}

fn focus_composer(view: &Entity<AgentView>, cx: &mut VisualTestContext) {
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
}

fn composer_is_focused(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> bool {
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, _| focus.is_focused(window))
}

/// Zed's thread search with t3code's keys: ⌘F opens it, matches are found in the messages
/// and the tool calls' lines as they show, Enter and ⇧Enter go between them (opening the
/// folded run that has one), and Esc closes it, back to the composer.
#[gpui::test]
fn find_goes_through_the_conversations_matches(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Fix the checkout page".into()),
                work("npm test checkout", acp::ToolKind::Execute, None),
                work("npm run build", acp::ToolKind::Execute, None),
                Entry::AgentMessage("The **checkout** total was wrong.".into()),
                // The link's address doesn't show.
                Entry::AgentMessage("See [the docs](https://example.com/checkout).".into()),
            ],
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("turn-head-1").is_some());
    assert!(cx.debug_bounds("tool-call-row-1").is_none());

    focus_composer(&view, cx);
    cx.simulate_keystrokes(crate::platform_keys("cmd-f", "ctrl-f"));
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-find").is_some());
    assert!(!composer_is_focused(&view, cx));
    cx.simulate_input("checkout");
    cx.run_until_parked();
    assert_eq!(find_state(&view, cx), Some((3, Some(0))));
    assert_eq!(active_target(&view, cx), Some(FindTarget::Markdown((0, 0))));
    // The message's match is painted, the current one too.
    let highlights = |key: MarkdownKey, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.markdowns
                .get(&key)
                .map(|markdown| markdown.read(cx).search_highlights().to_vec())
                .unwrap_or_default()
        })
    };
    assert_eq!(highlights((0, 0), cx), [8..16]);
    assert_eq!(highlights((3, 0), cx), [6..14]);
    assert!(highlights((4, 0), cx).is_empty());

    // The next is in the folded run's command, which opens.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        active_target(&view, cx),
        Some(FindTarget::Title { entry: 1, piece: 1 })
    );
    assert!(cx.debug_bounds("tool-call-row-1").is_some());
    cx.simulate_keystrokes("enter");
    assert_eq!(find_state(&view, cx), Some((3, Some(2))));
    // It wraps around, both ways.
    cx.simulate_keystrokes("enter");
    assert_eq!(find_state(&view, cx), Some((3, Some(0))));
    cx.simulate_keystrokes("shift-enter");
    assert_eq!(find_state(&view, cx), Some((3, Some(2))));

    // What streams in is searched too, the current match staying current.
    thread.update(cx, |thread, cx| {
        thread.push_entry_for_test(Entry::AgentMessage("Checkout works now.".into()), cx)
    });
    cx.executor().advance_clock(RESCAN_DELAY);
    cx.run_until_parked();
    assert_eq!(find_state(&view, cx), Some((4, Some(2))));

    // From the composer, ⌘G goes on.
    focus_composer(&view, cx);
    cx.simulate_keystrokes(crate::platform_keys("cmd-g", "f3"));
    assert_eq!(find_state(&view, cx), Some((4, Some(3))));
    // ⌘F again puts the cursor back in the query, selected, to type over.
    cx.simulate_keystrokes(crate::platform_keys("cmd-f", "ctrl-f"));
    cx.simulate_input("total");
    cx.run_until_parked();
    assert_eq!(find_state(&view, cx), Some((1, Some(0))));

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(find_state(&view, cx), None);
    assert!(cx.debug_bounds("thread-find").is_none());
    assert!(composer_is_focused(&view, cx));
    assert!(highlights((3, 0), cx).is_empty());
}

/// Zed's options, from their buttons or keys, and an invalid expression saying why.
#[gpui::test]
fn finds_options_change_the_matches(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Checkout the checkouts".into()),
                Entry::AgentMessage("Done.".into()),
            ],
            cx,
        );
    });
    cx.run_until_parked();
    focus_composer(&view, cx);
    cx.simulate_keystrokes(crate::platform_keys("cmd-f", "ctrl-f"));
    cx.simulate_input("checkout");
    cx.run_until_parked();
    assert_eq!(find_state(&view, cx), Some((2, Some(0))));
    click_on("thread-find-case", cx);
    assert_eq!(find_state(&view, cx), Some((1, Some(0))));
    cx.simulate_keystrokes(crate::platform_keys("alt-cmd-c", "alt-c"));
    cx.simulate_keystrokes(crate::platform_keys("alt-cmd-w", "alt-w"));
    assert_eq!(find_state(&view, cx), Some((1, Some(0))));
    click_on("thread-find-word", cx);
    click_on("thread-find-regex", cx);
    view.update(cx, |view, cx| {
        if let Some(find) = &view.find {
            find.input
                .update(cx, |input, cx| input.set_text("check(", cx));
        }
    });
    cx.run_until_parked();
    assert_eq!(find_state(&view, cx), Some((0, None)));
    assert!(cx.debug_bounds("thread-find-error").is_some());
}

/// Escape in the composer closes find before it would stop the turn, as in Zed.
#[gpui::test]
fn escape_in_the_composer_closes_find_first(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Hello".into())], cx);
    });
    cx.run_until_parked();
    focus_composer(&view, cx);
    cx.simulate_keystrokes(crate::platform_keys("cmd-f", "ctrl-f"));
    cx.run_until_parked();
    focus_composer(&view, cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(find_state(&view, cx), None);
    assert!(composer_is_focused(&view, cx));
}

/// t3code's: going to a match far up scrolls it into view, opening the turn's work group
/// it's folded in, and one in the plan section opens it.
#[gpui::test]
fn find_shows_matches_out_of_view_and_in_the_plan(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut entries = vec![
        Entry::UserMessage("Start".into()),
        Entry::AgentMessage("The needle is here.".into()),
        work("cargo test haystack", acp::ToolKind::Execute, None),
        Entry::AgentMessage("Found it.".into()),
        Entry::UserMessage("Go on".into()),
    ];
    entries.extend((0..300).map(|index| Entry::AgentMessage(format!("Message {index}"))));
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(entries, cx);
        thread.update_state_for_test(
            |state| {
                state.plan = vec![
                    PlanItem {
                        content: "Stage 1".into(),
                        status: acp::PlanEntryStatus::Completed,
                    },
                    PlanItem {
                        content: "Thread a needle".into(),
                        status: acp::PlanEntryStatus::Pending,
                    },
                ]
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("conversation-row-2").is_none());
    assert!(cx.debug_bounds("plan-entry-1").is_none());

    focus_composer(&view, cx);
    cx.simulate_keystrokes(crate::platform_keys("cmd-f", "ctrl-f"));
    cx.simulate_input("needle");
    cx.run_until_parked();
    assert_eq!(active_target(&view, cx), Some(FindTarget::Markdown((1, 0))));
    let conversation = cx
        .debug_bounds("agent-conversation")
        .expect("the conversation");
    let row = cx
        .debug_bounds("conversation-row-2")
        .expect("the match's row");
    assert!(row.top() >= conversation.top());
    assert!(row.top() < conversation.top() + MATCH_TOP_OFFSET + px(40.));
    assert!(cx.debug_bounds("conversation-row-305").is_none());

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(active_target(&view, cx), Some(FindTarget::PlanItem(1)));
    assert!(cx.debug_bounds("plan-entry-1").is_some());

    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes(crate::platform_keys("cmd-f", "ctrl-f"));
    cx.simulate_input("haystack");
    cx.run_until_parked();
    assert_eq!(
        active_target(&view, cx),
        Some(FindTarget::Title { entry: 2, piece: 1 })
    );
    let line = cx.debug_bounds("tool-call-row-2").expect("the run's line");
    assert!(line.top() >= conversation.top());
    assert!(line.bottom() <= conversation.bottom());
}

/// Finding a title deep in a folded turn opens the turn and scrolls to that row.
#[gpui::test]
fn find_scrolls_to_the_row_in_the_turn_it_opens(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut entries = vec![Entry::UserMessage("Run the checks".into())];
    entries.extend(
        (0..30).map(|index| work(&format!("check-step-{index}"), acp::ToolKind::Execute, None)),
    );
    entries.push(Entry::AgentMessage("Done.".into()));
    thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool-call-row-30").is_none());

    focus_composer(&view, cx);
    cx.simulate_keystrokes(crate::platform_keys("cmd-f", "ctrl-f"));
    cx.simulate_input("check-step-29");
    cx.run_until_parked();
    assert_eq!(
        active_target(&view, cx),
        Some(FindTarget::Title {
            entry: 30,
            piece: 1
        })
    );
    cx.run_until_parked();
    let conversation = cx
        .debug_bounds("agent-conversation")
        .expect("the conversation");
    let row = cx.debug_bounds("tool-call-row-30").expect("the last step");
    assert!(
        row.top() >= conversation.top(),
        "{row:?} above {conversation:?}"
    );
    assert!(
        row.bottom() <= conversation.bottom(),
        "{row:?} below {conversation:?}"
    );
}

/// Go To's message opens find on its query at that message, even before the conversation is
/// there to search: its match becomes current once it is, and then find goes on as usual.
#[gpui::test]
fn find_lands_on_the_message_go_to_chose(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    view.update_in(cx, |view, window, cx| {
        view.find_at_message("Pay button".into(), 2, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(find_state(&view, cx), Some((0, None)));
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Wire the pay button".into()),
                Entry::AgentMessage("The pay button is wired.".into()),
                Entry::UserMessage("Now test the pay button".into()),
                Entry::AgentMessage("The pay button passes.".into()),
            ],
            cx,
        );
    });
    cx.executor().advance_clock(RESCAN_DELAY);
    cx.run_until_parked();
    assert_eq!(find_state(&view, cx), Some((4, Some(2))));
    assert_eq!(active_target(&view, cx), Some(FindTarget::Markdown((2, 0))));
    let query = view.read_with(cx, |view, cx| {
        view.find
            .as_ref()
            .map(|find| find.input.read(cx).text().clone())
    });
    assert_eq!(query.as_deref(), Some("Pay button"));

    // Landed once: what streams in after keeps the current match.
    thread.update(cx, |thread, cx| {
        thread.push_entry_for_test(Entry::AgentMessage("Pay button done.".into()), cx)
    });
    cx.executor().advance_clock(RESCAN_DELAY);
    cx.run_until_parked();
    assert_eq!(find_state(&view, cx), Some((5, Some(2))));
}
