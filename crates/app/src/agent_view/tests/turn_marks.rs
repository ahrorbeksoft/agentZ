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
        model_changes: Vec::new(),
        outcome,
        ended_at: None,
        failure: None,
    }
}

/// A refused turn ends with a red line naming its agent, Zed's description on hover; one cut
/// at the output limit with a warning after what it wrote, over its footer. A turn that ended as usual has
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
    assert!(
        cut.bottom() <= reply.top(),
        "how it ended is over the reply's buttons, as a failure is"
    );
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

/// A model changed mid-turn draws its divider in the running turn, while neither the working
/// header nor the finished reply's footer renders a visible model label; the model shows only
/// in the reply timestamp's hover tooltip (`design/model-picker-2`, topic 6 A).
#[gpui::test]
fn a_mid_turn_model_change_shows_its_divider_and_hides_turn_model_labels(cx: &mut TestAppContext) {
    use agentz_protocol::thread::{ModelChoice, TurnModelChange};

    let choice = |model: &str, effort: &str| ModelChoice {
        model: Some(model.into()),
        effort: Some(effort.into()),
    };
    let change = |entry| TurnModelChange {
        entry,
        from: choice("Sonnet 5.5", "High"),
        to: choice("Opus 5.5", "High"),
    };
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Speed it up".into()),
                work("npm run build", acp::ToolKind::Execute, None),
            ],
            cx,
        );
        thread.set_working_for_test(true, cx);
        thread.update_state_for_test(
            |state| {
                state.turn_started_entries = 1;
                state.turn_started_on = Some(choice("Sonnet 5.5", "High"));
                state.turn_model_changes = vec![change(2)];
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("turn-model-change-2").is_some());
    assert!(cx.debug_bounds("turn-head-model-1").is_none());

    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Speed it up".into()),
                Entry::AgentMessage("Done.".into()),
            ],
            cx,
        );
        thread.set_working_for_test(false, cx);
        thread.update_state_for_test(
            |state| {
                state.turn_started_on = None;
                state.turn_model_changes = Vec::new();
                state.finished_turns = vec![TurnTime {
                    entries_start: 1,
                    entries_end: 2,
                    duration: Duration::from_secs(3),
                    agent: None,
                    model: Some("Sonnet 5.5".into()),
                    effort: Some("High".into()),
                    model_changes: vec![change(1)],
                    outcome: TurnOutcome::Completed,
                    ended_at: None,
                    failure: None,
                }];
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("reply-footer-model-1").is_none());
}

/// A tool call after the reply comes before the reply's footer, which ends the turn, as in
/// Zed's thread.
#[gpui::test]
fn a_replys_footer_follows_the_work_after_it(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Build the checkout page".into()),
                Entry::AgentMessage("The page builds.".into()),
                work("read-readme", acp::ToolKind::Read, None),
            ],
            cx,
        );
    });
    cx.run_until_parked();
    let reply = cx.debug_bounds("agent-message-1").expect("the reply");
    let call = cx
        .debug_bounds("conversation-row-3")
        .expect("the tool call after it");
    let footer = cx
        .debug_bounds("reply-footer-1")
        .expect("the reply's footer");
    assert!(reply.bottom() <= call.top(), "{reply:?} {call:?}");
    assert!(call.bottom() <= footer.top(), "{call:?} {footer:?}");
}

/// A reply's time is when its turn ended, not its message's time and the time it worked: an
/// agent that waited hours on a command it left running went on in the same turn. A turn that
/// went on with no message of the user's has its time too.
#[gpui::test]
fn a_replys_time_is_when_its_turn_ended(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let sent = crate::clock::now() - Duration::from_secs(5 * 3_600);
    let ended = sent + Duration::from_secs(3 * 3_600);
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Run the long build".into()),
                Entry::AgentMessage("It's built.".into()),
                Entry::AgentMessage("And its tests passed.".into()),
            ],
            cx,
        );
        thread.update_state_for_test(
            |state| {
                state.sent_times = vec![(0, sent)];
                state.finished_turns = vec![
                    TurnTime {
                        ended_at: Some(ended),
                        ..ended_turn(1..2, TurnOutcome::Completed)
                    },
                    TurnTime {
                        ended_at: Some(ended + Duration::from_secs(3_600)),
                        ..ended_turn(2..3, TurnOutcome::Completed)
                    },
                ];
            },
            cx,
        );
    });
    cx.run_until_parked();
    let ended_at = |index| view.read_with(cx, |view, cx| view.reply_ended_at(index, cx));
    assert_eq!(ended_at(1), Some(ended));
    assert_eq!(ended_at(2), Some(ended + Duration::from_secs(3_600)));
}
