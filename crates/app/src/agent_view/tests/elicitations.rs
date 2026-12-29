//! Tests of questions and forms the agent asks, and pages it asks to open.

use super::*;
use crate::form_fields::press_focused;

/// Claude Agent's two questions, as it asks them for JetBrains AIR.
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

/// The agent's own questions show in their card alone, one at a time: the tool call that
/// asks has no row while they wait, a choice of one goes on to the next question, and
/// the last one's button is Submit. Answered, the row is "Asked: …" with the answers
/// under it.
#[gpui::test]
fn questions_ask_one_at_a_time(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let ask = |answer: Option<ToolAnswer>| {
        let mut entry = work("ask-1", acp::ToolKind::Other, None);
        if let Entry::ToolCall(tool_call) = &mut entry {
            tool_call.title = "Asking for your input".into();
            tool_call.status = if answer.is_some() {
                acp::ToolCallStatus::Completed
            } else {
                acp::ToolCallStatus::Pending
            };
            tool_call.answer = answer;
        }
        entry
    };
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![Entry::UserMessage("Write the tests".into()), ask(None)],
            cx,
        );
        thread.set_working_for_test(true, cx);
        thread.update_state_for_test(
            |state| state.elicitations = vec![questions_elicitation("ask-1")],
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("elicitation-card-1").is_some());
    assert!(
        cx.debug_bounds("tool-call-row-1").is_none(),
        "the card is the questions' one title"
    );
    for live in ["work-live-1", "thinking-live"] {
        assert!(
            cx.debug_bounds(live).is_none(),
            "{live}: the agent waits for the user"
        );
    }
    assert!(cx.debug_bounds("elicitation-step-1").is_some());
    assert!(cx.debug_bounds("elicitation-back-1").is_none());
    assert!(
        cx.debug_bounds("elicitation-other-1-question_0_custom")
            .is_some()
    );
    click("elicitation-select-1-question_0-Jest", cx);
    assert!(cx.debug_bounds("elicitation-back-1").is_some());
    assert!(
        cx.debug_bounds("elicitation-multi-1-question_1-Rounding")
            .is_some()
    );
    click("elicitation-back-1", cx);
    assert!(
        cx.debug_bounds("elicitation-select-1-question_0-Jest")
            .is_some()
    );
    click("elicitation-select-1-question_0-Jest", cx);
    click("elicitation-multi-1-question_1-Rounding", cx);
    click("elicitation-submit-1", cx);
    let content = sent(&client, cx).iter().find_map(|request| match request {
        Request::RespondToElicitation {
            action: acp::ElicitationAction::Accept(accept),
            ..
        } => accept.content.clone(),
        _ => None,
    });
    let content = content.expect("the answers are sent");
    assert_eq!(content.len(), 2, "{content:?}");

    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.elicitations.clear(), cx);
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Write the tests".into()),
                ask(Some(ToolAnswer::Answered {
                    asked: Some("Test runner, Cases".into()),
                    answers: vec!["Jest".into(), "Rounding".into()],
                })),
            ],
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("tool-call-row-1").is_some());
    assert!(cx.debug_bounds("tool-call-answer-1").is_some());
}

fn show_elicitation(
    thread: &Entity<AgentThread>,
    request: serde_json::Value,
    cx: &mut VisualTestContext,
) {
    let request = serde_json::from_value(request).expect("an elicitation");
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Go".into())], cx);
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
}

fn elicitation_answers(client: &Entity<ServerClient>, cx: &mut VisualTestContext) -> usize {
    sent(client, cx)
        .iter()
        .filter(|request| matches!(request, Request::RespondToElicitation { .. }))
        .count()
}

