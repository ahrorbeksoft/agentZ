//! Tests of what the agent left running: t3code's line at the end of the conversation, with
//! Details once there's more than one task, and Stop once the turn is over.

use std::time::{Duration, SystemTime};

use agentz_protocol::thread::{BackgroundTask, BackgroundTaskKind};

use super::*;

fn shell(id: &str, awaited: bool) -> BackgroundTask {
    BackgroundTask {
        id: id.to_string().into(),
        name: format!("./{id}.sh").into(),
        kind: BackgroundTaskKind::Shell,
        tool_call_id: Some(acp::ToolCallId::new(id)),
        awaited,
        can_stop: true,
        stopping: false,
        started_at: SystemTime::now() - Duration::from_secs(125),
    }
}

#[gpui::test]
fn background_work_ends_the_conversation(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Check PC-41".into()),
                Entry::AgentMessage("Watching for it to come online.".into()),
            ],
            cx,
        );
        thread.update_state_for_test(
            |state| state.background_tasks = vec![shell("watch", true)],
            cx,
        );
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("background-work-line").is_some());
    assert!(cx.debug_bounds("background-work-stop").is_some());
    // One task's line says it all.
    assert!(cx.debug_bounds("background-work-details").is_none());

    // Two have Details, which lists each with its own Stop.
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| state.background_tasks = vec![shell("watch", true), shell("dev", false)],
            cx,
        )
    });
    cx.run_until_parked();
    let details = cx
        .debug_bounds("background-work-details")
        .expect("Details shows for two tasks");
    cx.simulate_click(details.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("background-tasks-popover").is_some());
    assert!(cx.debug_bounds("stop-background-task-1").is_some());

    // While a turn runs the line stays, and the composer's Stop is the one for the turn.
    thread.update(cx, |thread, cx| thread.set_working_for_test(true, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("background-work-line").is_some());

    // Nothing left running, no line.
    thread.update(cx, |thread, cx| {
        thread.set_working_for_test(false, cx);
        thread.update_state_for_test(|state| state.background_tasks.clear(), cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("background-work-line").is_none());
}
