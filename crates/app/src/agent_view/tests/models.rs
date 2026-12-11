//! Tests of the model chip and picker: effort keys, searching models, favorites, hidden
//! settings and what's left of the account.

use super::*;

/// t3code's Increase and Decrease Effort: Ctrl-' and Ctrl-" step through the levels the
/// agent offers, wrapping around at either end, as its picker sets them.
#[gpui::test]
fn effort_keys_step_through_the_agents_levels(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let offer = |current: &str, cx: &mut VisualTestContext| {
        let options: Vec<acp::SessionConfigOption> = serde_json::from_value(serde_json::json!([
            {"id": "effort", "name": "Effort", "category": "thought_level",
             "type": "select", "currentValue": current,
             "options": [{"value": "low", "name": "Low"},
                         {"value": "medium", "name": "Medium"},
                         {"value": "high", "name": "High"}]},
        ]))
        .expect("options");
        thread.update(cx, |thread, cx| {
            thread.update_state_for_test(|state| state.config_options = options, cx)
        });
        cx.run_until_parked();
    };
    let last_set = |cx: &mut VisualTestContext| {
        sent(&client, cx)
            .into_iter()
            .rev()
            .find_map(|request| match request {
                Request::SetConfigOption {
                    config_id, value, ..
                } if &*config_id.0 == "effort" => {
                    value.as_value_id().map(|value| value.0.to_string())
                }
                _ => None,
            })
    };
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Plan it".into())], cx)
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));

    offer("medium", cx);
    cx.simulate_keystrokes("ctrl-'");
    assert_eq!(last_set(cx).as_deref(), Some("high"));
    cx.simulate_keystrokes("ctrl-\"");
    assert_eq!(last_set(cx).as_deref(), Some("low"));
    offer("high", cx);
    cx.simulate_keystrokes("ctrl-'");
    assert_eq!(last_set(cx).as_deref(), Some("low"));
    offer("low", cx);
    cx.simulate_keystrokes("ctrl-\"");
    assert_eq!(last_set(cx).as_deref(), Some("high"));
}

/// The model and its effort are one chip, "Sonnet 4.6 · Medium" (`design/composer-2`,
/// topic 2 A), and the effort has no menu of its own. The chip's menu searches the models:
/// picking one sets it and closes. The effort is one row at the menu's end, whose levels
/// open beside the menu, along its bottom, and picking one closes both
/// (`design/model-visibility`, topic 13 A).
#[gpui::test]
fn the_model_chip_searches_models_and_sets_effort(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let options: Vec<acp::SessionConfigOption> = serde_json::from_value(serde_json::json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": "sonnet",
         "options": [{"value": "opus", "name": "Opus 5.5"},
                     {"value": "sonnet", "name": "Sonnet 4.6"},
                     {"value": "haiku", "name": "Haiku 4.5"}]},
        {"id": "effort", "name": "Effort", "category": "thought_level", "type": "select",
         "currentValue": "medium",
         "options": [{"value": "low", "name": "Low"},
                     {"value": "medium", "name": "Medium"},
                     {"value": "high", "name": "High"}]},
        {"id": "fast", "name": "Fast mode", "category": "model_config", "type": "boolean",
         "currentValue": false},
    ]))
    .expect("options");
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Plan it".into())], cx);
        thread.update_state_for_test(|state| state.config_options = options.clone(), cx);
    });
    cx.run_until_parked();
    let last_set = |option: &'static str, cx: &mut VisualTestContext| {
        sent(&client, cx)
            .into_iter()
            .rev()
            .find_map(|request| match request {
                Request::SetConfigOption {
                    config_id, value, ..
                } if &*config_id.0 == option => {
                    value.as_value_id().map(|value| value.0.to_string())
                }
                _ => None,
            })
    };
    // Model, effort and fast mode live in the who-answers chip, not render_session_settings.
    assert_eq!(
        view.update(cx, |view, cx| view.render_session_settings(cx).len()),
        0
    );

    click_on("who-answers", cx);
    assert!(cx.debug_bounds("model-picker").is_some());
    assert!(cx.debug_bounds("model-opus").is_some());
    assert!(cx.debug_bounds("model-haiku").is_some());
    click_on("model-setting-fast", cx);
    assert!(sent(&client, cx).iter().any(|request| matches!(
        request,
        Request::SetConfigOption { config_id, value, .. }
            if &*config_id.0 == "fast" && value.as_bool() == Some(true)
    )));
    assert!(cx.debug_bounds("model-picker").is_some());

    // The levels open to the right of the menu, one under another.
    assert!(cx.debug_bounds("effort-high").is_none());
    click_on("model-setting-effort", cx);
    let menu = cx
        .debug_bounds("model-picker")
        .expect("the menu stays open");
    let levels = cx
        .debug_bounds("model-picker-levels")
        .expect("the levels open");
    assert!(levels.left() >= menu.right());
    assert!((levels.bottom() - menu.bottom()).abs() < px(1.));
    let medium = cx.debug_bounds("effort-medium").expect("Medium is offered");
    let high = cx.debug_bounds("effort-high").expect("High is offered");
    assert!(medium.bottom() <= high.top());
    click_on("effort-high", cx);
    assert_eq!(last_set("effort", cx).as_deref(), Some("high"));
    assert!(cx.debug_bounds("model-picker").is_none());

    click_on("who-answers", cx);
    cx.simulate_input("opu");
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-opus").is_some());
    assert!(cx.debug_bounds("model-sonnet").is_none());
    assert!(cx.debug_bounds("model-haiku").is_none());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(last_set("model", cx).as_deref(), Some("opus"));
    assert!(cx.debug_bounds("model-picker").is_none());

    // Once on, the chip has a bolt before the model.
    let label = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let options = view.thread.read(cx).config_options();
            let (model, effort) = model_and_effort(options);
            let label = model_chip_label(model.expect("a model"), effort, options);
            (
                label.model_name.to_string(),
                label.fast,
                label.rest.map(|rest| rest.to_string()),
            )
        })
    };
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.config_options = options.clone(), cx)
    });
    assert_eq!(
        label(cx),
        ("Sonnet 4.6".into(), false, Some("· Medium".into()))
    );
    assert!(cx.debug_bounds("who-answers-fast").is_none());
    let mut fast = options;
    fast[2] = acp::SessionConfigOption::boolean("fast", "Fast mode", true)
        .category(acp::SessionConfigOptionCategory::ModelConfig);
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.config_options = fast, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        label(cx),
        ("Sonnet 4.6".into(), true, Some("· Medium".into()))
    );
    let bolt = cx
        .debug_bounds("who-answers-fast")
        .expect("the bolt is shown");
    let chip = cx.debug_bounds("who-answers").expect("the chip is shown");
    assert!(chip.contains(&bolt.center()) && bolt.left() < chip.center().x);
}

