//! Tests of what opens and closes in the conversation moving its height over 200 ms
//! (`animated_height`, `agent_view/motion.rs`), and snapping under Reduce motion.

use super::*;

fn a_command_and_its_reply(cx: &mut TestAppContext) -> (Entity<AgentView>, &mut VisualTestContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Run the tests".into()),
                tool_call(acp::ToolCallStatus::Completed),
                Entry::AgentMessage("They pass.".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    (view, cx)
}

/// Clicks without waiting for what it opens to finish moving.
fn click_now(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
}

/// Moves the clock on and draws the frame that time asks for.
fn after(duration: Duration, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(duration);
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
}

fn reply_top(cx: &mut VisualTestContext) -> gpui::Pixels {
    cx.debug_bounds("agent-message-2")
        .expect("the reply under the command")
        .top()
}

/// A tool call's details grow over 200 ms, ease-out, so the reply under it slides down
/// instead of jumping, and closing them slides it back up the same way.
#[gpui::test]
fn a_tool_calls_details_slide_what_is_under_them(cx: &mut TestAppContext) {
    let (view, cx) = a_command_and_its_reply(cx);
    open_work(&view, cx);
    let closed = reply_top(cx);

    click_now("tool-call-row-1", cx);
    after(Duration::from_millis(50), cx);
    let early = reply_top(cx);
    after(Duration::from_millis(250), cx);
    let opened = reply_top(cx);
    assert!(
        closed < early && early < opened,
        "the reply slides down: {closed:?} → {early:?} → {opened:?}"
    );
    assert!(cx.debug_bounds("tool-call-output-1").is_some());

    click_now("tool-call-row-1", cx);
    after(Duration::from_millis(50), cx);
    let closing = reply_top(cx);
    after(Duration::from_millis(250), cx);
    assert!(
        closed < closing && closing < opened,
        "the reply slides back up: {opened:?} → {closing:?}"
    );
    assert_eq!(reply_top(cx), closed);
    assert!(cx.debug_bounds("tool-call-output-1").is_none());
}

/// A thought opens and closes as a tool call does.
#[gpui::test]
fn a_thought_slides_what_is_under_it(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    show_thinking(cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Total it".into()),
                Entry::AgentThought("Sum first.\n\nThen round once.\n\nThen test it.".into()),
                Entry::AgentMessage("Done.".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    open_work(&view, cx);
    let closed = reply_top(cx);

    click_now("thinking-row-1", cx);
    after(Duration::from_millis(50), cx);
    let early = reply_top(cx);
    after(Duration::from_millis(250), cx);
    let opened = reply_top(cx);
    assert!(
        closed < early && early < opened,
        "the reply slides down: {closed:?} → {early:?} → {opened:?}"
    );

    click_now("thinking-row-1", cx);
    after(Duration::from_millis(50), cx);
    assert!(
        cx.debug_bounds("thinking-content-1").is_some(),
        "the thought stays while it shrinks"
    );
    let closing = reply_top(cx);
    after(Duration::from_millis(250), cx);
    assert!(closed < closing && closing < opened, "{closing:?}");
    assert_eq!(reply_top(cx), closed);
    assert!(cx.debug_bounds("thinking-content-1").is_none());
}

/// A turn's folded work keeps its rows while they shrink, and drops them once they're gone.
#[gpui::test]
fn a_folding_turn_keeps_its_work_until_it_has_shrunk(cx: &mut TestAppContext) {
    let (_view, cx) = a_command_and_its_reply(cx);
    let folded = reply_top(cx);
    click_now("turn-head-1", cx);
    after(Duration::from_millis(50), cx);
    let opening = reply_top(cx);
    after(Duration::from_millis(250), cx);
    let opened = reply_top(cx);
    assert!(
        folded < opening && opening < opened,
        "the turn's work grows: {folded:?} → {opening:?} → {opened:?}"
    );

    click_now("turn-head-1", cx);
    after(Duration::from_millis(50), cx);
    assert!(
        cx.debug_bounds("tool-call-row-1").is_some(),
        "the work stays while it shrinks"
    );
    let folding = reply_top(cx);
    assert!(folded < folding && folding < opened, "{folding:?}");
    after(Duration::from_millis(250), cx);
    assert!(cx.debug_bounds("tool-call-row-1").is_none());
    assert_eq!(reply_top(cx), folded);
}

/// Under Reduce motion, what opens is at its full height in the first frame.
#[gpui::test]
fn reduced_motion_opens_at_once(cx: &mut TestAppContext) {
    let (view, cx) = a_command_and_its_reply(cx);
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| settings.reduce_motion = crate::app_settings::ReduceMotion::On,
                cx,
            )
        })
    });
    open_work(&view, cx);
    let closed = reply_top(cx);
    click_now("tool-call-row-1", cx);
    let opened = reply_top(cx);
    assert!(closed < opened);
    after(Duration::from_millis(250), cx);
    assert_eq!(reply_top(cx), opened, "nothing moved after the first frame");

    click_now("turn-head-1", cx);
    assert!(cx.debug_bounds("tool-call-row-1").is_none());
}
