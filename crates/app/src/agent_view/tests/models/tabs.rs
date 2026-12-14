//! Tests of the picker's agent tabs: opening another agent's tab only shows its models,
//! and a tab whose agent hasn't started offers the efforts of the model it starts on.

use super::*;

use crate::model_picker::{model_and_effort, select_choices, session_start_options};
use agentz_protocol::agents::AgentSettings;

/// Opening Codex's tab shows its models and changes nothing: the composer stays on its
/// agent and model, Codex's default model is neither checked nor highlighted, and its
/// settings show dimmed. Clicking one of Codex's models is what switches; the composer's own
/// tab is marked in the rail, and Escape closes the picker from any tab.
#[gpui::test]
fn opening_another_agents_tab_picks_nothing(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    let requests = record_switch_requests(&client, cx);
    let switched = |requests: &Rc<RefCell<Vec<Request>>>| {
        requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::SwitchAgent { .. }))
    };

    click_on("who-answers", cx);
    click_selector("picker-target-codex-1", cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-picker").is_some());
    assert!(!switched(&requests), "a tab is only a tab");
    assert!(
        cx.debug_bounds("picker-checked").is_none(),
        "Codex's default model isn't checked"
    );
    let highlighted = view.update(cx, |view, cx| {
        let open = view.open_model_picker.borrow();
        open.as_ref()
            .and_then(|(_, picker)| picker.upgrade())
            .expect("the picker")
            .read(cx)
            .highlighted_row()
    });
    assert_eq!(highlighted, 0, "the first row, not Codex's default");

    assert!(
        cx.debug_bounds("model-picker-options-dimmed").is_some(),
        "Codex's settings are its defaults, dimmed"
    );
    assert!(
        cx.debug_bounds("picker-target-current-mock-1").is_some(),
        "the composer's own tile is marked"
    );
    assert!(cx.debug_bounds("picker-target-current-codex-1").is_none());

    // Back on the composer's own tab, nothing was picked either.
    click_selector("picker-target-mock-1", cx);
    cx.run_until_parked();
    assert!(!switched(&requests), "going back picked nothing");
    assert!(
        cx.debug_bounds("picker-checked").is_some(),
        "the composer's model is checked"
    );
    assert!(cx.debug_bounds("model-picker-options-dimmed").is_none());

    // Escape closes the picker, from any tab.
    click_selector("picker-target-codex-1", cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-picker").is_none());
    assert!(!switched(&requests));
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
