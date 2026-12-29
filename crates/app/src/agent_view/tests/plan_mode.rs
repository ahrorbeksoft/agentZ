//! Tests of where the `Plan ×` pill goes back to when its view never saw the thread's mode, as
//! after a restart of the app: never to a mode that stops asking unless the thread was in it.

use super::models::config_values_sent;
use super::*;

/// Opens the thread in Plan mode, which it entered from `before`, clicks the pill and answers
/// the mode it set.
fn mode_after_plan(before: Option<&str>, cx: &mut TestAppContext) -> Vec<String> {
    let mut snapshot = snapshot(None);
    snapshot.threads[1].mode_before_plan = before.map(str::to_string);
    let (view, cx) = open_in(snapshot, 2, false, cx);
    let (thread, client) = view.read_with(cx, |view, _| (view.thread.clone(), view.client.clone()));
    // Claude Agent's modes, with its bypass first.
    let options: Vec<acp::SessionConfigOption> = serde_json::from_value(serde_json::json!([
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
         "currentValue": "plan",
         "options": [{"value": "bypassPermissions", "name": "Bypass Permissions"},
                     {"value": "acceptEdits", "name": "Accept Edits"},
                     {"value": "default", "name": "Manual"},
                     {"value": "plan", "name": "Plan"}]},
    ]))
    .expect("mode options");
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.config_options = options, cx)
    });
    cx.run_until_parked();
    click_on("composer-mode-plan", cx);
    config_values_sent(&client, "mode", cx)
}

#[gpui::test]
fn plan_mode_is_left_for_one_that_asks(cx: &mut TestAppContext) {
    assert_eq!(mode_after_plan(None, cx), ["default"]);
}

#[gpui::test]
fn plan_mode_is_left_for_the_mode_the_thread_was_in(cx: &mut TestAppContext) {
    assert_eq!(mode_after_plan(Some("acceptEdits"), cx), ["acceptEdits"]);
}
