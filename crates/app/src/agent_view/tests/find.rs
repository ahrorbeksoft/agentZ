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

/// The words of an ended command's line are kept while find is open, and read again once the
/// call changes.
#[gpui::test]
fn find_follows_a_call_that_changes(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let show = |command: &str, cx: &mut VisualTestContext| {
        let entries = vec![
            Entry::UserMessage("Go on".into()),
            work(command, acp::ToolKind::Execute, None),
            Entry::AgentMessage("Done.".into()),
        ];
        thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
    };
    show("npm test checkout", cx);
    focus_composer(&view, cx);
    cx.simulate_keystrokes(crate::platform_keys("cmd-f", "ctrl-f"));
    cx.simulate_input("checkout");
    cx.run_until_parked();
    assert_eq!(find_state(&view, cx).map(|(count, _)| count), Some(1));
    let kept = view.read_with(cx, |view, _| {
        view.find
            .as_ref()
            .map(|find| find.call_lines.borrow().len())
    });
    assert_eq!(kept, Some(1));

    show("npm test cart", cx);
    assert_eq!(find_state(&view, cx).map(|(count, _)| count), Some(0));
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

/// Finding a title deep in a folded run opens the run and scrolls its steps to that row.
#[gpui::test]
fn find_scrolls_inside_the_run_it_opens(cx: &mut TestAppContext) {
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
    let steps = cx
        .debug_bounds("work-group-steps-1")
        .expect("the opened run's steps");
    let row = cx.debug_bounds("tool-call-row-30").expect("the last step");
    assert!(row.top() >= steps.top(), "{row:?} above {steps:?}");
    assert!(row.bottom() <= steps.bottom(), "{row:?} below {steps:?}");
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

/// A match in the folded part of a message another agent sent opens the message, which scrolls
/// to it inside its own box.
#[gpui::test]
fn find_opens_a_folded_message_at_its_match(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let task = (0..80)
        .map(|index| match index {
            70 => "Mind the coupon.".to_string(),
            _ => format!("Step {index} of the task."),
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage(task),
                Entry::AgentMessage("The coupon is kept.".into()),
            ],
            cx,
        );
        thread.update_state_for_test(
            |state| state.prompts_from_agents = vec![(0, projects::ThreadCreator::Command)],
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("folded-message-0").is_some());
    assert!(cx.debug_bounds("folded-message-body-0").is_none());

    focus_composer(&view, cx);
    cx.simulate_keystrokes(crate::platform_keys("cmd-f", "ctrl-f"));
    cx.simulate_input("coupon");
    cx.run_until_parked();
    assert_eq!(find_state(&view, cx), Some((2, Some(0))));
    assert_eq!(active_target(&view, cx), Some(FindTarget::Markdown((0, 0))));
    let body = cx
        .debug_bounds("folded-message-body-0")
        .expect("the message is open");
    let conversation = cx
        .debug_bounds("agent-conversation")
        .expect("the conversation");
    let scroll = view.read_with(cx, |view, _| {
        view.found_message_scrolls
            .get(&0)
            .map(|scroll| (scroll.offset().y, scroll.max_offset().y))
    });
    let (offset, max_offset) = scroll.expect("the message scrolls by itself");
    // The match is seven eighths down the text.
    assert!(max_offset > px(500.), "{max_offset:?}");
    assert!(-offset > max_offset * 0.7, "{offset:?} of {max_offset:?}");
    assert!(body.bottom() > conversation.top() + MATCH_TOP_OFFSET);
}

/// Opening find at the end of a conversation keeps its last lines in view over the composer,
/// and then the conversation stays put as the agent writes. Further up, nothing moves.
#[gpui::test]
fn find_opens_without_hiding_the_last_lines(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    view.update(cx, |view, cx| view.fill_for_test(60, cx));
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.list_state.is_following_tail()));

    focus_composer(&view, cx);
    let find = crate::platform_keys("cmd-f", "ctrl-f");
    cx.simulate_keystrokes(find);
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-find").is_some());
    let conversation = cx
        .debug_bounds("agent-conversation")
        .expect("the conversation");
    let last = cx
        .debug_bounds("conversation-row-60")
        .expect("the last message");
    assert!(
        last.bottom() <= conversation.bottom() + px(1.),
        "{last:?} under {conversation:?}"
    );
    assert!(cx.debug_bounds("scroll-to-end").is_none());

    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.push_entry_for_test(Entry::AgentMessage("More.".into()), cx)
    });
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("conversation-row-60"), Some(last));

    cx.simulate_keystrokes("escape");
    view.update(cx, |view, cx| view.scroll_to_for_test(20, cx));
    cx.run_until_parked();
    let top = view.read_with(cx, |view, _| view.scroll_top_for_test());
    cx.simulate_keystrokes(find);
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |view, _| view.scroll_top_for_test()),
        top
    );
}

/// How long one pass of find takes over a thread of 3,000 finished commands and reads, which
/// each letter of the query waits for. Prints it; run it by itself in a release build with
/// `--ignored --nocapture`.
#[gpui::test]
#[ignore = "a measurement"]
fn measures_a_pass_over_a_long_thread(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let mut entries = Vec::new();
    for turn in 0..100 {
        entries.push(Entry::UserMessage(format!(
            "Fix part {turn} of the checkout"
        )));
        for call in 0..30 {
            let (kind, title, input) = if call % 2 == 0 {
                (
                    acp::ToolKind::Execute,
                    format!("cargo test part_{turn}_{call}"),
                    serde_json::json!({
                        "command": format!("cargo test part_{turn}_{call} -- --nocapture"),
                        "description": format!("Run the tests of part {turn}"),
                    }),
                )
            } else {
                (
                    acp::ToolKind::Read,
                    format!("Read src/part_{turn}/file_{call}.rs"),
                    serde_json::json!({
                        "file_path": format!("/tmp/demo/src/part_{turn}/file_{call}.rs"),
                        "limit": 200,
                    }),
                )
            };
            entries.push(Entry::ToolCall(ToolCall {
                raw_input: Some(format!("```json\n{input:#}\n```")),
                ..ToolCall::new(
                    acp::ToolCallId::new(format!("call-{turn}-{call}")),
                    title,
                    kind,
                    acp::ToolCallStatus::Completed,
                )
            }));
        }
        entries.push(Entry::AgentMessage(format!(
            "Part {turn} of the **checkout** is fixed. See `src/part_{turn}`."
        )));
    }
    thread.update(cx, |thread, cx| thread.set_entries_for_test(entries, cx));
    cx.run_until_parked();
    focus_composer(&view, cx);
    cx.simulate_keystrokes(crate::platform_keys("cmd-f", "ctrl-f"));
    for query in ["checkout", "nothing has this"] {
        view.update(cx, |view, cx| {
            if let Some(find) = &view.find {
                find.input.update(cx, |input, cx| input.set_text(query, cx));
            }
        });
        cx.run_until_parked();
        let mut passes: Vec<Duration> = (0..20)
            .map(|_| {
                view.update(cx, |view, cx| {
                    let started = web_time::Instant::now();
                    view.search_thread(cx);
                    started.elapsed()
                })
            })
            .collect();
        cx.run_until_parked();
        passes.sort();
        let found = find_state(&view, cx);
        println!(
            "{query:?}: median {:?}, slowest {:?}, found {found:?}",
            passes[passes.len() / 2],
            passes[passes.len() - 1],
        );
    }
}
