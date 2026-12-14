//! Tests of the conversation's MCP sign-in cards (design/mcp-auth topics 3–4): the card a
//! waiting add call holds, the notice when a sign-in ran out, and the quiet line either
//! settles into.

use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::mcp_sign_in::{McpSignInCard, McpSignInRequest};

use super::*;

fn card(entry: usize, requested_by: Option<&str>) -> McpSignInCard {
    McpSignInCard {
        entry,
        server: "linear".into(),
        url: "https://mcp.linear.app/mcp".into(),
        requested_by: requested_by.map(Into::into),
        turn_started_at: None,
        waiting: requested_by.is_some(),
        signed_in: false,
        notify_on_sign_in: false,
        url_fingerprint: String::new(),
    }
}

/// Counts the sign-in dialogs the view asks the shell to open.
fn watch_sign_ins(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> Rc<RefCell<usize>> {
    let opened: Rc<RefCell<usize>> = Rc::default();
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::OpenMcpSignIn(_) = event {
                *opened.borrow_mut() += 1;
            }
        })
        .detach();
    });
    opened
}

/// While the add call waits, its card sits under it with Not now, which lets the call go
/// on, and Sign In, which opens the sign-in; signed in, it settles to a quiet line.
#[gpui::test]
fn a_waiting_call_shows_its_card_under_it(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let opened = watch_sign_ins(&view, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Hook up Linear".into()),
                Entry::AgentMessage("I'll add Linear's MCP server to agentZ.".into()),
                tool_call(acp::ToolCallStatus::InProgress),
            ],
            cx,
        );
        thread.update_state_for_test(
            |state| state.mcp_sign_in_cards = vec![card(2, Some("call-1"))],
            cx,
        );
    });
    cx.run_until_parked();

    let card_bounds = cx
        .debug_bounds("mcp-sign-in-card-0")
        .expect("the waiting card");
    let call = cx
        .debug_bounds("conversation-row-2")
        .expect("the waiting call keeps its own row");
    assert!(call.bottom() <= card_bounds.top());
    assert!(cx.debug_bounds("mcp-sign-in-authenticate-0").is_none());

    click("mcp-sign-in-not-now-0", cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    assert!(
        sent(&client, cx).contains(&Request::McpSignIn(McpSignInRequest::NotNow {
            thread_id: ThreadId(2),
            server: "linear".into(),
            tool_call_id: "call-1".into(),
        }))
    );
    click("mcp-sign-in-sign-in-0", cx);
    assert_eq!(*opened.borrow(), 1);

    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.mcp_sign_in_cards[0].waiting = false;
                state.mcp_sign_in_cards[0].signed_in = true;
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mcp-sign-in-card-0").is_none());
    assert!(cx.debug_bounds("mcp-sign-in-settled-0").is_some());
}

/// A sign-in that ran out mid-turn: the failed call is followed by a notice with
/// Authenticate and no Not now, since nothing waits on it.
#[gpui::test]
fn an_ended_sign_in_shows_a_notice_with_authenticate(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let opened = watch_sign_ins(&view, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Triage this week's Linear bugs".into()),
                Entry::AgentMessage("I'll start by listing this week's issues.".into()),
                tool_call(acp::ToolCallStatus::Failed),
            ],
            cx,
        );
        thread.update_state_for_test(|state| state.mcp_sign_in_cards = vec![card(2, None)], cx);
    });
    cx.run_until_parked();

    assert!(cx.debug_bounds("mcp-sign-in-card-0").is_some());
    assert!(cx.debug_bounds("mcp-sign-in-not-now-0").is_none());
    click("mcp-sign-in-authenticate-0", cx);
    assert_eq!(*opened.borrow(), 1);
}
