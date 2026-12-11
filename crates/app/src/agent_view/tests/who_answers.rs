//! Tests of the who-answers chip: the agents in its menu, a pick made mid-turn, and the
//! subthread composer.

use super::*;

/// While another agent waits for the running turn to end, the chip's menu offers the agents
/// alone: the next agent's models aren't known until its session opens.
#[gpui::test]
fn a_mid_turn_agent_pick_shows_the_next_agent_and_only_agent_rows(cx: &mut TestAppContext) {
    let mut snapshot = snapshot(None);
    snapshot.threads[1].next_agent = Some(projects::NextAgent {
        agent_id: "codex".into(),
        account: None,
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
        Some((AgentId::new("codex"), None))
    );
    click_on("who-answers", cx);
    assert!(cx.debug_bounds("thread-agent-mock").is_some());
    assert!(cx.debug_bounds("thread-agent-codex").is_some());
    assert!(cx.debug_bounds("model-opus").is_none());
    assert!(cx.debug_bounds("model-sonnet").is_none());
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