/// Sets the mock agent's Shared model choices, which a thread with no account of agentZ's
/// follows.
fn set_model_preferences(preferences: ModelPreferences, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings
                        .model_preferences
                        .insert(AgentId::new("mock"), preferences);
                },
                cx,
            )
        })
    });
    cx.run_until_parked();
}

fn model_options(current: &str) -> Vec<acp::SessionConfigOption> {
    serde_json::from_value(serde_json::json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": current,
         "options": [{"value": "opus", "name": "Opus 5.5"},
                     {"value": "sonnet", "name": "Sonnet 4.6"},
                     {"value": "haiku", "name": "Haiku 4.5"},
                     {"value": "fable", "name": "Fable 5.1"}]},
    ]))
    .expect("options")
}

fn model_set_last(client: &Entity<ServerClient>, cx: &mut VisualTestContext) -> Option<String> {
    sent(client, cx)
        .into_iter()
        .rev()
        .find_map(|request| match request {
            Request::SetConfigOption {
                config_id, value, ..
            } if &*config_id.0 == "model" => value.as_value_id().map(|value| value.0.to_string()),
            _ => None,
        })
}

/// The picker leaves out the models hidden in Settings, even from its search, but keeps
/// the thread's own in its place, dimmed and tagged Hidden. The favorites come first, once,
/// and Manage Models… opens the agent's Models tab (`design/model-visibility`, topics 1, 2,
/// 3 and 10).
#[gpui::test]
fn the_picker_lists_favorites_first_and_leaves_out_hidden_models(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    set_model_preferences(
        ModelPreferences {
            hidden: ["haiku".to_string(), "fable".to_string()].into(),
            favorites: ["sonnet".to_string()].into(),
            order: Vec::new(),
        },
        cx,
    );
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Plan it".into())], cx);
        thread.update_state_for_test(|state| state.config_options = model_options("haiku"), cx);
    });
    let events: Rc<RefCell<Vec<AgentId>>> = Rc::default();
    cx.update(|_, cx| {
        let events = events.clone();
        cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::OpenAgentModels { agent_id } = event {
                events.borrow_mut().push(agent_id.clone());
            }
        })
        .detach();
    });
    cx.run_until_parked();

    click_on("who-answers", cx);
    let bounds = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"))
    };
    let sonnet = bounds("model-sonnet", cx);
    let opus = bounds("model-opus", cx);
    let haiku = bounds("model-haiku", cx);
    assert!(sonnet.bottom() <= opus.top(), "the favorite comes first");
    assert!(
        opus.bottom() <= haiku.top(),
        "the hidden model in use keeps its place"
    );
    assert!(haiku.contains(&bounds("model-hidden-tag", cx).center()));
    assert!(cx.debug_bounds("model-fable").is_none());
    cx.simulate_input("fab");
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-fable").is_none());
    cx.simulate_keystrokes("backspace backspace backspace");
    cx.run_until_parked();

    click_on("model-picker-manage", cx);
    assert_eq!(*events.borrow(), [AgentId::new("mock")]);
    assert!(cx.debug_bounds("model-picker").is_none());
}

