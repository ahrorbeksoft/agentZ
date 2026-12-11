//! Tests of the model chip and cascading picker: effort keys, the cascade, search,
//! favorites across agents, starring and dragging, and the settings rows.

use super::*;

use std::cell::RefCell;
use std::rc::Rc;

fn model_options(
    models: &[(&str, &str)],
    current: &str,
    with_settings: bool,
) -> Vec<acp::SessionConfigOption> {
    let choices: Vec<serde_json::Value> = models
        .iter()
        .map(|(value, name)| serde_json::json!({"value": value, "name": name}))
        .collect();
    let mut options = vec![
        serde_json::json!({"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": current, "options": choices}),
        serde_json::json!({"id": "effort", "name": "Effort", "category": "thought_level", "type": "select",
         "currentValue": "medium",
         "options": [{"value": "low", "name": "Low"},
                     {"value": "medium", "name": "Medium"},
                     {"value": "high", "name": "High"}]}),
    ];
    if with_settings {
        options.push(
            serde_json::json!({"id": "fast", "name": "Fast mode", "category": "speed",
         "type": "boolean", "currentValue": false}),
        );
        options.push(serde_json::json!({"id": "ultracode", "name": "Ultracode",
         "category": "model_config", "type": "boolean", "currentValue": false}));
    }
    serde_json::from_value(serde_json::Value::Array(options)).expect("options")
}

fn mock_models(current: &str, with_settings: bool) -> Vec<acp::SessionConfigOption> {
    model_options(
        &[
            ("opus", "Opus 5.5"),
            ("sonnet", "Sonnet 4.6"),
            ("haiku", "Haiku 4.5"),
        ],
        current,
        with_settings,
    )
}

fn codex_models() -> Vec<acp::SessionConfigOption> {
    model_options(
        &[("gpt-5", "GPT 5"), ("café-ultra", "Café Ultra")],
        "gpt-5",
        true,
    )
}

/// Installs Mock and Codex, each with one account; Codex's account knows its models.
fn install_picker_agents(
    view: &Entity<AgentView>,
    cx: &mut VisualTestContext,
) -> Entity<ServerClient> {
    let client = view.read_with(cx, |view, _| view.client.clone());
    cx.update(|_, cx| install_agents(&client, &[("mock", "Mock"), ("codex", "Codex")], cx));
    let mut codex_accounts = first_account(None);
    if let Some(account) = codex_accounts.account_mut(AccountId(1)) {
        account.settings.known_config_options = codex_models();
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test(
            [
                (AgentId::new("mock"), first_account(None)),
                (AgentId::new("codex"), codex_accounts),
            ]
            .into(),
            cx,
        )
    });
    cx.run_until_parked();
    client
}

fn offer_models(
    view: &Entity<AgentView>,
    options: Vec<acp::SessionConfigOption>,
    cx: &mut VisualTestContext,
) {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx);
        thread.update_state_for_test(|state| state.config_options = options, cx);
    });
    cx.run_until_parked();
}

fn hover(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_mouse_move(bounds.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
}

fn click_selector(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

fn record_switch_requests(
    client: &Entity<ServerClient>,
    cx: &mut VisualTestContext,
) -> Rc<RefCell<Vec<Request>>> {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, _| {
        let recorded = requests.clone();
        client.answer_for_test(move |request| {
            recorded.borrow_mut().push(request.clone());
            matches!(request, Request::SwitchAgent { .. }).then_some(Response::Ok)
        })
    });
    requests
}

fn config_values_sent(
    client: &Entity<ServerClient>,
    config_id: &str,
    cx: &mut VisualTestContext,
) -> Vec<String> {
    sent(client, cx)
        .into_iter()
        .filter_map(|request| match request {
            Request::SetConfigOption {
                config_id: id,
                value,
                ..
            } if &*id.0 == config_id => value.as_value_id().map(|value| value.0.to_string()),
            _ => None,
        })
        .collect()
}

fn global_favorites(cx: &mut VisualTestContext) -> Vec<agentz_protocol::models::FavoriteModel> {
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .favorite_models
            .clone()
    })
}

