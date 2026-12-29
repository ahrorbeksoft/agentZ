//! Tests of the picker's agent tabs: opening another agent's tab only shows its models,
//! and a tab whose agent hasn't started offers the efforts of the model it starts on.

use super::*;

use crate::model_picker::{
    TabPicks, devin, model_and_effort, select_choices, session_start_options,
    session_start_options_with_overrides,
};
use agentz_protocol::agents::AgentSettings;
use agentz_protocol::models::ModelPreferences;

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
    assert!(
        cx.debug_bounds("model-picker-header-model").is_none(),
        "another agent's tab names no selected model in the right header"
    );
    let highlighted = view.update(cx, |view, cx| {
        let open = view.open_model_picker.borrow();
        open.as_ref()
            .and_then(|(_, picker)| picker.upgrade())
            .expect("the picker")
            .read(cx)
            .highlighted_row()
    });
    assert_eq!(
        highlighted, None,
        "no row highlighted on another agent's tab"
    );

    // Pressing Enter while nothing is highlighted picks nothing.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        !switched(&requests),
        "Enter with no highlight switches nothing"
    );

    // Arrow down starts highlighting at row 0.
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    let after_down = view.update(cx, |view, cx| {
        let open = view.open_model_picker.borrow();
        open.as_ref()
            .and_then(|(_, picker)| picker.upgrade())
            .expect("the picker")
            .read(cx)
            .highlighted_row()
    });
    assert_eq!(after_down, Some(0));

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
    assert!(
        cx.debug_bounds("model-picker-header-model").is_some(),
        "the composer's own tab names its model in the right header"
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

/// Pending picks (just clicked for a starting draft or agent switch) override even Settings
/// defaults and resolve the picked model's own efforts immediately.
#[test]
fn pending_model_override_shows_picked_model_and_its_efforts() {
    let mut settings = AgentSettings {
        known_config_options: fusion::devin_options("swe-2-high"),
        ..AgentSettings::default()
    };
    settings.default_config_options.insert(
        "model".into(),
        acp::SessionConfigOptionValue::value_id("swe-2-high"),
    );
    settings.model_efforts.insert(
        "gemini-4-neon-high".into(),
        efforts(&["low", "medium", "high", "xhigh"]),
    );
    let options = session_start_options_with_overrides(
        &settings,
        &[("model".into(), "gemini-4-neon-high".into())],
    );
    let (model, _) = model_and_effort(&options);
    let acp::SessionConfigKind::Select(select) = &model.expect("model").kind else {
        panic!("select");
    };
    assert_eq!(select.current_value.0.as_ref(), "gemini-4-neon-high");
    assert_eq!(
        efforts_of(&options),
        (
            vec!["low".into(), "medium".into(), "high".into(), "xhigh".into()],
            "high".into()
        )
    );
}

/// Changing a Devin fusion lead's sidekick keeps the lead in its user-ordered position rather
/// than jumping it to the end of the Fusion section.
#[test]
fn devin_fusion_lead_order_is_stable_across_sidekick_changes() {
    let options = fusion::devin_options("fusion-claude-sonnet-5-5-high-sidekick-swe-2-high");
    let (model, _) = model_and_effort(&options);
    let acp::SessionConfigKind::Select(select) = &model.expect("model").kind else {
        panic!("select");
    };
    let preferences = ModelPreferences {
        // User put Sonnet's default pairing ahead of Opus's.
        order: vec![
            "fusion-claude-sonnet-5-5-high-sidekick-swe-2-medium".into(),
            "fusion-claude-opus-5-5-medium-sidekick-swe-2-medium".into(),
        ],
        ..ModelPreferences::default()
    };
    // Now Sonnet runs with a different sidekick (`swe-2-high`), whose exact pairing id isn't
    // in `preferences.order`: it still sorts ahead of Opus.
    let folded = devin::fold(
        &select.options,
        &preferences,
        Some(&select.current_value),
        None,
        None,
    );
    let fusion_leads: Vec<&str> = folded
        .models
        .iter()
        .filter(|model| model.group.as_deref() == Some("Fusion"))
        .map(|model| model.name.as_ref())
        .collect();
    assert_eq!(fusion_leads, ["Claude Sonnet 5.5", "Claude Opus 5.5"]);
}

/// Switching agents mid-flight shrinks `model_picker_targets` to the new agent only; the
/// picker clears `is_current` and `has_session` on the previous agent so both never claim to
/// be current and the old agent never reads the new agent's live options.
#[gpui::test]
fn mid_switch_set_targets_clears_previous_current_agent(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);

    click_on("who-answers", cx);
    assert!(cx.debug_bounds("picker-target-current-mock-1").is_some());
    assert!(cx.debug_bounds("picker-target-current-codex-1").is_none());

    // Simulate the mid-switch state where `model_picker_targets` sends only Codex.
    view.update(cx, |view, cx| {
        let picker = view
            .open_model_picker
            .borrow()
            .as_ref()
            .and_then(|(_, picker)| picker.upgrade())
            .expect("open picker");
        let codex_only = vec![crate::model_picker::PickerTarget {
            agent_id: AgentId::new("codex"),
            account: Some(AccountId(1)),
            agent_name: "Codex".into(),
            account_name: None,
            color: None,
            working: 0,
            is_current: true,
            has_session: true,
            multi_account: false,
            is_new_thread_account: true,
            pending_choices: Vec::new(),
        }];
        picker.update(cx, |picker, cx| picker.set_targets(codex_only, cx));
    });
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("picker-target-current-mock-1").is_none(),
        "old agent loses its current ring"
    );
    assert!(
        cx.debug_bounds("picker-target-current-codex-1").is_some(),
        "new agent has the current ring"
    );
    // Keep client alive through the test.
    let _ = client;
}

