//! Tests of the who-answers chip: the agent and account rows in its model picker, a pick
//! made mid-turn, and the subthread composer.

use super::*;

/// While another agent waits for the running turn to end, the chip shows it. The picker still
/// offers every agent and account as cascade rows; their models come from what their accounts
/// last knew.
#[gpui::test]
fn a_mid_turn_agent_pick_shows_the_next_agent_and_the_cascade_rows(cx: &mut TestAppContext) {
    let mut snapshot = snapshot(None);
    snapshot.threads[1].next_agent = Some(projects::NextAgent {
        agent_id: "codex".into(),
        account: Some(AccountId(1)),
        config_options: Vec::new(),
    });
    let (view, cx) = open_in(snapshot, 2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    cx.update(|_, cx| install_agents(&client, &[("mock", "Mock"), ("codex", "Codex")], cx));
    client.update(cx, |client, cx| {
        client.set_accounts_for_test(
            [
                (AgentId::new("mock"), first_account(None)),
                (AgentId::new("codex"), first_account(None)),
            ]
            .into(),
            cx,
        )
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let options: Vec<acp::SessionConfigOption> = serde_json::from_value(serde_json::json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": "sonnet",
         "options": [{"value": "opus", "name": "Opus 5.5"},
                     {"value": "sonnet", "name": "Sonnet 4.6"}]},
    ]))
    .expect("options");
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx);
        thread.set_working_for_test(true, cx);
        thread.update_state_for_test(|state| state.config_options = options, cx);
    });
    assert_eq!(
        view.read_with(cx, |view, cx| view.shown_agent(cx)),
        Some((AgentId::new("codex"), Some(AccountId(1))))
    );
    click_on("who-answers", cx);
    assert!(cx.debug_bounds("picker-target-mock-1").is_some());
    assert!(cx.debug_bounds("picker-target-codex-1").is_some());
    assert!(cx.debug_bounds("picker-models-0").is_none());
    assert!(cx.debug_bounds("picker-model-0-opus").is_none());
}

/// A subthread delegated here can be messaged, and its composer says so
/// (`design/composer-subthreads`, topic 9).
#[gpui::test]
fn a_subthreads_composer_has_its_placeholder(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 10, false, cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("composer").is_some());
    let placeholder = view.read_with(cx, |view, cx| {
        view.composer.read(cx).placeholder().to_string()
    });
    assert_eq!(placeholder, "Message the subthread…");
}
