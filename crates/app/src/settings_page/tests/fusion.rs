//! Devin's fusion on the agent's settings tabs (design/devin-fusion): the Defaults tab's
//! "Fusion pairing" row — Lead and Sidekick dropdowns saving a real pair value — the
//! Models tab's one row per lead whose switch hides all its pairings, and the account's
//! "Remembered sidekicks" it can Forget, sharing defaults or not.

use super::*;

use agentz_protocol::agents::RememberedSidekick;
use agentz_protocol::models::ModelGrammar;

const DEVIN_MODELS: &str = include_str!("../../../../agent_thread/test_support/devin_models.json");

/// The recorded model list as the `model` option.
fn devin_options(current: &str) -> Vec<acp::SessionConfigOption> {
    let fixture: serde_json::Value = serde_json::from_str(DEVIN_MODELS).expect("the fixture");
    let models = fixture["options"].clone();
    serde_json::from_value(serde_json::json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": current, "options": models},
    ]))
    .expect("options")
}

/// Devin installed, speaking the fusion grammar.
fn devin_listing() -> AgentListing {
    let mut listing = listing(
        "devin",
        "Devin",
        InstallState::Installed {
            version: "3.0.0".into(),
            update_available: false,
        },
    );
    listing.accounts = Some(AccountSupport {
        folder: "/tmp/agentz-test/accounts/devin".into(),
        model_grammar: ModelGrammar::Devin,
        ..AccountSupport::default()
    });
    listing
}

fn click(selector: &'static str, cx: &mut gpui::VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

fn shown(selector: &'static str, cx: &mut gpui::VisualTestContext) -> bool {
    cx.debug_bounds(selector).is_some()
}

fn set_fusion(account: Option<AccountId>, value: Option<&str>) -> Request {
    Request::UpdateAgentSettings {
        agent_id: AgentId::new("devin"),
        account,
        change: AgentSettingsChange::SetDefaultFusion(value.map(str::to_string)),
    }
}

/// The "Fusion pairing" row's menus: each lead once, every sidekick — ones the set lead
/// can't pair with dimmed and inert — a pick keeping the compatible half and saving the
/// real pair value as `default_fusion`.
#[gpui::test]
fn the_fusion_pairing_row_picks_a_lead_and_a_sidekick(cx: &mut TestAppContext) {
    let devin = AgentId::new("devin");
    let external = AgentSettings {
        known_config_options: devin_options("swe-2-high"),
        default_fusion: Some("fusion-claude-sonnet-5-5-high-sidekick-swe-2-medium".to_string()),
        ..AgentSettings::default()
    };
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![devin_listing()],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        let requests = requests.clone();
        client.update(cx, |client, cx| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    Request::OpenLoginSession { account, .. } => {
                        Some(Response::LoginSessionOpened(account.map_or(100, |id| id.0)))
                    }
                    Request::SubscribeThread(ConnectionId::LoginSession(_)) => {
                        Some(Response::Thread(login_session(true)))
                    }
                    _ => None,
                }
            });
            client.set_agent_settings_for_test([(devin.clone(), external)].into(), cx);
        });
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = open_page_with_dialogs(cx);
    page.update_in(cx, |page, window, cx| page.show_agents(window, cx));
    cx.run_until_parked();
    click("agent-row-devin", cx);
    click("agent-tab-defaults", cx);

    let sent = |request: &Request| requests.borrow().contains(request);
    assert!(shown("fusion-default-lead", cx));
    assert!(shown("fusion-default-sidekick", cx));

    // Picking a sidekick keeps the lead.
    click("fusion-default-sidekick", cx);
    click("MENU_ITEM-SWE-2 High", cx);
    assert!(sent(&set_fusion(
        None,
        Some("fusion-claude-sonnet-5-5-high-sidekick-swe-2-high")
    )));

    // The sidekick menu offers every sidekick, but one the set lead can't pair with — its
    // own model — is dimmed and a click on it asks for nothing.
    click("fusion-default-sidekick", cx);
    click("MENU_ITEM-Claude Sonnet 5.5 Medium", cx);
    cx.dispatch_action(menu::Cancel);
    cx.run_until_parked();
    assert!(!sent(&set_fusion(
        None,
        Some("fusion-claude-opus-5-5-medium-sidekick-claude-sonnet-5-5-medium")
    )));

    // Picking a lead keeps a sidekick it pairs with.
    click("fusion-default-lead", cx);
    assert!(shown("MENU_ITEM-Claude Opus 5.5", cx));
    click("MENU_ITEM-Claude Opus 5.5", cx);
    assert!(sent(&set_fusion(
        None,
        Some("fusion-claude-opus-5-5-medium-sidekick-swe-2-medium")
    )));

    // And the Model menu collapses the pairings to the leads — "Claude Opus 5.5 +
    // SWE-2 Medium", distinct from the plain "Claude Opus 5.5" — not a row per pairing.
    click("agent-default-model", cx);
    assert!(shown("MENU_ITEM-SWE-2", cx));
    assert!(shown("MENU_ITEM-Claude Opus 5.5", cx));
    assert!(shown("MENU_ITEM-Claude Opus 5.5 + SWE-2 Medium", cx));
    assert!(!shown(
        "MENU_ITEM-Fusion (Claude Opus 5.5 Medium + SWE-2 Medium)",
        cx
    ));
    // A pick closes the menu (the default model was already SWE-2 High).
    click("MENU_ITEM-SWE-2", cx);

    // Hiding a pairing moves its lead's entry to the next shown pair — no hidden pair
    // shows in the menu.
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings
                        .model_preferences
                        .entry(devin.clone())
                        .or_default()
                        .hidden
                        .insert("fusion-claude-opus-5-5-medium-sidekick-swe-2-medium".to_string());
                },
                cx,
            )
        })
    });
    cx.run_until_parked();
    click("agent-default-model", cx);
    assert!(shown("MENU_ITEM-Claude Opus 5.5 + SWE-2 High", cx));
    assert!(!shown("MENU_ITEM-Claude Opus 5.5 + SWE-2 Medium", cx));
}

