//! Tests of the settings an agent's tabs show for Shared or one account: defaults,
//! variables and models.

use agentz_protocol::withheld::{StandIns, Values, ValuesOf};

use super::*;

#[gpui::test]
fn the_tabs_show_the_picked_accounts_settings(cx: &mut TestAppContext) {
    let mock = AgentId::new("mock");
    let mut mock_listing = listing("mock", "Mock", InstallState::installed("2.0.0"));
    mock_listing.accounts = Some(AccountSupport {
        folder: "/tmp/agentz-test/accounts/mock".into(),
        copies_settings_files: true,
        ..AccountSupport::default()
    });
    let options: Vec<acp::SessionConfigOption> = serde_json::from_value(serde_json::json!([
        {"id": "model", "name": "Model", "type": "select", "currentValue": "sonnet",
         "options": [{"value": "sonnet", "name": "Sonnet"}, {"value": "haiku", "name": "Haiku"}]},
    ]))
    .expect("options");
    let settings = |variable: &str, model: Option<&str>| AgentSettings {
        env: BTreeMap::from([(variable.to_string(), "1".to_string())]),
        known_config_options: options.clone(),
        default_config_options: model
            .map(|model| {
                (
                    "model".to_string(),
                    acp::SessionConfigOptionValue::value_id(model.to_string()),
                )
            })
            .into_iter()
            .collect(),
        ..AgentSettings::default()
    };
    let mut work = account(1, Some("Work"), Some(AccountStatus::default()));
    work.settings = settings("WORK_TOKEN", Some("haiku"));
    let mut personal = account(3, Some("Personal"), Some(AccountStatus::default()));
    personal.settings = settings("PERSONAL_TOKEN", None);
    let mut accounts = AgentAccounts {
        accounts: vec![work, account(2, None, None), personal],
        default_account: Some(AccountId(1)),
        last_id: 3,
        ..AgentAccounts::default()
    };
    accounts.withhold(&StandIns::salted(1));
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![mock_listing],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        let requests = requests.clone();
        let accounts = accounts.clone();
        client.update(cx, |client, cx| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    Request::SettingValues(ValuesOf::Account(_, Some(account))) => {
                        let variable = match account.0 {
                            1 => "WORK_TOKEN",
                            _ => "PERSONAL_TOKEN",
                        };
                        let values = Values(vec![(variable.into(), "1".into())]);
                        Some(Response::SettingValues(values))
                    }
                    Request::OpenLoginSession { account, .. } => {
                        Some(Response::LoginSessionOpened(account.map_or(100, |id| id.0)))
                    }
                    Request::SubscribeThread(ConnectionId::LoginSession(id)) => {
                        Some(Response::Thread(login_session(*id != 2).window()))
                    }
                    Request::ListAgentSessions { .. } => {
                        Some(Response::AgentSessions(AgentSessions::Listed(Vec::new())))
                    }
                    Request::CopyAccountSettings { .. } | Request::UpdateAgentSettings { .. } => {
                        Some(Response::Ok)
                    }
                    _ => None,
                }
            });
            client.set_accounts_for_test([(mock.clone(), accounts)].into(), cx);
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = open_page_with_dialogs(cx);
    page.update_in(cx, |page, window, cx| page.show_agents(window, cx));
    cx.run_until_parked();
    let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let sent = |request: &Request| requests.borrow().contains(request);
    let count = |request: &Request| {
        requests
            .borrow()
            .iter()
            .filter(|sent| *sent == request)
            .count()
    };
    let set_model = |account: Option<AccountId>, model: &str| Request::UpdateAgentSettings {
        agent_id: mock.clone(),
        account,
        change: AgentSettingsChange::SetDefaultConfigOption {
            config_id: "model".into(),
            value: Some(acp::SessionConfigOptionValue::value_id(model.to_string())),
        },
    };
    let list_sessions = |account: Option<AccountId>| Request::ListAgentSessions {
        agent_id: mock.clone(),
        account,
    };
    click("agent-row-mock", cx);

    // Only the account the agent hasn't logged in yet offers Copy settings from, in its
    // dialog: the default account first, then the others, then Nothing.
    assert!(cx.debug_bounds("account-picker").is_none());
    click("account-line-1", cx);
    assert!(cx.debug_bounds("copy-settings-1").is_none());
    click("account-dialog-close", cx);
    click("account-line-2", cx);
    click("copy-settings-2", cx);
    let from_work = cx
        .debug_bounds("copy-settings-from-1")
        .expect("Work is offered");
    let from_personal = cx
        .debug_bounds("copy-settings-from-3")
        .expect("Personal is offered");
    let from_nothing = cx
        .debug_bounds("copy-settings-from-nothing")
        .expect("Nothing is offered");
    assert!(from_work.top() < from_personal.top() && from_personal.top() < from_nothing.top());
    assert!(cx.debug_bounds("copy-settings-from-2").is_none());
    let opened = Request::OpenLoginSession {
        agent_id: mock.clone(),
        account: Some(AccountId(2)),
    };
    assert_eq!(count(&opened), 1);
    click("copy-settings-from-3", cx);
    assert!(sent(&Request::CopyAccountSettings {
        agent_id: mock.clone(),
        account: AccountId(2),
        from: SettingsSource::Account(AccountId(3)),
    }));
    // It starts again with the variables copied.
    assert_eq!(count(&opened), 2);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("account-dialog").is_none());

    // Defaults are the account for new threads' at first, then the picked one's.
    click("agent-tab-defaults", cx);
    click("agent-default-model", cx);
    click("MENU_ITEM-Sonnet", cx);
    assert!(sent(&set_model(Some(AccountId(1)), "sonnet")));
    click("account-picker", cx);
    click("account-picker-3", cx);
    click("agent-default-model", cx);
    click("MENU_ITEM-Haiku", cx);
    assert!(sent(&set_model(Some(AccountId(3)), "haiku")));

    // The Environment tab shows and saves the picked account's variables.
    click("agent-tab-environment", cx);
    let env = |cx: &mut gpui::VisualTestContext| {
        page.read_with(cx, |page, cx| {
            let panel = page.agent_panel().expect("the agent is open");
            let keys: Vec<String> = panel
                .env_rows
                .iter()
                .map(|row| row.key.read(cx).text().to_string())
                .collect();
            (panel.env_view, keys)
        })
    };
    assert_eq!(
        env(cx),
        (
            AccountView::Account(Some(AccountId(3))),
            vec!["PERSONAL_TOKEN".to_string()]
        )
    );
    // Its value came as the tab opened, which is nothing to save.
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(600));
    cx.run_until_parked();
    page.read_with(cx, |page, cx| {
        let panel = page.agent_panel().expect("the agent is open");
        assert_eq!(panel.env_rows[0].value.read(cx).text(), "1");
    });
    assert!(!requests.borrow().iter().any(|request| matches!(
        request,
        Request::UpdateAgentSettings {
            change: AgentSettingsChange::SetEnv(_),
            ..
        }
    )));
    click("account-picker", cx);
    click("account-picker-1", cx);
    assert_eq!(
        env(cx),
        (
            AccountView::Account(Some(AccountId(1))),
            vec!["WORK_TOKEN".to_string()]
        )
    );
    // Add Variable takes the keys, and Tab goes on to the value. A name that's another's says
    // so and leaves that one's value, until it's a name of its own.
    let saved = |env: &[(&str, &str)]| {
        sent(&Request::UpdateAgentSettings {
            agent_id: mock.clone(),
            account: Some(AccountId(1)),
            change: AgentSettingsChange::SetEnv(
                env.iter()
                    .map(|(key, value)| (key.to_string(), value.to_string()))
                    .collect(),
            ),
        })
    };
    click("add-env", cx);
    cx.simulate_input("WORK_TOKEN");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("2");
    cx.run_until_parked();
    assert!(cx.debug_bounds("remove-env-duplicate-1").is_some());
    assert!(!saved(&[("WORK_TOKEN", "2")]));
    cx.simulate_keystrokes("shift-tab end");
    cx.simulate_input("_B");
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(600));
    cx.run_until_parked();
    assert!(cx.debug_bounds("remove-env-duplicate-1").is_none());
    assert!(saved(&[("WORK_TOKEN", "1"), ("WORK_TOKEN_B", "2")]));
    page.update(cx, |page, cx| {
        if let Some(panel) = page.agent_panel_mut() {
            panel.env_rows.clear();
        }
        page.save_env(cx);
    });
    assert!(sent(&Request::UpdateAgentSettings {
        agent_id: mock.clone(),
        account: Some(AccountId(1)),
        change: AgentSettingsChange::SetEnv(BTreeMap::new()),
    }));

    // What's typed is saved a moment after the last letter, or as another account is picked.
    let type_value = |value: &str, cx: &mut gpui::VisualTestContext| {
        page.update(cx, |page, cx| {
            let row = super::super::agent_env::new_variable_row("DEBUG", value, cx);
            if let Some(panel) = page.agent_panel_mut() {
                panel.env_rows = vec![row];
            }
            page.env_changed(cx);
        })
    };
    let set_debug = |value: &str| Request::UpdateAgentSettings {
        agent_id: AgentId::new("mock"),
        account: Some(AccountId(1)),
        change: AgentSettingsChange::SetEnv(BTreeMap::from([(
            "DEBUG".to_string(),
            value.to_string(),
        )])),
    };
    type_value("1", cx);
    type_value("12", cx);
    assert!(!sent(&set_debug("12")));
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(600));
    cx.run_until_parked();
    assert!(sent(&set_debug("12")) && !sent(&set_debug("1")));
    type_value("123", cx);
    click("account-picker", cx);
    click("account-picker-3", cx);
    assert!(sent(&set_debug("123")));
    click("account-picker", cx);
    click("account-picker-1", cx);

    // The Threads tab lists the picked account's sessions, and lists again for another.
    click("agent-tab-threads", cx);
    assert!(sent(&list_sessions(Some(AccountId(1)))));
    assert!(!sent(&list_sessions(Some(AccountId(3)))));
    click("account-picker", cx);
    click("account-picker-3", cx);
    assert!(sent(&list_sessions(Some(AccountId(3)))));

    // An account that's no longer listed gives way to the account for new threads.
    accounts
        .accounts
        .retain(|account| account.id != AccountId(3));
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(mock.clone(), accounts.clone())].into(), cx)
    });
    cx.run_until_parked();
    assert_eq!(count(&list_sessions(Some(AccountId(1)))), 2);

    // With one account, there's nothing to pick.
    accounts
        .accounts
        .retain(|account| account.id == AccountId(1));
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(mock.clone(), accounts)].into(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("account-picker").is_none());

    // A thread's Manage Accounts… goes to the Account tab of the page already open.
    let work_session = Request::OpenLoginSession {
        agent_id: mock.clone(),
        account: Some(AccountId(1)),
    };
    let work_sessions = count(&work_session);
    page.update_in(cx, |page, window, cx| {
        page.show_agent_accounts(MachineId::Local, &mock, window, cx)
    });
    cx.run_until_parked();
    assert!(page.read_with(cx, |page, _| {
        page.agent_panel()
            .is_some_and(|panel| panel.tab == AgentTab::Account)
    }));
    assert_eq!(count(&work_session), work_sessions);
}