fn set_global_favorites(
    favorites: Vec<agentz_protocol::models::FavoriteModel>,
    cx: &mut VisualTestContext,
) {
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.favorite_models = favorites, cx)
        })
    });
    cx.run_until_parked();
}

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

/// Opening the picker opens the current agent's models menu right away beside the first menu,
/// with search pinned at top and Effort, Fast mode (switch), Ultracode and Manage Models…
/// pinned at the bottom (`design/model-picker-2`).
#[gpui::test]
fn hovering_opens_models_effort_and_settings_in_a_cascade(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", true), cx);

    click_on("who-answers", cx);
    let first = cx.debug_bounds("model-picker").expect("the first menu");
    assert!(cx.debug_bounds("picker-target-mock-1").is_some());
    assert!(cx.debug_bounds("picker-target-codex-1").is_some());
    let models = cx
        .debug_bounds("picker-models-0")
        .expect("current agent's models open immediately");
    assert!(models.left() >= first.right());
    let search = cx
        .debug_bounds("model-picker-search")
        .expect("search is inside the models menu");
    assert!(search.left() >= models.left() && search.right() <= models.right());
    assert!(cx.debug_bounds("picker-model-0-opus").is_some());
    assert!(cx.debug_bounds("picker-model-0-sonnet").is_some());
    assert!(cx.debug_bounds("picker-setting-menu").is_none());

    // Hovering a model row no longer spawns an effort submenu.
    hover("picker-model-0-sonnet", cx);
    assert!(cx.debug_bounds("picker-setting-menu").is_none());

    let effort = cx
        .debug_bounds("picker-setting-0-effort")
        .expect("Effort is at the bottom of the models menu");
    let fast = cx
        .debug_bounds("picker-setting-0-fast")
        .expect("Fast mode is a switch row");
    let ultracode = cx
        .debug_bounds("picker-setting-0-ultracode")
        .expect("Ultracode is a switch row");
    let manage = cx
        .debug_bounds("picker-manage-0")
        .expect("Manage Models… is last");
    assert!(effort.top() < fast.top());
    assert!(fast.top() < ultracode.top());
    assert!(ultracode.bottom() <= manage.top());

    // Hovering Effort opens its submenu beside the Effort row.
    hover("picker-setting-0-effort", cx);
    let menu = cx
        .debug_bounds("picker-setting-menu")
        .expect("Effort submenu");
    assert!(menu.left() >= models.right());
    assert!(menu.top() <= effort.center().y && effort.center().y <= menu.bottom());
    assert!(cx.debug_bounds("picker-setting-choice-0").is_some());
    assert!(cx.debug_bounds("picker-setting-choice-1").is_some());

    // Fast mode is a plain switch row (no submenu); clicking toggles it directly.
    hover("picker-setting-0-fast", cx);
    assert!(cx.debug_bounds("picker-setting-menu").is_none());
    click_selector("picker-setting-0-fast", cx);
    assert!(sent(&client, cx).iter().any(|request| matches!(
        request,
        Request::SetConfigOption {
            config_id,
            value: acp::SessionConfigOptionValue::Boolean { value: true },
            ..
        } if &*config_id.0 == "fast"
    )));

    set_global_favorites(
        vec![agentz_protocol::models::FavoriteModel::new(
            AgentId::new("mock"),
            None,
            "opus",
        )],
        cx,
    );
    // Hovering a favorite never closes the open models menu.
    hover("picker-favorite-0", cx);
    assert!(cx.debug_bounds("picker-models-0").is_some());

    // Hovering another agent previews its models until one is clicked/selected.
    hover("picker-target-codex-1", cx);
    assert!(cx.debug_bounds("picker-models-1").is_some());
    assert!(cx.debug_bounds("picker-models-0").is_none());

    // Once clicked, hover stops switching targets so diagonal pointer drift never loses the menu;
    // clicking another agent switches to that one instead.
    click_selector("picker-target-codex-1", cx);
    hover("picker-target-mock-1", cx);
    assert!(cx.debug_bounds("picker-models-1").is_some());
    assert!(cx.debug_bounds("picker-models-0").is_none());

    click_selector("picker-target-mock-1", cx);
    assert!(cx.debug_bounds("picker-models-0").is_some());
    assert!(cx.debug_bounds("picker-models-1").is_none());
}

