//! Tests of what the agent left running: t3code's line at the end of the conversation, with
//! Details unfolding the rows under it once there's more than one task or the line is cut off,
//! and Stop once the turn is over.

use std::time::Duration;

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
        started_at: crate::clock::now() - Duration::from_secs(125),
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

    // Two have Details, which unfolds a row for each under the line, with its own Stop, and
    // folds them again.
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
    assert!(cx.debug_bounds("background-work-rows").is_none());
    cx.simulate_click(details.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let line = cx.debug_bounds("background-work-line").expect("the line");
    let rows = cx
        .debug_bounds("background-work-rows")
        .expect("Details unfolds the rows");
    assert!(rows.top() >= line.bottom(), "the rows hang under the line");
    assert!(cx.debug_bounds("stop-background-task-0").is_some());
    assert!(cx.debug_bounds("stop-background-task-1").is_some());
    let hide = cx
        .debug_bounds("background-work-details")
        .expect("Hide in Details' place");
    cx.simulate_click(hide.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("background-work-rows").is_none());
    let details = cx.debug_bounds("background-work-details").expect("Details");
    cx.simulate_click(details.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("background-work-rows").is_some());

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

/// One task's rows only repeat its line, so Details shows for it only when its name is cut
/// off: written over several lines, or too long for the line.
#[gpui::test]
fn details_shows_for_one_task_whose_name_is_cut_off(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let set_name = |name: &str, cx: &mut VisualTestContext| {
        let name = name.to_string();
        thread.update(cx, |thread, cx| {
            thread.set_entries_for_test(vec![Entry::UserMessage("Watch it".into())], cx);
            thread.update_state_for_test(
                |state| {
                    let mut task = shell("watch", true);
                    task.name = name.into();
                    state.background_tasks = vec![task];
                },
                cx,
            )
        });
        cx.run_until_parked();
    };

    set_name("./watch.sh", cx);
    assert!(cx.debug_bounds("background-work-line").is_some());
    assert!(cx.debug_bounds("background-work-details").is_none());

    set_name("python3 - <<'EOF'\nimport time\nEOF", cx);
    assert!(cx.debug_bounds("background-work-details").is_some());

    set_name(&format!("./watch.sh {}", "--verbose ".repeat(200)), cx);
    let details = cx
        .debug_bounds("background-work-details")
        .expect("Details shows for a name the line cuts off");
    cx.simulate_click(details.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("background-task-name-0").is_some());

    // Once the work ends, the next starts folded.
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.background_tasks.clear(), cx)
    });
    cx.run_until_parked();
    set_name("./watch.sh", cx);
    assert!(cx.debug_bounds("background-work-rows").is_none());
    assert!(cx.debug_bounds("background-work-details").is_none());
}