/// Zed's keys: ⌥⌘/ opens the model picker, and ⌥⇥ moves the thread to the next favorite in
/// the picker's order, wrapping around, from the first when it's on none
/// (`design/model-visibility`, topic 12 A).
#[gpui::test]
fn keys_open_the_model_picker_and_cycle_through_favorites(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    set_model_preferences(
        ModelPreferences {
            favorites: ["opus".to_string(), "haiku".to_string()].into(),
            order: vec!["haiku".into(), "sonnet".into(), "opus".into()],
            ..ModelPreferences::default()
        },
        cx,
    );
    let offer = |current: &str, cx: &mut VisualTestContext| {
        let options = model_options(current);
        thread.update(cx, |thread, cx| {
            thread.update_state_for_test(|state| state.config_options = options, cx)
        });
        cx.run_until_parked();
    };
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Plan it".into())], cx)
    });
    offer("sonnet", cx);
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));

    cx.simulate_keystrokes("secondary-alt-/");
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-picker").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-picker").is_none());
    cx.update(|window, cx| window.focus(&focus, cx));

    cx.simulate_keystrokes("alt-tab");
    assert_eq!(model_set_last(&client, cx).as_deref(), Some("haiku"));
    offer("haiku", cx);
    cx.simulate_keystrokes("alt-tab");
    assert_eq!(model_set_last(&client, cx).as_deref(), Some("opus"));
    offer("opus", cx);
    cx.simulate_keystrokes("alt-tab");
    assert_eq!(model_set_last(&client, cx).as_deref(), Some("haiku"));
}

/// Zed's CycleModeSelector: Shift-Tab in the composer moves the agent to its next mode,
/// wrapping around, in its mode setting or, for an agent that reports its modes separately,
/// in those.
#[gpui::test]
fn shift_tab_cycles_the_agents_mode(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let offer = |current: &str, cx: &mut VisualTestContext| {
        let options: Vec<acp::SessionConfigOption> = serde_json::from_value(serde_json::json!([
            {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
             "currentValue": current,
             "options": [{"value": "default", "name": "Default"},
                         {"value": "plan", "name": "Plan"},
                         {"value": "accept", "name": "Accept Edits"}]},
        ]))
        .expect("options");
        thread.update(cx, |thread, cx| {
            thread.update_state_for_test(|state| state.config_options = options, cx)
        });
        cx.run_until_parked();
    };
    let last_set = |cx: &mut VisualTestContext| {
        sent(&client, cx)
            .into_iter()
            .rev()
            .find_map(|request| match request {
                Request::SetConfigOption {
                    config_id, value, ..
                } if &*config_id.0 == "mode" => {
                    value.as_value_id().map(|value| value.0.to_string())
                }
                Request::SetMode { mode_id, .. } => Some(format!("legacy {}", mode_id.0)),
                _ => None,
            })
    };
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Plan it".into())], cx)
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));

    offer("plan", cx);
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(last_set(cx).as_deref(), Some("accept"));
    offer("accept", cx);
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(last_set(cx).as_deref(), Some("default"));

    let modes: acp::SessionModeState = serde_json::from_value(serde_json::json!({
        "currentModeId": "ask",
        "availableModes": [{"id": "ask", "name": "Ask"}, {"id": "code", "name": "Code"}],
    }))
    .expect("modes");
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.config_options = Vec::new();
                state.modes = Some(modes);
            },
            cx,
        )
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(last_set(cx).as_deref(), Some("legacy code"));
}