/// Hidden models don't show on another agent's tab even if they were that agent's last model.
#[gpui::test]
fn non_current_tab_omits_hidden_last_model(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        client.set_model_preferences_for_test(
            [(
                AgentId::new("codex"),
                ModelPreferences {
                    hidden: ["gpt-5".to_string()].into(),
                    ..ModelPreferences::default()
                },
            )]
            .into(),
            cx,
        )
    });
    cx.run_until_parked();

    click_on("who-answers", cx);
    click_selector("picker-target-codex-1", cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("picker-model-1-café-ultra").is_some());
    assert!(cx.debug_bounds("picker-model-1-gpt-5").is_none());
}

/// A setting picked on another agent's tab goes with the model picked there, over the default
/// Settings has for it, which stays as it is, and a switch goes as one.
#[gpui::test]
fn a_tabs_picks_go_with_the_model_picked_there(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    let codex = AgentId::new("codex");
    let effort = |level: &str| acp::SessionConfigOptionValue::value_id(level.to_string());
    client.update(cx, |client, cx| {
        let mut accounts: BTreeMap<AgentId, AgentAccounts> = client
            .all_accounts()
            .iter()
            .map(|(agent, accounts)| (agent.clone(), (**accounts).clone()))
            .collect();
        let account = accounts
            .get_mut(&codex)
            .and_then(|accounts| accounts.account_mut(AccountId(1)))
            .expect("Codex's account");
        account
            .settings
            .default_config_options
            .insert("effort".into(), effort("high"));
        client.set_accounts_for_test(accounts, cx);
    });
    offer_models(&view, mock_models("sonnet", false), cx);
    let requests = record_switch_requests(&client, cx);

    click_on("who-answers", cx);
    click_selector("picker-target-codex-1", cx);
    let picker = view.read_with(cx, |view, _| {
        view.open_model_picker
            .borrow()
            .as_ref()
            .and_then(|(_, picker)| picker.upgrade())
            .expect("the picker")
    });
    let shown =
        |cx: &mut VisualTestContext| picker.read_with(cx, |picker, _| picker.effort_for_test(1));
    assert_eq!(shown(cx).as_deref(), Some("high"));
    picker.update_in(cx, |picker, window, cx| {
        for (id, value) in [
            ("effort", effort("low")),
            ("fast", acp::SessionConfigOptionValue::boolean(true)),
        ] {
            picker.pick_setting_for_test(1, acp::SessionConfigId::new(id), value, window, cx);
        }
    });
    cx.run_until_parked();
    assert_eq!(shown(cx).as_deref(), Some("low"));
    click_selector("picker-model-1-gpt-5", cx);
    let sent = requests
        .borrow()
        .iter()
        .find_map(|request| match request {
            Request::SwitchAgent { config_options, .. } => Some(config_options.clone()),
            _ => None,
        })
        .expect("the thread goes to Codex");
    assert_eq!(
        sent,
        [
            ("model".to_string(), "gpt-5".into()),
            ("effort".to_string(), "low".into()),
            ("fast".to_string(), projects::ConfigValue::Switch(true)),
        ]
    );
    let defaults = client.read_with(cx, |client, _| {
        client
            .account_settings(&codex, Some(AccountId(1)))
            .default_config_options
    });
    assert_eq!(defaults.get("effort"), Some(&effort("high")));
}

/// A model picked for an agent whose session hasn't opened yet keeps the effort picked for it
/// before, over the default Settings has: the draft made again with the model started on that.
#[gpui::test]
fn a_model_keeps_the_effort_picked_before_its_session_opens(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    let targets = view.read_with(cx, |view, cx| {
        view.model_picker_targets(crate::agent_view::agent_picker::PickerFor::NewThread, cx)
    });
    let mut codex = targets
        .into_iter()
        .find(|target| target.agent_id == AgentId::new("codex"))
        .expect("Codex is offered");
    codex.pending_choices = vec![
        ("model".to_string(), "café-ultra".into()),
        ("effort".to_string(), "low".into()),
    ];
    let choices = cx.update(|_, cx| {
        let picked = vec![("model".to_string(), "gpt-5".into())];
        TabPicks::default().go_with(&codex, picked, &client, cx)
    });
    assert_eq!(
        choices,
        [
            ("model".to_string(), "gpt-5".into()),
            ("effort".to_string(), "low".into()),
        ]
    );
}