/// A switch in another target's menu is written to that account's last choices, since the
/// target has no session here; its next session starts with it.
#[gpui::test]
fn another_targets_switch_becomes_its_accounts_last_choice(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", true), cx);

    click_on("who-answers", cx);
    click_selector("picker-target-codex-1", cx);
    click_selector("picker-setting-1-ultracode", cx);

    assert!(sent(&client, cx).iter().any(|request| matches!(
        request,
        Request::UpdateAgentSettings {
            agent_id,
            account: Some(AccountId(1)),
            change: agentz_protocol::AgentSettingsChange::SetLastConfigOption {
                config_id,
                value: Some(acp::SessionConfigOptionValue::Boolean { value: true }),
            },
        } if agent_id == &AgentId::new("codex") && config_id == "ultracode"
    )));
    assert!(cx.debug_bounds("model-picker").is_some());
}

/// ⌥⌘/ opens the picker with the current agent's models menu open; → enters the models menu,
/// ↓ moves to Effort at the bottom, → opens its choices, and Enter picks the highlighted level.
#[gpui::test]
fn keys_open_the_cascade_and_pick_a_models_effort(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));

    cx.simulate_keystrokes("secondary-alt-/");
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-picker").is_some());
    assert!(cx.debug_bounds("picker-models-0").is_some());
    // → selects the current model (Sonnet); two ↓ move past Haiku to Effort.
    cx.simulate_keystrokes("right down down right");
    cx.run_until_parked();
    assert!(cx.debug_bounds("picker-setting-menu").is_some());
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-picker").is_none());
    assert_eq!(config_values_sent(&client, "effort", cx), ["high"]);

    cx.simulate_keystrokes("secondary-alt-/");
    cx.run_until_parked();
    cx.simulate_keystrokes("right down down right");
    cx.run_until_parked();
    assert!(cx.debug_bounds("picker-setting-menu").is_some());
    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    assert!(cx.debug_bounds("picker-setting-menu").is_none());
    assert!(cx.debug_bounds("picker-models-0").is_some());
    cx.simulate_keystrokes("left left");
    cx.run_until_parked();
    assert!(cx.debug_bounds("picker-models-0").is_none());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-picker").is_none());
}

/// The keys move past the models into the settings rows: Effort's submenu opens with →, and
/// Fast mode is a switch row toggled directly with Enter.
#[gpui::test]
fn keys_reach_the_settings_rows(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", true), cx);
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));

    cx.simulate_keystrokes("secondary-alt-/");
    cx.run_until_parked();
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert!(cx.debug_bounds("picker-models-0").is_some());
    // Sonnet is current: ↓ Haiku, ↓ Effort, ↓ Fast mode; Enter toggles Fast mode.
    cx.simulate_keystrokes("down down down enter");
    cx.run_until_parked();

    assert!(cx.debug_bounds("model-picker").is_some());
    assert!(sent(&client, cx).iter().any(|request| matches!(
        request,
        Request::SetConfigOption {
            config_id,
            value: acp::SessionConfigOptionValue::Boolean { value: true },
            ..
        } if &*config_id.0 == "fast"
    )));
}