/// Accounts use Shared's defaults and variables unless they set their own: the Account
/// menu's Shared changes them, and an account's switch gives it its own.
#[gpui::test]
fn accounts_use_shared_settings_unless_they_set_their_own(cx: &mut TestAppContext) {
    let mock = AgentId::new("mock");
    let mut mock_listing = listing("mock", "Mock", InstallState::installed("2.0.0"));
    mock_listing.accounts = Some(AccountSupport {
        folder: "/tmp/agentz-test/accounts/mock".into(),
        ..AccountSupport::default()
    });
    let options: Vec<acp::SessionConfigOption> = serde_json::from_value(serde_json::json!([
        {"id": "model", "name": "Model", "type": "select", "currentValue": "sonnet",
         "options": [{"value": "sonnet", "name": "Sonnet"}, {"value": "haiku", "name": "Haiku"}]},
    ]))
    .expect("options");
    let model = |model: &str| acp::SessionConfigOptionValue::value_id(model.to_string());
    let env = |variable: &str| BTreeMap::from([(variable.to_string(), "1".to_string())]);
    let mut work = account(1, Some("Work"), Some(AccountStatus::default()));
    work.settings.known_config_options = options.clone();
    work.settings.env = env("WORK_TOKEN");
    work.choices.own_env = true;
    let mut personal = account(2, Some("Personal"), Some(AccountStatus::default()));
    personal.settings = AgentSettings {
        env: env("PERSONAL_TOKEN"),
        known_config_options: options,
        default_config_options: BTreeMap::from([("model".to_string(), model("sonnet"))]),
        ..AgentSettings::default()
    };
    personal.choices.own_defaults = true;
    let mut accounts = AgentAccounts {
        accounts: vec![work, personal],
        default_account: Some(AccountId(1)),
        last_id: 2,
        shared: Some(SharedAccountSettings {
            env: env("PROXY"),
            default_config_options: BTreeMap::from([("model".to_string(), model("haiku"))]),
            ..SharedAccountSettings::default()
        }),
        ..AgentAccounts::default()
    };
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![mock_listing],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        let requests = requests.clone();
        let accounts = accounts.clone();
        client.update(cx, |client, cx| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    Request::OpenLoginSession { account, .. } => {
                        Some(Response::LoginSessionOpened(account.map_or(100, |id| id.0)))
                    }
                    Request::SubscribeThread(ConnectionId::LoginSession(_)) => {
                        Some(Response::Thread(login_session(true).window()))
                    }
                    Request::ListAgentSessions { .. } => {
                        Some(Response::AgentSessions(AgentSessions::Listed(Vec::new())))
                    }
                    Request::UpdateAgentSettings { .. }
                    | Request::UpdateSharedAccountSettings { .. }
                    | Request::UseSharedAccountSettings { .. } => Some(Response::Ok),
                    _ => None,
                }
            });
            client.set_accounts_for_test([(mock.clone(), accounts)].into(), cx);
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = open_page_with_dialogs(cx);
    page.update_in(cx, |page, window, cx| page.show_agents(window, cx));
    cx.run_until_parked();
    let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let sent = |request: &Request| requests.borrow().contains(request);
    let shown = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        cx.debug_bounds(selector).is_some()
    };
    let set_model = |model_id: &str| AgentSettingsChange::SetDefaultConfigOption {
        config_id: "model".into(),
        value: Some(model(model_id)),
    };
    click("agent-row-mock", cx);

    // Work, the account for new threads, uses Shared's defaults, and its switch gives it
    // its own.
    click("agent-tab-defaults", cx);
    assert!(shown("use-shared-defaults", cx));
    assert!(!shown("agent-default-model", cx));
    click("use-shared-defaults", cx);
    assert!(sent(&Request::UseSharedAccountSettings {
        agent_id: mock.clone(),
        account: Some(AccountId(1)),
        section: SharedAccountSection::Defaults,
        on: false,
    }));

    // Shared's menus change Shared, with the options Work offers.
    click("account-picker", cx);
    click("account-picker-shared", cx);
    assert!(!shown("use-shared-defaults", cx));
    click("agent-default-model", cx);
    click("MENU_ITEM-Sonnet", cx);
    assert!(sent(&Request::UpdateSharedAccountSettings {
        agent_id: mock.clone(),
        change: set_model("sonnet"),
    }));

    // Personal sets its own, so its menus are its own.
    click("account-picker", cx);
    click("account-picker-2", cx);
    assert!(shown("use-shared-defaults", cx));
    click("agent-default-model", cx);
    click("MENU_ITEM-Haiku", cx);
    assert!(sent(&Request::UpdateAgentSettings {
        agent_id: mock.clone(),
        account: Some(AccountId(2)),
        change: set_model("haiku"),
    }));

    // Its variables are Shared's, hidden until it sets its own, then read again.
    click("agent-tab-environment", cx);
    let env_rows = |cx: &mut gpui::VisualTestContext| {
        page.read_with(cx, |page, cx| {
            let panel = page.agent_panel().expect("the agent is open");
            let keys: Vec<String> = panel
                .env_rows
                .iter()
                .map(|row| row.key.read(cx).text().to_string())
                .collect();
            (panel.env_view, keys)
        })
    };
    assert!(shown("use-shared-env", cx));
    assert_eq!(
        env_rows(cx),
        (
            AccountView::Account(Some(AccountId(2))),
            vec!["PROXY".to_string()]
        )
    );
    accounts.accounts[1].choices.own_env = true;
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(mock.clone(), accounts.clone())].into(), cx)
    });
    cx.run_until_parked();
    assert_eq!(
        env_rows(cx),
        (
            AccountView::Account(Some(AccountId(2))),
            vec!["PERSONAL_TOKEN".to_string()]
        )
    );

    // Shared's variables save to Shared.
    click("account-picker", cx);
    click("account-picker-shared", cx);
    assert!(!shown("use-shared-env", cx));
    assert_eq!(
        env_rows(cx),
        (AccountView::Shared, vec!["PROXY".to_string()])
    );
    page.update(cx, |page, cx| {
        if let Some(panel) = page.agent_panel_mut() {
            panel.env_rows.clear();
        }
        page.save_env(cx);
    });
    assert!(sent(&Request::UpdateSharedAccountSettings {
        agent_id: mock.clone(),
        change: AgentSettingsChange::SetEnv(BTreeMap::new()),
    }));

    // The Threads tab lists one account's threads, so it has no Shared.
    click("agent-tab-threads", cx);
    click("account-picker", cx);
    assert!(shown("account-picker-1", cx));
    assert!(!shown("account-picker-shared", cx));
}