/// The account's remembered sidekicks list on its Defaults tab even while it uses Shared's
/// — each its lead, "+ sidekick" and last used — and Forget drops only that account's.
#[gpui::test]
fn remembered_sidekicks_show_and_forget_while_sharing(cx: &mut TestAppContext) {
    let devin = AgentId::new("devin");
    let mut work = account(1, Some("Work"), Some(AccountStatus::default()));
    work.settings = AgentSettings {
        known_config_options: devin_options("swe-2-high"),
        fusion_sidekicks: BTreeMap::from([(
            "claude-sonnet-5-5".to_string(),
            RememberedSidekick {
                sidekick: "swe-2-high".to_string(),
                used_at: crate::clock::now() - Duration::from_secs(2 * 86_400),
            },
        )]),
        ..AgentSettings::default()
    };
    let accounts = AgentAccounts {
        accounts: vec![
            work,
            account(2, Some("Personal"), Some(AccountStatus::default())),
        ],
        default_account: Some(AccountId(1)),
        shared: Some(SharedAccountSettings::default()),
        ..AgentAccounts::default()
    };
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![devin_listing()],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        let requests = requests.clone();
        client.update(cx, |client, cx| {
            client.answer_for_test(move |request| {
                requests.borrow_mut().push(request.clone());
                match request {
                    Request::OpenLoginSession { account, .. } => {
                        Some(Response::LoginSessionOpened(account.map_or(100, |id| id.0)))
                    }
                    Request::SubscribeThread(ConnectionId::LoginSession(id)) => {
                        Some(Response::Thread(login_session(*id != 2)))
                    }
                    Request::ListAgentSessions { .. } => {
                        Some(Response::AgentSessions(AgentSessions::Listed(Vec::new())))
                    }
                    _ => None,
                }
            });
            client.set_accounts_for_test([(devin.clone(), accounts)].into(), cx);
        });
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = open_page_with_dialogs(cx);
    page.update_in(cx, |page, window, cx| page.show_agents(window, cx));
    cx.run_until_parked();
    click("agent-row-devin", cx);
    click("agent-tab-defaults", cx);

    // Sharing Shared's defaults, the account shows only its switch — and still its own
    // remembered sidekicks.
    assert!(shown("use-shared-defaults", cx));
    assert!(!shown("fusion-default-lead", cx));
    assert!(shown("remembered-sidekicks", cx));
    assert!(shown("remembered-sidekick-claude-sonnet-5-5", cx));

    click("forget-sidekick-claude-sonnet-5-5", cx);
    let sent = |request: &Request| requests.borrow().contains(request);
    assert!(sent(&Request::UpdateAgentSettings {
        agent_id: devin,
        account: Some(AccountId(1)),
        change: AgentSettingsChange::ForgetFusionSidekick("claude-sonnet-5-5".to_string()),
    }));
}

/// The Models tab lists one row per fusion lead — its resolved pairing's value, the plain
/// pairs never shown as rows — and its switch hides every pairing the lead makes at once.
#[gpui::test]
fn the_models_tab_folds_pairings_and_their_switch_hides_all(cx: &mut TestAppContext) {
    let devin = AgentId::new("devin");
    let external = AgentSettings {
        known_config_options: devin_options("swe-2-high"),
        ..AgentSettings::default()
    };
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![devin_listing()],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        client.update(cx, |client, cx| {
            client.set_agent_settings_for_test([(devin.clone(), external)].into(), cx)
        });
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1000.), px(1600.)));
    page.update_in(cx, |page, window, cx| page.show_agents(window, cx));
    cx.run_until_parked();
    click("agent-row-devin", cx);
    click("agent-tab-models", cx);

    // One row per lead on its preferred pairing; the other pairings have no rows.
    assert!(shown(
        "model-row-fusion-claude-opus-5-5-medium-sidekick-swe-2-medium",
        cx
    ));
    assert!(shown(
        "model-row-fusion-claude-sonnet-5-5-high-sidekick-swe-2-medium",
        cx
    ));
    assert!(!shown(
        "model-row-fusion-claude-opus-5-5-medium-sidekick-swe-2-high",
        cx
    ));
    assert!(shown("model-row-swe-2-high", cx));
    assert!(shown("model-row-claude-opus-4-6", cx));

    // The lead's switch hides every pair it makes.
    click(
        "model-shown-fusion-claude-opus-5-5-medium-sidekick-swe-2-medium",
        cx,
    );
    let preferences = super::account_settings::shared_model_preferences(&devin, cx);
    for member in [
        "fusion-claude-opus-5-5-medium-sidekick-swe-2-medium",
        "fusion-claude-opus-5-5-medium-sidekick-swe-2-high",
        "fusion-claude-opus-5-5-medium-sidekick-claude-sonnet-5-5-medium",
    ] {
        assert!(!preferences.is_shown(member), "{member} is hidden");
    }
    assert!(preferences.is_shown("fusion-claude-sonnet-5-5-high-sidekick-swe-2-medium"));
    assert!(shown("models-group-hidden-from-picker", cx));
}
