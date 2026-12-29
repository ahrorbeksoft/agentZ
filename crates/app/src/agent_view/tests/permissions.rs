//! Tests of permission requests and plans: answering from the keyboard, what answers say,
//! and plans shown until answered.

use super::*;

fn permission_responses(client: &Entity<ServerClient>, cx: &mut VisualTestContext) -> Vec<String> {
    sent(client, cx)
        .iter()
        .filter_map(|request| match request {
            Request::RespondToPermission { option_id, .. } => Some(option_id.0.to_string()),
            _ => None,
        })
        .collect()
}

/// Zed's keys answer the first permission request while the thread has focus. Once it's
/// answered, a dim line under the row says what was chosen, and a No marks it "Denied".
#[gpui::test]
fn permissions_answer_from_the_keyboard_and_say_what_was_chosen(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Run the tests".into()),
                run_tests_call(acp::ToolCallStatus::Pending, None),
            ],
            cx,
        );
        thread.set_working_for_test(true, cx);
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
    assert!(cx.debug_bounds("permission-buttons-1").is_some());
    assert!(cx.debug_bounds("tool-call-answer-1").is_none());

    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-alt-y"
    } else {
        "shift-alt-q"
    });
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-alt-z"
    } else {
        "shift-alt-x"
    });
    assert_eq!(
        permission_responses(&client, cx),
        vec!["allow-with-updates", "reject"]
    );
    thread.update(cx, |thread, cx| {
        thread.set_permission_requests_for_test(Vec::new(), cx);
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Run the tests".into()),
                run_tests_call(
                    acp::ToolCallStatus::Completed,
                    Some(run_tests_options()[1].clone()),
                ),
            ],
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("permission-buttons-1").is_none());
    let row = cx.debug_bounds("tool-call-row-1").expect("the row");
    let answer = cx.debug_bounds("tool-call-answer-1").expect("the answer");
    assert!(row.bottom() <= answer.top());
    assert!(cx.debug_bounds("tool-call-status-1").is_none());

    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Run the tests".into()),
                run_tests_call(
                    acp::ToolCallStatus::Failed,
                    Some(run_tests_options()[2].clone()),
                ),
            ],
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool-call-status-1").is_some());
    assert!(cx.debug_bounds("tool-call-answer-1").is_some());

    // With no request, the keys go on to whatever else has them.
    thread.update(cx, |thread, cx| thread.set_working_for_test(false, cx));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-y"
    } else {
        "shift-alt-a"
    });
    assert_eq!(permission_responses(&client, cx).len(), 2);
}

#[test]
fn answers_say_what_the_choice_did() {
    let said = |name: &str, kind| {
        chosen_words(&agentz_protocol::thread::PermissionOption {
            id: acp::PermissionOptionId::new("option"),
            name: name.into(),
            kind,
        })
        .1
    };
    use acp::PermissionOptionKind::{AllowAlways, AllowOnce, RejectOnce};
    assert_eq!(said("Yes", AllowOnce), "You allowed it once");
    assert_eq!(said("Allow once", AllowOnce), "You allowed it once");
    assert_eq!(
        said(
            "Yes, and don't ask again for npm test commands",
            AllowAlways
        ),
        "You allowed npm test commands from now on"
    );
    assert_eq!(
        said("Allow always", AllowAlways),
        "You allowed it from now on"
    );
    assert_eq!(
        said("Yes, and use auto mode", AllowAlways),
        "You chose: Yes, and use auto mode"
    );
    assert_eq!(
        said("Yes, manually approve edits", AllowOnce),
        "You chose: Yes, manually approve edits"
    );
    assert_eq!(said("No, keep planning", RejectOnce), "You denied it");
}

