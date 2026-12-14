//! Tests of the picker's agent tabs: opening another agent's tab picks it for the composer,
//! and a tab whose agent hasn't started offers the efforts of the model it starts on.

use super::*;

use crate::model_picker::{model_and_effort, select_choices, session_start_options};
use agentz_protocol::agents::AgentSettings;

/// Opening Codex's tab moves the composer to Codex on the model its tab checks, without a
/// model being clicked; reopening the current agent's tab picks nothing.
#[gpui::test]
fn opening_another_agents_tab_picks_it(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    let requests = record_switch_requests(&client, cx);

    click_on("who-answers", cx);
    click_selector("picker-target-mock-1", cx);
    assert!(
        !requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::SwitchAgent { .. })),
        "the current agent's tab is only a tab"
    );

    click_selector("picker-target-codex-1", cx);
    assert!(cx.debug_bounds("model-picker").is_some());
    assert!(requests.borrow().iter().any(|request| matches!(
        request,
        Request::SwitchAgent { agent_id, config_options, .. }
            if agent_id == &AgentId::new("codex")
                && config_options.iter().any(|(id, value)| id == "model" && value == "gpt-5")
    )));
}

fn efforts_of(options: &[acp::SessionConfigOption]) -> (Vec<String>, String) {
    let (_, effort) = model_and_effort(options);
    let acp::SessionConfigKind::Select(select) = &effort.expect("an effort setting").kind else {
        panic!("a select");
    };
    (
        select_choices(&select.options)
            .into_iter()
            .map(|(_, value, _)| value.0.to_string())
            .collect(),
        select.current_value.0.to_string(),
    )
}

fn efforts(values: &[&str]) -> Vec<(String, String)> {
    values
        .iter()
        .map(|value| (value.to_string(), value.to_uppercase()))
        .collect()
}

/// Devin's last session ran SWE-2 (Medium to Max), and the account starts on Gemini 4 Neon,
/// which offers Low to XHigh: the tab offers Gemini's, never SWE-2's Max.
#[test]
fn a_tab_offers_the_efforts_of_the_model_it_starts_on() {
    let mut settings = AgentSettings {
        known_config_options: fusion::devin_options("swe-2-high"),
        ..AgentSettings::default()
    };
    settings.last_config_options.insert(
        "model".into(),
        acp::SessionConfigOptionValue::value_id("gemini-4-neon-high"),
    );
    settings.model_efforts.insert(
        "gemini-4-neon-high".into(),
        efforts(&["low", "medium", "high", "xhigh"]),
    );
    assert_eq!(
        efforts_of(&session_start_options(&settings)),
        (
            vec!["low".into(), "medium".into(), "high".into(), "xhigh".into()],
            "high".into()
        )
    );

    // A last effort the model offers is kept; one it doesn't falls to the effort its value
    // starts on.
    settings.last_config_options.insert(
        "effort".into(),
        acp::SessionConfigOptionValue::value_id("low"),
    );
    assert_eq!(efforts_of(&session_start_options(&settings)).1, "low");
    settings.last_config_options.insert(
        "effort".into(),
        acp::SessionConfigOptionValue::value_id("max"),
    );
    assert_eq!(efforts_of(&session_start_options(&settings)).1, "high");

    // A model never seen keeps what the last session offered.
    settings.model_efforts.clear();
    assert_eq!(
        efforts_of(&session_start_options(&settings)).0,
        ["medium", "high", "max"]
    );
}
