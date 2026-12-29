//! Tests of the phone's dock of what's waiting (`design/mobile-view`, topics 10 and 11,
//! mocks approvals-A and questions-A): the approval card with its thumb-sized buttons in the
//! composer's place, once rather than inline too, and the questions card with its rows.

use super::*;

fn phone_size(cx: &mut VisualTestContext) {
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(390.), px(660.)));
    cx.run_until_parked();
}

/// The mock's plain-named approval options, as an agent that keeps its names short sends
/// them: Allow once, Always allow, Reject.
fn plain_options() -> Vec<agentz_protocol::thread::PermissionOption> {
    [
        ("allow-once", "Allow", acp::PermissionOptionKind::AllowOnce),
        (
            "allow-always",
            "Always Allow",
            acp::PermissionOptionKind::AllowAlways,
        ),
        ("reject", "Reject", acp::PermissionOptionKind::RejectOnce),
    ]
    .into_iter()
    .map(
        |(id, name, kind)| agentz_protocol::thread::PermissionOption {
            id: acp::PermissionOptionId::new(id),
            name: name.into(),
            kind,
        },
    )
    .collect()
}

/// A turn with a pending Execute tool call whose permission request waits.
fn pending_approval(
    view: &Entity<AgentView>,
    options: Vec<agentz_protocol::thread::PermissionOption>,
    cx: &mut VisualTestContext,
) {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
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
                options,
                subagent_card: None,
            }],
            cx,
        );
    });
    cx.run_until_parked();
}