/// Typing filters the open target's models menu (accent-insensitive), keeping the first menu
/// intact, and Enter picks the top matching model on that target.
#[gpui::test]
fn search_filters_the_open_targets_models_menu(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    let requests = record_switch_requests(&client, cx);

    click_on("who-answers", cx);
    click_selector("picker-target-codex-1", cx);
    cx.simulate_input("cafe");
    cx.run_until_parked();
    assert!(cx.debug_bounds("picker-target-mock-1").is_some());
    assert!(cx.debug_bounds("picker-model-1-café-ultra").is_some());
    assert!(cx.debug_bounds("picker-model-1-gpt-5").is_none());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert!(cx.debug_bounds("model-picker").is_none());
    assert!(requests.borrow().iter().any(|request| matches!(
        request,
        Request::SwitchAgent {
            agent_id,
            account: AccountChoice::Account(AccountId(1)),
            config_options,
            ..
        } if agent_id == &AgentId::new("codex")
            && config_options == &vec![("model".to_string(), "café-ultra".to_string())]
    )));
}

/// Multi-account target rows display only the account name (keeping the full "Agent · Account"
/// for tooltips), and the models menu caps its width for long model names.
#[test]
fn multi_account_target_row_label_omits_agent_prefix() {
    let single = crate::model_picker::PickerTarget {
        agent_id: AgentId::new("claude"),
        account: Some(AccountId(1)),
        agent_name: "Claude Agent".into(),
        account_name: None,
        color: None,
        usage: None,
        working: 0,
        is_current: true,
        has_session: true,
        multi_account: false,
        is_new_thread_account: true,
    };
    assert_eq!(single.row_label(), "Claude Agent");
    assert_eq!(single.label(), "Claude Agent");

    let multi = crate::model_picker::PickerTarget {
        agent_id: AgentId::new("devin"),
        account: Some(AccountId(2)),
        agent_name: "Devin".into(),
        account_name: Some("alex.work@gmail.com".into()),
        color: Some("green".into()),
        usage: None,
        working: 0,
        is_current: false,
        has_session: false,
        multi_account: true,
        is_new_thread_account: false,
    };
    assert_eq!(multi.row_label(), "alex.work@gmail.com");
    assert_eq!(multi.label(), "Devin · alex.work@gmail.com");
}

/// A star writes the global favorites. A single-account agent's favorite has no account; a
/// second click removes it, without picking the model.
#[gpui::test]
fn starring_a_model_adds_and_removes_a_global_favorite(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);

    click_on("who-answers", cx);
    hover("picker-target-mock-1", cx);
    hover("picker-model-0-opus", cx);
    click_selector("picker-star-0-opus", cx);
    assert_eq!(
        global_favorites(cx),
        [agentz_protocol::models::FavoriteModel::new(
            AgentId::new("mock"),
            None,
            "opus"
        )]
    );
    assert!(cx.debug_bounds("model-picker").is_some());
    assert!(config_values_sent(&client, "model", cx).is_empty());

    click_selector("picker-star-0-opus", cx);
    assert!(global_favorites(cx).is_empty());
}