/// While a form waits, the running turn doesn't say the agent is thinking: it waits for the
/// user. Answered, it thinks again.
#[gpui::test]
fn a_waiting_form_stands_for_the_thinking_row(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    show_elicitation(
        &thread,
        serde_json::json!({
            "mode": "form",
            "sessionId": "session",
            "message": "Details for the issue",
            "requestedSchema": {
                "type": "object",
                "properties": {"title": {"type": "string", "title": "Title"}},
            },
        }),
        cx,
    );
    thread.update(cx, |thread, cx| thread.set_working_for_test(true, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("elicitation-card-1").is_some());
    assert!(cx.debug_bounds("thinking-live").is_none());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.elicitations.clear(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("thinking-live").is_some());
}

/// A required field's label ends in a red *, Submit does nothing until each is filled,
/// and a wrong value says why as its field loses focus.
#[gpui::test]
fn a_forms_required_fields_are_marked(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    show_elicitation(
        &thread,
        serde_json::json!({
            "mode": "form",
            "sessionId": "session",
            "message": "Details for the issue",
            "requestedSchema": {
                "type": "object",
                "properties": {
                    "title": {"type": "string", "title": "Title"},
                    "estimate": {"type": "integer", "title": "Estimate"},
                },
                "required": ["title"],
            },
        }),
        cx,
    );
    // Only an active window's fields lose focus.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert!(cx.debug_bounds("elicitation-required-title").is_some());
    assert!(cx.debug_bounds("elicitation-required-estimate").is_none());
    click("elicitation-submit-1", cx);
    assert_eq!(elicitation_answers(&client, cx), 0);

    click("elicitation-field-1-estimate", cx);
    cx.simulate_input("soon");
    assert!(cx.debug_bounds("elicitation-error-1-estimate").is_none());
    click("elicitation-field-1-title", cx);
    assert!(
        cx.debug_bounds("elicitation-error-1-estimate").is_some(),
        "the estimate says why as it loses focus"
    );
    assert!(cx.debug_bounds("elicitation-error-1-title").is_none());
    cx.simulate_input("Ship it");
    click("elicitation-submit-1", cx);
    assert_eq!(elicitation_answers(&client, cx), 0, "the estimate is wrong");

    click("elicitation-field-1-estimate", cx);
    cx.simulate_keystrokes("backspace backspace backspace backspace");
    cx.simulate_input("3");
    click("elicitation-submit-1", cx);
    assert_eq!(elicitation_answers(&client, cx), 1);
}

/// A form's text field wraps a long answer onto a second row, then scrolls; a number's
/// stays one row. Neither makes a line break, so Enter still submits.
#[gpui::test]
fn a_forms_text_field_grows_to_two_rows(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    show_elicitation(
        &thread,
        serde_json::json!({
            "mode": "form",
            "sessionId": "session",
            "message": "Details for the issue",
            "requestedSchema": {
                "type": "object",
                "properties": {
                    "title": {"type": "string", "title": "Title"},
                    "estimate": {"type": "integer", "title": "Estimate"},
                },
            },
        }),
        cx,
    );
    let height = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"))
            .size
            .height
    };
    let one_row = height("elicitation-field-1-title", cx);
    assert_eq!(
        one_row,
        crate::controls::FIELD_HEIGHT.to_pixels(cx.update(|window, _| window.rem_size()))
    );
    assert_eq!(height("elicitation-field-1-estimate", cx), one_row);

    click("elicitation-field-1-title", cx);
    cx.simulate_input(&"word ".repeat(40));
    let two_rows = height("elicitation-field-1-title", cx);
    assert!(two_rows > one_row);
    cx.simulate_input(&"word ".repeat(40));
    cx.simulate_keystrokes("shift-enter");
    assert_eq!(height("elicitation-field-1-title", cx), two_rows);

    click("elicitation-field-1-estimate", cx);
    cx.simulate_input("12345678901234567");
    assert_eq!(height("elicitation-field-1-estimate", cx), one_row);

    click("elicitation-field-1-title", cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(elicitation_answers(&client, cx), 1);
    let answered = sent(&client, cx)
        .into_iter()
        .find_map(|request| match request {
            Request::RespondToElicitation { action, .. } => Some(format!("{action:?}")),
            _ => None,
        });
    let answered = answered.expect("the answer");
    assert!(!answered.contains("\\n"), "{answered}");
}

/// A page to open shows its host first, its whole address behind Show Address, and
/// its copy button beside Open.
#[gpui::test]
fn a_page_to_open_shows_its_host_first(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let url = "https://linear.app/oauth/authorize?client_id=8f3c2a&state=Zk2q";
    show_elicitation(
        &thread,
        serde_json::json!({
            "mode": "url",
            "sessionId": "session",
            "elicitationId": "linear-1",
            "url": url,
            "message": "linear needs you to sign in to Linear and allow access.",
        }),
        cx,
    );
    assert!(cx.debug_bounds("elicitation-host-1").is_some());
    assert!(cx.debug_bounds("elicitation-address-1").is_none());
    click("elicitation-show-address-1", cx);
    assert!(cx.debug_bounds("elicitation-address-1").is_some());
    click("elicitation-show-address-1", cx);
    assert!(cx.debug_bounds("elicitation-address-1").is_none());
    click("elicitation-copy-link-1", cx);
    let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some(url));
}