/// A plan to approve shows in a card under its row, with no Input, until it's answered;
/// then it folds into the row, which opens to it again, and a line marks the change of
/// mode it made.
#[gpui::test]
fn a_plan_shows_under_its_row_until_answered(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let plan = |answer: Option<agentz_protocol::thread::PermissionOption>| {
        let mut entry = work("plan-1", acp::ToolKind::SwitchMode, None);
        if let Entry::ToolCall(tool_call) = &mut entry {
            tool_call.title = "Approve Plan".into();
            tool_call.status = if answer.is_some() {
                acp::ToolCallStatus::Completed
            } else {
                acp::ToolCallStatus::Pending
            };
            tool_call.text = vec!["## Port the icon picker\n\n1. Copy it.".into()];
            tool_call.raw_input = Some("```json\n{\"plan\": \"…\"}\n```".into());
            tool_call.mode_switch = answer.is_some().then(|| ModeSwitch {
                from: "Plan".into(),
                to: "Default".into(),
            });
            tool_call.answer = answer.map(ToolAnswer::Chose);
        }
        entry
    };
    let options = vec![
        agentz_protocol::thread::PermissionOption {
            id: acp::PermissionOptionId::new("exit-plan-auto"),
            name: "Yes, and use auto mode".into(),
            kind: acp::PermissionOptionKind::AllowAlways,
        },
        agentz_protocol::thread::PermissionOption {
            id: acp::PermissionOptionId::new("reject"),
            name: "No, keep planning".into(),
            kind: acp::PermissionOptionKind::RejectOnce,
        },
    ];
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Plan it".into()), plan(None)], cx);
        thread.set_permission_requests_for_test(
            vec![agentz_protocol::thread::PermissionRequest {
                tool_call_id: acp::ToolCallId::new("plan-1"),
                title: "Approve Plan".into(),
                options: options.clone(),
                subagent_card: None,
            }],
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool-call-plan-1").is_some());
    assert!(cx.debug_bounds("tool-call-input-1").is_none());
    assert!(cx.debug_bounds("permission-buttons-1").is_some());
    assert!(cx.debug_bounds("tool-call-mode-switch-1").is_none());

    thread.update(cx, |thread, cx| {
        thread.set_permission_requests_for_test(Vec::new(), cx);
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Plan it".into()),
                plan(Some(options[0].clone())),
            ],
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool-call-plan-1").is_none());
    assert!(cx.debug_bounds("tool-call-answer-1").is_some());
    assert!(cx.debug_bounds("tool-call-mode-switch-1").is_some());
    click("tool-call-row-1", cx);
    assert!(cx.debug_bounds("tool-call-plan-1").is_some());
    assert!(cx.debug_bounds("tool-call-input-1").is_none());
}

/// A plan item too long for its row stays on one line, cut short inside the row, and its
/// tooltip shows all of it.
#[gpui::test]
fn a_long_plan_item_shows_in_full_in_its_tooltip(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let long = "Stage 3b: server: ForkThread (a new thread in the same folder with the \
        source's transcript up to the reply and a handoff) and MergeBack (a pending \
        handoff on the source with what the fork did)"
        .repeat(3);
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Plan it".into())], cx);
        thread.update_state_for_test(
            |state| {
                state.plan = vec![
                    PlanItem {
                        content: long.clone(),
                        status: acp::PlanEntryStatus::InProgress,
                    },
                    PlanItem {
                        content: "Stage 4".into(),
                        status: acp::PlanEntryStatus::Pending,
                    },
                ]
            },
            cx,
        );
    });
    view.update(cx, |view, cx| {
        view.plan_expanded = true;
        cx.notify();
    });
    cx.run_until_parked();
    let row = cx
        .debug_bounds("plan-entry-0")
        .expect("the long item's row");
    let text = cx.debug_bounds("plan-entry-text-0").expect("the long item");
    let short = cx
        .debug_bounds("plan-entry-text-1")
        .expect("the short item");
    assert!(text.right() <= row.right());
    assert_eq!(text.size.height, short.size.height);
    assert!(cx.debug_bounds("plan-entry-tooltip-0").is_none());

    cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.debug_bounds("plan-entry-tooltip-0").is_some());
}

/// The command palette lists what's handled where it opens, so the answers and Tab's Accept are
/// handled only while something takes them, an answer only where the request offers it.
#[gpui::test]
fn answers_and_tab_apply_only_while_something_takes_them(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    let applying = |cx: &mut VisualTestContext| -> Vec<&'static str> {
        cx.run_until_parked();
        let names: Vec<&str> = cx.update(|window, cx| {
            window
                .available_actions(cx)
                .iter()
                .map(|action| action.name())
                .collect()
        });
        assert!(names.contains(&"agent::PasteRaw"), "the composer's focused");
        [
            "agent::AcceptSlashCommand",
            "agent::AllowOnce",
            "agent::AllowAlways",
            "agent::RejectOnce",
        ]
        .into_iter()
        .filter(|name| names.contains(name))
        .collect()
    };
    assert!(applying(cx).is_empty());

    let option = |id: &str, kind| agentz_protocol::thread::PermissionOption {
        id: acp::PermissionOptionId::new(id),
        name: id.to_string(),
        kind,
    };
    thread.update(cx, |thread, cx| {
        thread.set_permission_requests_for_test(
            vec![agentz_protocol::thread::PermissionRequest {
                tool_call_id: acp::ToolCallId::new("call-1"),
                title: "Run the tests".into(),
                options: vec![
                    option("allow", acp::PermissionOptionKind::AllowOnce),
                    option("reject", acp::PermissionOptionKind::RejectOnce),
                ],
                subagent_card: None,
            }],
            cx,
        )
    });
    assert_eq!(applying(cx), ["agent::AllowOnce", "agent::RejectOnce"]);
    thread.update(cx, |thread, cx| {
        thread.set_permission_requests_for_test(Vec::new(), cx)
    });
    assert!(applying(cx).is_empty());

    // The suggested prompt, and a command being typed.
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| state.available_commands = vec![acp::AvailableCommand::new("review", "Review")],
            cx,
        )
    });
    assert!(applying(cx).is_empty());
    cx.simulate_input("/rev");
    assert_eq!(applying(cx), ["agent::AcceptSlashCommand"]);
    cx.simulate_keystrokes("tab");
    assert!(applying(cx).is_empty(), "it's taken");
}