/// The mock agent offering `models` as its model setting's choices.
fn model_options(models: &[(&str, &str)]) -> Vec<acp::SessionConfigOption> {
    let choices: Vec<serde_json::Value> = models
        .iter()
        .map(|(value, name)| serde_json::json!({"value": value, "name": name}))
        .collect();
    serde_json::from_value(serde_json::json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": models[0].0, "options": choices},
    ]))
    .expect("options")
}

pub(super) fn shared_model_preferences(
    agent_id: &AgentId,
    cx: &mut gpui::VisualTestContext,
) -> ModelPreferences {
    cx.update(|_, cx| {
        Machines::local(cx)
            .read(cx)
            .model_preferences()
            .get(agent_id)
            .cloned()
            .unwrap_or_default()
    })
}

fn global_favorite_models(
    cx: &mut gpui::VisualTestContext,
) -> Vec<agentz_protocol::models::FavoriteModel> {
    cx.update(|_, cx| {
        AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .favorite_models
            .clone()
    })
}

/// The Models tab (`design/model-visibility`, topics 1, 7, 8 and 15 A, with
/// `design/model-picker` topic 8 C): every model the agent offers, starred into the global
/// favorites and switched off to hide it, in the groups All and Hidden from picker, dragged
/// within its group, with a filter from nine models up and Hide Deprecated. With one account
/// it changes Shared's choices, the app's, and Defaults' Model menu then offers the shown
/// models and a hidden default.
#[gpui::test]
fn the_models_tab_stars_hides_orders_and_filters_the_agents_models(cx: &mut TestAppContext) {
    let mock = AgentId::new("mock");
    let external = AgentSettings {
        known_config_options: model_options(&[
            ("auto", "Auto"),
            ("opus", "Opus 5.5"),
            ("sonnet", "Sonnet 5.5"),
            ("haiku", "Haiku 5"),
            ("gpt", "GPT 6"),
            ("mini", "GPT 6 Mini"),
            ("gemini", "Gemini 4"),
            ("grok", "Grok 5"),
            ("old", "Opus 4.1 [Deprecated]"),
        ]),
        default_config_options: BTreeMap::from([(
            "model".to_string(),
            acp::SessionConfigOptionValue::value_id("gpt".to_string()),
        )]),
        ..AgentSettings::default()
    };
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![listing("mock", "Mock", InstallState::installed("2.0.0"))],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        client.update(cx, |client, cx| {
            client.set_agent_settings_for_test([(mock.clone(), external)].into(), cx)
        });
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1000.), px(1600.)));
    page.update_in(cx, |page, window, cx| page.show_agents(window, cx));
    cx.run_until_parked();
    let bounds = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"))
    };
    let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let center = bounds(selector, cx).center();
        cx.simulate_click(center, gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let shown = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        cx.debug_bounds(selector).is_some()
    };
    let above = |upper: &'static str, lower: &'static str, cx: &mut gpui::VisualTestContext| {
        bounds(upper, cx).bottom() <= bounds(lower, cx).top()
    };
    click("agent-row-mock", cx);
    click("agent-tab-models", cx);

    // One account, so no menu; nothing is starred or hidden yet, so there are no groups.
    assert!(!shown("account-picker", cx));
    assert!(shown("models-filter", cx));
    assert!(!shown("models-group-all", cx));
    assert!(above("model-row-auto", "model-row-opus", cx));

    click("model-star-sonnet", cx);
    assert!(
        global_favorite_models(cx).contains(&agentz_protocol::models::FavoriteModel::new(
            mock.clone(),
            None,
            "sonnet"
        ))
    );
    assert!(!shown("models-group-favorites", cx));
    assert!(!shown("models-group-all", cx));
    // Starring doesn't order the list here; favorites are ordered in the picker.
    assert!(above("model-row-auto", "model-row-sonnet", cx));

    click("model-shown-gpt", cx);
    assert!(!shared_model_preferences(&mock, cx).is_shown("gpt"));
    assert!(shown("models-group-hidden-from-picker", cx));
    assert!(above("model-row-old", "model-row-gpt", cx));

    click("models-hide-deprecated", cx);
    assert!(!shared_model_preferences(&mock, cx).is_shown("old"));

    // A row dragged by its grip takes the place of the one it's dropped on.
    let grip = bounds("model-grip-grok", cx).center();
    let target = bounds("model-row-auto", cx).center();
    cx.simulate_mouse_down(grip, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_move(target, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_up(target, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        shared_model_preferences(&mock, cx).order,
        [
            "grok", "auto", "opus", "sonnet", "haiku", "gpt", "mini", "gemini", "old"
        ]
    );
    assert!(above("model-row-grok", "model-row-auto", cx));

    click("models-filter", cx);
    cx.simulate_input("opus");
    cx.run_until_parked();
    assert!(shown("model-row-opus", cx));
    assert!(shown("model-row-old", cx));
    assert!(!shown("model-row-sonnet", cx));
    cx.simulate_input("x");
    cx.run_until_parked();
    assert!(shown("models-no-match", cx));

    // Defaults' Model menu offers the shown models, and the hidden default in its place.
    click("agent-tab-defaults", cx);
    click("agent-default-model", cx);
    assert!(shown("agent-default-hidden-model", cx));
    assert!(shown("MENU_ITEM-Sonnet 5.5", cx));
    assert!(!shown("MENU_ITEM-Opus 4.1 [Deprecated]", cx));
}

/// With two accounts, the Models tab has Defaults' Account menu with Shared first, even
/// before the accounts share settings. On an account, "Use shared settings" says what
/// Shared has; off, the account gets a copy of Shared's to change, kept on its machine,
/// and on again the copy goes (`design/model-visibility`, topic 5 A).
#[gpui::test]
fn an_account_can_keep_its_own_models(cx: &mut TestAppContext) {
    let mock = AgentId::new("mock");
    let mut mock_listing = listing("mock", "Mock", InstallState::installed("2.0.0"));
    mock_listing.accounts = Some(AccountSupport {
        folder: "/tmp/agentz-test/accounts/mock".into(),
        ..AccountSupport::default()
    });
    let mut work = account(1, Some("Work"), Some(AccountStatus::default()));
    work.settings.known_config_options =
        model_options(&[("sonnet", "Sonnet"), ("haiku", "Haiku"), ("opus", "Opus")]);
    let mut accounts = AgentAccounts {
        accounts: vec![
            work,
            account(2, Some("Personal"), Some(AccountStatus::default())),
        ],
        default_account: Some(AccountId(1)),
        last_id: 2,
        ..AgentAccounts::default()
    };
    let shared = ModelPreferences {
        hidden: ["haiku".to_string()].into(),
        favorites: Default::default(),
        order: Vec::new(),
    };
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![mock_listing],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        let requests = requests.clone();
        let accounts = accounts.clone();
        client.update(cx, |client, cx| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    Request::OpenLoginSession { account, .. } => {
                        Some(Response::LoginSessionOpened(account.map_or(100, |id| id.0)))
                    }
                    Request::SubscribeThread(ConnectionId::LoginSession(_)) => {
                        Some(Response::Thread(login_session(true).window()))
                    }
                    Request::UpdateAgentSettings { .. } => Some(Response::Ok),
                    _ => None,
                }
            });
            client.set_accounts_for_test([(mock.clone(), accounts)].into(), cx);
            client.set_model_preferences_for_test([(mock.clone(), shared.clone())].into(), cx);
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1000.), px(1200.)));
    page.update_in(cx, |page, window, cx| page.show_agents(window, cx));
    cx.run_until_parked();
    let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let shown = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        cx.debug_bounds(selector).is_some()
    };
    let set_models = |models: Option<ModelPreferences>| Request::UpdateAgentSettings {
        agent_id: mock.clone(),
        account: Some(AccountId(1)),
        change: AgentSettingsChange::SetModels(models),
    };
    click("agent-row-mock", cx);
    click("agent-tab-models", cx);

    // Work, the account for new threads, uses Shared's.
    assert!(shown("account-picker", cx));
    assert!(shown("use-shared-models", cx));
    assert!(!shown("model-row-sonnet", cx));
    click("use-shared-models", cx);
    assert!(
        requests
            .borrow()
            .contains(&set_models(Some(shared.clone())))
    );

    // Once the server has Work's copy, the list is Work's.
    accounts.accounts[0].settings.models = Some(shared.clone());
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(mock.clone(), accounts.clone())].into(), cx)
    });
    cx.run_until_parked();
    assert!(shown("model-row-sonnet", cx));

    // Another account's offers, which can list other models, leave Work's list as it is.
    accounts.accounts[1].settings.known_config_options = model_options(&[("gpt", "GPT")]);
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(mock.clone(), accounts.clone())].into(), cx)
    });
    cx.run_until_parked();
    assert!(shown("model-row-sonnet", cx));
    assert!(!shown("model-row-gpt", cx));
    click("model-shown-sonnet", cx);
    let mut own = shared;
    own.set_shown("sonnet", false);
    assert!(requests.borrow().contains(&set_models(Some(own))));

    // Shared's list says Work sets its own.
    click("account-picker", cx);
    click("account-picker-shared", cx);
    assert!(shown("account-picker-note", cx));
    assert!(!shown("use-shared-models", cx));
    assert!(shown("model-row-sonnet", cx));

    // On again, Work's copy goes.
    click("account-picker", cx);
    click("account-picker-1", cx);
    click("use-shared-models", cx);
    assert!(requests.borrow().contains(&set_models(None)));
}
