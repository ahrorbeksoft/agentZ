//! Tests of the who-answers chip: which agents its menu offers, and the subthread composer.

use super::*;

fn install_mock_and_codex(view: &Entity<AgentView>, cx: &mut VisualTestContext) {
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
}

/// Gives the thread a model choice, so the chip's menu has the rows a real composer's does.
fn install_model_choice(thread: &Entity<AgentThread>, cx: &mut VisualTestContext) {
    let options: Vec<acp::SessionConfigOption> = serde_json::from_value(serde_json::json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": "sonnet",
         "options": [{"value": "opus", "name": "Opus 5.5"},
                     {"value": "sonnet", "name": "Sonnet 4.6"}]},
    ]))
    .expect("options");
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.config_options = options, cx)
    });
}

/// A subthread agentZ delegated can go on with another agent, as any thread can
/// (`design/composer-subthreads`, topic 9 A): its chip lists the agents beside its models.
#[gpui::test]
fn a_subthreads_chip_offers_other_agents(cx: &mut TestAppContext) {
    let (view, cx) = open_in(subthreads_snapshot(&[10]), 10, false, cx);
    install_mock_and_codex(&view, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    install_model_choice(&thread, cx);
    cx.run_until_parked();

    click_on("who-answers", cx);
    assert!(cx.debug_bounds("thread-agent-mock").is_some());
    assert!(cx.debug_bounds("thread-agent-codex").is_some());
    assert!(cx.debug_bounds("manage-agents").is_some());
    assert!(cx.debug_bounds("model-opus").is_some());
}

/// Switching agents is between turns again: while one runs, the menu doesn't offer them.
#[gpui::test]
fn a_working_threads_chip_doesnt_offer_other_agents(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    install_mock_and_codex(&view, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    install_model_choice(&thread, cx);
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx);
        thread.set_working_for_test(true, cx);
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, cx| view.thread.read(cx).is_working()));

    click_on("who-answers", cx);
    assert!(cx.debug_bounds("thread-agent-mock").is_none());
    assert!(cx.debug_bounds("thread-agent-codex").is_none());
    assert!(cx.debug_bounds("new-thread-agent-mock").is_none());
    assert!(cx.debug_bounds("new-thread-agent-codex").is_none());
    assert!(cx.debug_bounds("manage-agents").is_none());
    assert!(cx.debug_bounds("model-opus").is_some());
    assert!(cx.debug_bounds("model-picker").is_some());
    dismiss_menu(cx);
    assert!(cx.debug_bounds("model-picker").is_none());

    thread.update(cx, |thread, cx| thread.set_working_for_test(false, cx));
    cx.run_until_parked();
    assert!(!view.read_with(cx, |view, cx| view.thread.read(cx).is_working()));
    click_on("who-answers", cx);
    assert!(cx.debug_bounds("model-picker").is_some());
    assert!(cx.debug_bounds("thread-agent-mock").is_some());
    assert!(cx.debug_bounds("thread-agent-codex").is_some());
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