/// Favorites drag into their global order in the first menu.
#[gpui::test]
fn dragging_favorites_orders_the_global_list(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    set_global_favorites(
        vec![
            agentz_protocol::models::FavoriteModel::new(AgentId::new("mock"), None, "opus"),
            agentz_protocol::models::FavoriteModel::new(AgentId::new("mock"), None, "haiku"),
        ],
        cx,
    );

    click_on("who-answers", cx);
    let first = cx
        .debug_bounds("picker-favorite-0")
        .expect("the first favorite")
        .center();
    let second = cx
        .debug_bounds("picker-favorite-1")
        .expect("the second favorite")
        .center();
    cx.simulate_mouse_down(first, gpui::MouseButton::Left, gpui::Modifiers::none());
    for step in 1..=4 {
        let position = gpui::point(
            first.x + (second.x - first.x) * (step as f32 / 4.),
            first.y + (second.y - first.y) * (step as f32 / 4.),
        );
        cx.simulate_mouse_move(position, gpui::MouseButton::Left, gpui::Modifiers::none());
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(second, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.run_until_parked();

    assert_eq!(
        global_favorites(cx)
            .iter()
            .map(|favorite| favorite.model.as_str())
            .collect::<Vec<_>>(),
        ["haiku", "opus"]
    );
}

/// ⌘1–⌘9 pick a favorite without opening the menu, and ⌥⇥ cycles into another agent's
/// favorite through the same switch request as picking it in the menu.
#[gpui::test]
fn favorite_keys_pick_and_cycle_across_agents(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    set_global_favorites(
        vec![
            agentz_protocol::models::FavoriteModel::new(AgentId::new("mock"), None, "sonnet"),
            agentz_protocol::models::FavoriteModel::new(AgentId::new("codex"), None, "gpt-5"),
        ],
        cx,
    );
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    let requests = record_switch_requests(&client, cx);
    let codex_switches =
        |_cx: &mut VisualTestContext| {
            requests
            .borrow()
            .iter()
            .filter(|request| matches!(
                request,
                Request::SwitchAgent { agent_id, config_options, .. }
                    if agent_id == &AgentId::new("codex")
                        && config_options == &vec![("model".to_string(), "gpt-5".to_string())]
            ))
            .count()
        };

    cx.simulate_keystrokes("secondary-2");
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-picker").is_none());
    assert_eq!(codex_switches(cx), 1);
    cx.simulate_keystrokes("alt-tab");
    cx.run_until_parked();
    assert_eq!(codex_switches(cx), 2);
}

/// A favorite of an agent with several accounts keeps its account; one carried without an
/// account resolves to the account new threads use.
#[gpui::test]
fn favorites_of_a_multi_account_agent_keep_or_resolve_their_account(cx: &mut TestAppContext) {
    // The thread is on the legacy External account, so picking either account is a switch.
    let mut projects = snapshot(Some("Fix the login"));
    projects.threads[1].account = None;
    let (view, cx) = open_in(projects, 2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    let mut accounts = first_account(None);
    if let Some(account) = accounts.account_mut(AccountId(1)) {
        account.settings.known_config_options = mock_models("sonnet", false);
    }
    let work = accounts.add();
    if let Some(account) = accounts.account_mut(work) {
        account.choices.label = Some("Work".into());
        account.logged_in = Some(true);
        account.settings.known_config_options = mock_models("sonnet", false);
    }
    accounts.default_account = Some(work);
    let mut codex_accounts = first_account(None);
    if let Some(account) = codex_accounts.account_mut(AccountId(1)) {
        account.settings.known_config_options = codex_models();
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test(
            [
                (AgentId::new("mock"), accounts),
                (AgentId::new("codex"), codex_accounts),
            ]
            .into(),
            cx,
        )
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    let requests = record_switch_requests(&client, cx);
    let account_picks = |_cx: &mut VisualTestContext| {
        requests
            .borrow()
            .iter()
            .filter_map(|request| match request {
                Request::SwitchAgent {
                    account: AccountChoice::Account(account),
                    ..
                } => Some(*account),
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    set_global_favorites(
        vec![agentz_protocol::models::FavoriteModel::new(
            AgentId::new("mock"),
            Some(AccountId(1)),
            "opus",
        )],
        cx,
    );
    cx.simulate_keystrokes("secondary-1");
    cx.run_until_parked();
    assert_eq!(account_picks(cx), [AccountId(1)]);

    set_global_favorites(
        vec![agentz_protocol::models::FavoriteModel::new(
            AgentId::new("mock"),
            None,
            "opus",
        )],
        cx,
    );
    cx.simulate_keystrokes("secondary-1");
    cx.run_until_parked();
    assert_eq!(account_picks(cx), [AccountId(1), work]);
}

/// The cascade keeps the picker's working dots: an agent with several accounts marks the
/// account working, another marks its one row, and the tooltip says how many threads.
#[gpui::test]
fn target_rows_mark_the_agents_and_accounts_that_are_working(cx: &mut TestAppContext) {
    let mut snapshot = snapshot(Some("Fix the login"));
    let mut on_work = thread(5, Some("session-5"));
    let work = AccountId(2);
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
    let mut mock_accounts = first_account(None);
    let added = mock_accounts.add();
    assert_eq!(added, work);
    if let Some(account) = mock_accounts.account_mut(work) {
        account.choices.label = Some("Work".into());
        account.logged_in = Some(true);
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test(
            [
                (AgentId::new("mock"), mock_accounts),
                (AgentId::new("codex"), first_account(None)),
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
    assert!(cx.debug_bounds("picker-target-working-mock-2").is_some());
    assert!(cx.debug_bounds("picker-target-working-mock-1").is_none());
    assert!(cx.debug_bounds("picker-target-working-codex-1").is_some());
    assert!(
        cx.debug_bounds("picker-target-working-pi-default")
            .is_none()
    );
    let row = cx
        .debug_bounds("picker-target-mock-2")
        .expect("the working account's row");
    let dot = cx
        .debug_bounds("picker-target-working-mock-2")
        .expect("the working account's dot");
    assert!(row.contains(&dot.center()));
}

/// The first menu carries each target account's usage at its right. A used-up account names
/// its reset instead.
#[gpui::test]
fn target_rows_show_what_is_left_and_when_a_used_up_account_resets(cx: &mut TestAppContext) {
    use agentz_protocol::accounts::{AccountStatus, StatusRead};

    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    cx.update(|_, cx| install_agents(&client, &[("mock", "Mock"), ("codex", "Codex")], cx));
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
    let mut accounts = first_account(Some(read(31.)));
    let work = accounts.add();
    if let Some(account) = accounts.account_mut(work) {
        account.choices.label = Some("Work".into());
        account.logged_in = Some(true);
        account.status = Some(read(100.));
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test(
            [
                (AgentId::new("mock"), accounts),
                (AgentId::new("codex"), first_account(Some(read(90.)))),
            ]
            .into(),
            cx,
        )
    });
    offer_models(&view, mock_models("sonnet", false), cx);

    click_on("who-answers", cx);
    assert!(cx.debug_bounds("picker-target-usage-mock-1").is_some());
    assert!(cx.debug_bounds("picker-target-usage-mock-2").is_some());
    assert!(cx.debug_bounds("picker-target-usage-codex-1").is_some());
    let personal = cx
        .debug_bounds("picker-target-mock-1")
        .expect("Personal's row");
    let usage = cx
        .debug_bounds("picker-target-usage-mock-1")
        .expect("Personal's usage");
    assert!(personal.contains(&usage.center()));
}

/// Hidden models stay out of the cascade except the one in use, dimmed and tagged. Favorites
/// are rows of the first menu, not repeated before the models, and Manage Models… opens the
/// agent's Models tab.
#[gpui::test]
fn the_cascade_hides_models_and_manage_models_opens_settings(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    install_picker_agents(&view, cx);
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings.model_preferences.insert(
                        AgentId::new("mock"),
                        ModelPreferences {
                            hidden: ["haiku".to_string()].into(),
                            ..ModelPreferences::default()
                        },
                    );
                    settings.favorite_models = vec![agentz_protocol::models::FavoriteModel::new(
                        AgentId::new("mock"),
                        None,
                        "opus",
                    )];
                },
                cx,
            )
        })
    });
    offer_models(&view, mock_models("haiku", false), cx);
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
    assert!(cx.debug_bounds("picker-favorite-0").is_some());
    hover("picker-target-mock-1", cx);
    assert!(cx.debug_bounds("picker-model-0-haiku").is_some());
    assert!(cx.debug_bounds("picker-model-0-opus").is_some());
    let favorite = cx
        .debug_bounds("picker-favorite-0")
        .expect("the favorite in the first menu");
    let target = cx
        .debug_bounds("picker-target-mock-1")
        .expect("Mock's target row");
    assert!(favorite.bottom() <= target.top());
    click_selector("picker-manage-0", cx);
    assert_eq!(*events.borrow(), [AgentId::new("mock")]);
    assert!(cx.debug_bounds("model-picker").is_none());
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

/// Claude Agent's Agent setting is hidden: its adapter offers Claude Code's web-fetch
/// agent there, which Claude Code refuses. Other agents' settings of that id still show.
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
