//! Tests of the rows a conversation keeps between messages: a turn refused or cut at the
//! output limit, and where the agent was updated.

use super::*;

fn ended_turn(range: Range<usize>, outcome: TurnOutcome) -> TurnTime {
    TurnTime {
        entries_start: range.start,
        entries_end: range.end,
        duration: Duration::from_secs(41),
        agent: Some(ThreadAgent {
            agent_id: "mock".into(),
            name: "Claude Agent".into(),
            account: None,
        }),
        model: None,
        effort: None,
        outcome,
        ended_at: None,
    }
}

/// A refused turn ends with a red line naming its agent, Zed's description on hover; one cut
/// at the output limit with a warning after what it wrote. A turn that ended as usual has
/// neither.
#[gpui::test]
fn refused_and_cut_turns_end_with_a_row(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Save their session cookies.".into()),
                Entry::UserMessage("Write the migration.".into()),
                Entry::AgentMessage("Here's the migration: ALTER TABLE".into()),
                Entry::UserMessage("Thanks".into()),
                Entry::AgentMessage("You're welcome.".into()),
            ],
            cx,
        );
        thread.update_state_for_test(
            |state| {
                state.finished_turns = vec![
                    ended_turn(1..1, TurnOutcome::Refused),
                    ended_turn(2..3, TurnOutcome::OutputLimit),
                    ended_turn(4..5, TurnOutcome::Completed),
                ]
            },
            cx,
        );
    });
    cx.run_until_parked();

    let refused = cx
        .debug_bounds("turn-end-0")
        .expect("the refused turn's row");
    let first = cx
        .debug_bounds("conversation-row-1")
        .expect("the refused message");
    let second = cx
        .debug_bounds("conversation-row-3")
        .expect("the next message");
    assert!(first.bottom() <= refused.top() && refused.bottom() <= second.top());
    let cut = cx.debug_bounds("turn-end-1").expect("the cut turn's row");
    let reply = cx
        .debug_bounds("reply-footer-2")
        .expect("the cut reply's footer");
    assert!(reply.bottom() <= cut.top());
    assert!(cx.debug_bounds("turn-end-2").is_none());

    assert!(cx.debug_bounds("turn-end-description-0").is_none());
    let line = cx
        .debug_bounds("turn-end-line-0")
        .expect("the refused turn's line");
    cx.simulate_mouse_move(line.center(), None, gpui::Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.debug_bounds("turn-end-description-0").is_some());
}

/// Where the agent was updated, a divider follows what came before, and the next message
/// comes after it.
#[gpui::test]
fn an_agent_update_shows_a_divider_where_it_happened(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Fix the flaky login test".into()),
                Entry::AgentMessage("Fixed.".into()),
                Entry::UserMessage("Now the signup test".into()),
            ],
            cx,
        );
        thread.update_state_for_test(
            |state| {
                state.agent_updates = vec![agentz_protocol::thread::AgentUpdate {
                    entry: 2,
                    agent_id: "mock".into(),
                    name: "Claude Agent".into(),
                    version: "0.34.0".into(),
                }]
            },
            cx,
        );
    });
    cx.run_until_parked();
    let divider = cx.debug_bounds("agent-update-0").expect("the divider");
    let reply = cx
        .debug_bounds("reply-footer-1")
        .expect("the reply's footer");
    let next = cx
        .debug_bounds("conversation-row-4")
        .expect("the next message");
    assert!(reply.bottom() <= divider.top() && divider.bottom() <= next.top());
}