/// Tab and Shift-Tab go through a form's fields, as in Zed's elicitation card.
#[gpui::test]
fn tab_goes_through_a_forms_fields(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let request = serde_json::from_value(serde_json::json!({
        "mode": "form",
        "sessionId": "session",
        "message": "Where should it deploy?",
        "requestedSchema": {"type": "object", "properties": {
            "host": {"type": "string", "title": "Host"},
            "path": {"type": "string", "title": "Path"},
        }},
    }))
    .expect("a form");
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Deploy it".into())], cx);
        thread.set_working_for_test(true, cx);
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
    let card = view.read_with(cx, |view, _| view.elicitation_cards[0].clone());
    let inputs = card.read_with(cx, |card, _| card.text_inputs_for_test());
    assert_eq!(inputs.len(), 2);
    let focused = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            inputs
                .iter()
                .position(|input| input.focus_handle(cx).is_focused(window))
        })
    };
    let first = cx.update(|_, cx| inputs[0].focus_handle(cx));
    cx.update(|window, cx| window.focus(&first, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    assert_eq!(focused(cx), Some(1));
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(focused(cx), Some(0));

    // Past them are Decline and Submit, then × at the top: Tab goes round the card, and
    // says ⏎ submits while it's in it.
    assert!(cx.debug_bounds("elicitation-hint-1").is_some());
    cx.simulate_keystrokes("tab tab");
    assert_eq!(focused(cx), None);
    cx.simulate_keystrokes("tab tab tab");
    assert_eq!(focused(cx), Some(0));

    // Escape goes back to the message editor, and so do the keys once the card is answered.
    let in_editor = |cx: &mut VisualTestContext| {
        view.update_in(cx, |view, window, cx| {
            view.composer.focus_handle(cx).contains_focused(window, cx)
        })
    };
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(in_editor(cx));
    assert!(cx.debug_bounds("elicitation-hint-1").is_none());
    cx.update(|window, cx| window.focus(&first, cx));
    cx.run_until_parked();
    assert!(!in_editor(cx));
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.elicitations.clear(), cx)
    });
    cx.run_until_parked();
    assert!(in_editor(cx));
}

/// The login card is worked from the keyboard: Tab in the message under it goes to its usual
/// way to log in, ↓ on to the others and through them, Enter picks one, and Escape goes back to
/// the message.
#[gpui::test]
fn the_login_card_takes_the_keys_from_the_message(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let method = |id: &str| {
        acp::AuthMethod::Agent(acp::AuthMethodAgent::new(id.to_string(), id.to_string()))
    };
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.status = ConnectionStatus::AuthRequired;
                state.auth_methods = vec![method("one"), method("two")];
            },
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("login-card").is_some());
    let in_message = |cx: &mut VisualTestContext| {
        view.update_in(cx, |view, window, cx| {
            gpui::Focusable::focus_handle(view, cx).contains_focused(window, cx)
        })
    };
    view.update_in(cx, |view, window, cx| {
        window.focus(&gpui::Focusable::focus_handle(view, cx), cx)
    });
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert!(!in_message(cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(in_message(cx));
    cx.simulate_keystrokes("tab down");
    press_focused(cx);
    cx.simulate_keystrokes("down");
    press_focused(cx);
    let login = view.read_with(cx, |view, _| view.login.clone());
    let chosen = login.read_with(cx, |login, _| {
        login
            .chosen_method()
            .map(|method| method.id().0.to_string())
    });
    assert_eq!(chosen.as_deref(), Some("two"));

    // Its step went with what had the keys, which stay in the card: Tab goes on in it.
    login.update(cx, |login, cx| login.back(cx));
    cx.run_until_parked();
    assert!(!in_message(cx));
    cx.simulate_keystrokes("tab");
    press_focused(cx);
    let chosen = login.read_with(cx, |login, _| {
        login
            .chosen_method()
            .map(|method| method.id().0.to_string())
    });
    assert_eq!(chosen.as_deref(), Some("one"));
}
