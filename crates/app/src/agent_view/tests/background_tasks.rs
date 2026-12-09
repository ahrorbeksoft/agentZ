//! Tests of what the agent left running: a shell it waits on keeps the thread working at the
//! end of the conversation, and the rest stays in the panel above the composer.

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

/// `design/subthreads-3/`, topic 5 C: the count on the Working row opens the shells. Once the
/// turn is over, a shell the agent waits on keeps that row at the end of the conversation.
#[gpui::test]
fn a_shell_the_agent_waits_on_keeps_the_working_row(cx: &mut TestAppContext) {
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
    assert!(cx.debug_bounds("background-wait-row").is_some());
    assert!(cx.debug_bounds("working-shells").is_some());
    assert!(cx.debug_bounds("background-tasks-summary").is_none());

    // A dev server it doesn't wait on stays in the panel, and the thread doesn't work.
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| state.background_tasks = vec![shell("dev-server", false)],
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("background-wait-row").is_none());
    assert!(cx.debug_bounds("background-tasks-summary").is_some());

    // While a turn runs, its own Working row has the count.
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| state.background_tasks = vec![shell("watch", true)],
            cx,
        );
        thread.set_working_for_test(true, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("background-wait-row").is_none());
    assert!(cx.debug_bounds("working-shells").is_some());
}