/// Claude Agent's Agent setting is hidden: its adapter offers Claude Code's web-fetch    /// agent there, which Claude Code refuses. Other agents' settings of that id still show.
#[gpui::test]
fn claude_agents_agent_setting_is_hidden(cx: &mut TestAppContext) {
    let options: Vec<acp::SessionConfigOption> = serde_json::from_value(serde_json::json!([
        {"id": "agent", "name": "Agent", "type": "select", "currentValue": "default",
         "options": [{"value": "default", "name": "Default"},
                     {"value": "web-fetch", "name": "web-fetch"}]},
    ]))
    .expect("options");
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Plan it".into())], cx);
        thread.update_state_for_test(|state| state.config_options = options, cx);
    });
    cx.run_until_parked();
    let shown = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| view.render_session_settings(cx).len())
    };
    assert_eq!(shown(cx), 1);
    view.update(cx, |view, _| {
        view.agent_id = Some(AgentId::new("claude-acp"))
    });
    assert_eq!(shown(cx), 0);
}

/// The agent picker marks the agents working in a thread right now with the sidebar's
/// dot, and ends each with what's left of the account a switch would use: this thread's
/// for its own agent, the default for another (`design/composer-2`, topics 9 A and 10 A).
/// An agent's accounts mark the accounts working, and its row leaves room for the chevron
/// of a row with accounts, so the checks line up.
#[gpui::test]
fn the_pickers_say_what_is_working_and_whats_left(cx: &mut TestAppContext) {
    use agentz_protocol::accounts::{AccountStatus, StatusRead};

    let now = SystemTime::now();
    let read = |used_percent| StatusRead {
        status: AccountStatus {
            windows: vec![LimitWindow {
                label: "5-hour".into(),
                used_percent,
                resets_at: Some(now + Duration::from_secs(60 * 60)),
                length: None,
            }],
            ..AccountStatus::default()
        },
        read_at: now,
    };
    let mut mock_accounts = first_account(Some(read(31.)));
    let work = mock_accounts.add();
    if let Some(account) = mock_accounts.account_mut(work) {
        account.choices.label = Some("Work".into());
        account.logged_in = Some(true);
    }
    let codex_accounts = first_account(Some(read(90.)));

    let mut snapshot = snapshot(Some("Fix the login"));
    let mut on_work = thread(5, Some("session-5"));
    on_work.account = Some(work);
    let mut codex = thread(6, Some("session-6"));
    codex.agent_id = Some("codex".into());
    snapshot.threads.extend([on_work, codex]);
    snapshot.working_threads = vec![ThreadId(5), ThreadId(6)];
    let (view, cx) = open_in(snapshot, 2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    cx.update(|_, cx| {
        install_agents(
            &client,
            &[("mock", "Mock"), ("codex", "Codex"), ("pi", "Pi")],
            cx,
        )
    });
    client.update(cx, |client, cx| {
        client.set_accounts_for_test(
            [
                (AgentId::new("mock"), mock_accounts),
                (AgentId::new("codex"), codex_accounts),
            ]
            .into(),
            cx,
        )
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx)
    });
    cx.run_until_parked();

    let store = view.read_with(cx, |view, _| view.store.clone());
    store.read_with(cx, |store, _| {
        let mock = AgentId::new("mock");
        assert_eq!(working_threads(store, &mock, None), 1);
        assert_eq!(working_threads(store, &mock, Some(Some(AccountId(1)))), 0);
        assert_eq!(working_threads(store, &mock, Some(Some(work))), 1);
    });
    assert_eq!(working_tooltip(1), "Working in 1 thread");
    assert_eq!(working_tooltip(2), "Working in 2 threads");

    click_on("who-answers", cx);
    assert!(cx.debug_bounds("thread-agent-working-mock").is_some());
    assert!(cx.debug_bounds("thread-agent-working-codex").is_some());
    assert!(cx.debug_bounds("thread-agent-working-pi").is_none());
    assert!(cx.debug_bounds("thread-agent-left-mock").is_some());
    assert!(cx.debug_bounds("thread-agent-left-codex").is_some());
    // Its usage isn't read.
    assert!(cx.debug_bounds("thread-agent-left-pi").is_none());
    let mock_row = cx.debug_bounds("thread-agent-mock").expect("Mock's row");
    let dot = cx
        .debug_bounds("thread-agent-working-mock")
        .expect("Mock's dot");
    let left = cx
        .debug_bounds("thread-agent-left-mock")
        .expect("Mock's usage");
    assert!(dot.right() < left.left() && mock_row.contains(&left.center()));
    dismiss_menu(cx);

    open_accounts("who-answers", "thread-agent-mock", cx);
    assert!(cx.debug_bounds("thread-account-working-2").is_some());
    assert!(cx.debug_bounds("thread-account-working-1").is_none());
    let right = |selector: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"))
            .right()
    };
    assert!(
        (right("thread-agent-left-mock", cx) - right("thread-agent-left-codex", cx)).abs() < px(1.)
    );
}