fn permission_responses(client: &Entity<ServerClient>, cx: &mut VisualTestContext) -> Vec<String> {
    sent(client, cx)
        .iter()
        .filter_map(|request| match request {
            Request::RespondToPermission { option_id, .. } => Some(option_id.0.to_string()),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn a_phone_docks_the_approval_once(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    pending_approval(&view, plain_options(), cx);
    phone_size(cx);

    // The approval is in the dock, once: no inline buttons. The composer rests under it, so the
    // turn can still be stopped or told something else.
    let approval = cx
        .debug_bounds("phone-approval")
        .expect("the approval is docked");
    let dock = cx.debug_bounds("phone-dock").expect("the dock is shown");
    assert!(approval.top() >= dock.top() && approval.bottom() <= dock.bottom());
    assert!(cx.debug_bounds("permission-buttons-1").is_none());
    let pill = cx
        .debug_bounds("phone-composer-pill")
        .expect("the composer rests");
    assert!(pill.top() >= dock.bottom());
    assert!(cx.debug_bounds("phone-composer-card").is_none());

    // Writing a message instead leaves one line of it, which brings it back.
    click("phone-composer-pill", cx);
    assert!(cx.debug_bounds("phone-composer-card").is_some());
    assert!(cx.debug_bounds("phone-dock").is_none());
    click("phone-dock-line", cx);
    assert!(cx.debug_bounds("phone-dock").is_some());
    assert!(cx.debug_bounds("phone-composer-card").is_none());

    // Three buttons, 44 px high, equally wide, Deny — Always — Allow from the left.
    let deny = cx.debug_bounds("phone-approval-option-2").expect("Deny");
    let always = cx.debug_bounds("phone-approval-option-1").expect("Always");
    let allow = cx.debug_bounds("phone-approval-option-0").expect("Allow");
    for button in [deny, always, allow] {
        assert_eq!(button.size.height, px(44.));
    }
    let even = |a: gpui::Pixels, b: gpui::Pixels| (a - b).abs() <= px(1.);
    assert!(
        even(deny.size.width, always.size.width),
        "{:?} vs {:?}",
        deny.size.width,
        always.size.width
    );
    assert!(even(always.size.width, allow.size.width));
    assert!(deny.origin.x < always.origin.x);
    assert!(always.origin.x < allow.origin.x);

    // Tapping Allow answers with the allow-once option, and the composer is back.
    click("phone-approval-option-0", cx);
    assert_eq!(permission_responses(&client, cx), vec!["allow-once"]);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_permission_requests_for_test(Vec::new(), cx);
        thread.set_working_for_test(false, cx);
        thread.set_status_for_test(ConnectionStatus::Ready, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("phone-composer-pill").is_some());

    // At 1024: no docked approval, the inline buttons are drawn.
    pending_approval(&view, plain_options(), cx);
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(1024.), px(768.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("phone-approval").is_none());
    assert!(cx.debug_bounds("permission-buttons-1").is_some());
}

#[gpui::test]
fn descriptive_options_stack_full_width(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let options = (0..5)
        .map(|index| agentz_protocol::thread::PermissionOption {
            id: acp::PermissionOptionId::new(format!("option-{index}")),
            name: format!(
                "Yes, and remember this choice for every npm test command number {index}"
            ),
            kind: if index == 4 {
                acp::PermissionOptionKind::RejectOnce
            } else {
                acp::PermissionOptionKind::AllowOnce
            },
        })
        .collect();
    pending_approval(&view, options, cx);
    phone_size(cx);

    let approval = cx
        .debug_bounds("phone-approval")
        .expect("the approval is docked");
    let mut previous_bottom = None;
    let mut width = None;
    for index in 0..5 {
        let selector: &'static str =
            Box::leak(format!("phone-approval-option-{index}").into_boxed_str());
        let button = cx.debug_bounds(selector).expect("the button is drawn");
        assert!(
            button.size.height >= px(44.),
            "each button is at least 44 px high: {:?}",
            button.size.height
        );
        // As wide as the card minus its 12 px padding on each side (and its border).
        let across = approval.size.width - button.size.width;
        assert!(
            across >= px(24.) && across <= px(27.),
            "the button is the card's width minus its padding: {across:?}"
        );
        if let Some(width) = width {
            assert_eq!(button.size.width, width, "the column is one width");
        }
        width = Some(button.size.width);
        if let Some(bottom) = previous_bottom {
            assert!(button.top() >= bottom, "the buttons stack in a column");
        }
        previous_bottom = Some(button.bottom());

        // The long name wraps inside the button: it grows past 44 px and the label's lines
        // stay inside it.
        let label_selector: &'static str =
            Box::leak(format!("phone-approval-option-{index}-label").into_boxed_str());
        let label = cx.debug_bounds(label_selector).expect("the label is drawn");
        assert!(
            button.size.height > px(44.),
            "the long name wraps to grow the button: {:?}",
            button.size.height
        );
        assert!(
            label.top() >= button.top() && label.bottom() <= button.bottom(),
            "the label stays inside the button: {label:?} in {button:?}"
        );
        assert!(
            label.origin.x >= button.origin.x
                && label.origin.x + label.size.width <= button.origin.x + button.size.width,
            "the label stays inside the button horizontally: {label:?} in {button:?}"
        );
    }
}

/// With its machine offline the request stays, and the page says why no answer goes.
#[gpui::test]
fn an_offline_request_says_so(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    phone_size(cx);
    pending_approval(&view, plain_options(), cx);
    assert!(cx.debug_bounds("offline-bar").is_none());
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        client.set_status_for_test(
            crate::server_client::MachineStatus::Reconnecting("connection refused".into()),
            cx,
        )
    });
    cx.run_until_parked();
    let dock = cx.debug_bounds("phone-dock").expect("the request");
    let bar = cx.debug_bounds("offline-bar").expect("why it can't go");
    assert!(dock.bottom() <= bar.top());
}

/// Claude Agent's two questions, one single-select and one multi-select, as
/// `tests/elicitations.rs` writes them.
fn questions_elicitation(tool_call_id: &str) -> agentz_protocol::thread::Elicitation {
    let request = serde_json::from_value(serde_json::json!({
        "mode": "form",
        "sessionId": "session",
        "toolCallId": tool_call_id,
        "message": "Please answer the following questions.",
        "requestedSchema": {"type": "object", "properties": {
            "question_0": {
                "type": "string",
                "title": "Test runner",
                "description": "Which test runner should the tests use?",
                "oneOf": [
                    {"const": "Vitest", "title": "Vitest (Recommended)"},
                    {"const": "Jest", "title": "Jest"},
                ],
            },
            "question_0_custom": {"type": "string", "title": "Other"},
            "question_1": {
                "type": "array",
                "title": "Cases",
                "description": "Which cases should the tests cover?",
                "items": {"anyOf": [
                    {"const": "Empty cart", "title": "Empty cart"},
                    {"const": "Rounding", "title": "Rounding"},
                ]},
            },
            "question_1_custom": {"type": "string", "title": "Other"},
        }},
    }))
    .expect("Claude Agent's questions");
    agentz_protocol::thread::Elicitation {
        id: 1,
        request,
        opened: false,
    }
}

/// A message box opened and left empty gives way to what the agent then asks; one being
/// written in stays, with a line over it that brings the request back.
#[gpui::test]
fn a_request_shows_unless_a_message_is_being_written(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    pending_approval(&view, Vec::new(), cx);
    phone_size(cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let ask = |asks: bool, cx: &mut VisualTestContext| {
        if asks {
            pending_approval(&view, plain_options(), cx);
        } else {
            thread.update(cx, |thread, cx| {
                thread.set_permission_requests_for_test(Vec::new(), cx)
            });
            cx.run_until_parked();
        }
    };

    ask(false, cx);
    click("phone-composer-pill", cx);
    assert!(cx.debug_bounds("phone-composer-card").is_some());
    ask(true, cx);
    assert!(cx.debug_bounds("phone-dock").is_some());

    ask(false, cx);
    click("phone-composer-pill", cx);
    cx.simulate_input("wait");
    cx.run_until_parked();
    ask(true, cx);
    assert!(cx.debug_bounds("phone-dock").is_none());
    click("phone-dock-line", cx);
    assert!(cx.debug_bounds("phone-dock").is_some());
}

#[gpui::test]
fn a_phone_docks_the_question(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let mut entry = work("ask-1", acp::ToolKind::Other, None);
    if let Entry::ToolCall(tool_call) = &mut entry {
        tool_call.title = "Asking for your input".into();
        tool_call.status = acp::ToolCallStatus::Pending;
    }
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![Entry::UserMessage("Write the tests".into()), entry],
            cx,
        );
        thread.set_working_for_test(true, cx);
        thread.update_state_for_test(
            |state| state.elicitations = vec![questions_elicitation("ask-1")],
            cx,
        );
    });
    cx.run_until_parked();
    phone_size(cx);

    // The card is in the dock, not in the conversation list.
    let card = cx
        .debug_bounds("elicitation-card-1")
        .expect("the card is shown");
    let dock = cx.debug_bounds("phone-dock").expect("the dock is shown");
    assert!(card.top() >= dock.top() && card.bottom() <= dock.bottom());
    let conversation = cx
        .debug_bounds("agent-conversation")
        .expect("the conversation is shown");
    assert!(
        card.top() >= conversation.bottom() || card.bottom() <= conversation.top(),
        "the card is not inside the conversation"
    );

    // The rows are thumb-sized, and there is no keyboard hint.
    let choice = cx
        .debug_bounds("elicitation-select-1-question_0-Jest")
        .expect("the choice row is shown");
    assert!(
        choice.size.height >= px(48.),
        "the choice rows are at least 48 px high: {:?}",
        choice.size.height
    );
    assert!(cx.debug_bounds("elicitation-hint-1").is_none());

    // Picking the first question's option goes on to the last step, whose footer has the
    // hint at 1024 while the card has the keys — and not at 390.
    click("elicitation-select-1-question_0-Jest", cx);
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(1024.), px(768.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("phone-dock").is_none());
    assert!(cx.debug_bounds("elicitation-hint-1").is_none());
    view.update_in(cx, |view, window, cx| {
        let card = view.elicitation_cards[0].focus_handle(cx);
        window.focus(&card, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("elicitation-hint-1").is_some());
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(390.), px(660.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("elicitation-hint-1").is_none());

    // Tapping Answer responds as the desktop's Submit does.
    click("elicitation-multi-1-question_1-Rounding", cx);
    let submit = cx
        .debug_bounds("elicitation-submit-1")
        .expect("the Answer button is shown");
    assert_eq!(submit.size.height, px(44.));
    click("elicitation-submit-1", cx);
    let content = sent(&client, cx).iter().find_map(|request| match request {
        Request::RespondToElicitation {
            action: acp::ElicitationAction::Accept(accept),
            ..
        } => accept.content.clone(),
        _ => None,
    });
    assert!(content.is_some(), "the answers are sent");
}
