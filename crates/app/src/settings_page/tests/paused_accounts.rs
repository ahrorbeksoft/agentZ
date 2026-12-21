//! A paused account in Settings (design/upstream-features topic 10): its line and card say
//! Paused and show no usage, and its card's Enabled switch pauses it or turns it on again.

use super::*;

#[gpui::test]
fn a_paused_account_says_so_and_its_enabled_switch_turns_it_on(cx: &mut TestAppContext) {
    let hour = Duration::from_secs(3600);
    let mock = AgentId::new("mock");
    let mut mock_listing = listing(
        "mock",
        "Mock",
        InstallState::Installed {
            version: "2.0.0".into(),
            update_available: false,
        },
    );
    mock_listing.accounts = Some(AccountSupport {
        folder: "/tmp/agentz-test/accounts/mock".into(),
        reads_usage: true,
        ..AccountSupport::default()
    });
    let status = |email: &str| AccountStatus {
        email: Some(email.into()),
        plan: Some("Team".into()),
        windows: vec![
            limit("5-hour", 40., 2 * hour, 5 * hour),
            limit("Weekly", 60., 72 * hour, 168 * hour),
        ],
        ..AccountStatus::default()
    };
    let mut side = account(2, Some("Side"), Some(status("side@acme.co")));
    side.choices.paused = true;
    let accounts = AgentAccounts {
        accounts: vec![account(1, Some("Work"), Some(status("work@acme.co"))), side],
        // A paused default hands New Threads to the next account.
        default_account: Some(AccountId(2)),
        last_id: 2,
        ..AgentAccounts::default()
    };
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    let _client = cx.update(|cx| {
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
                    agents: vec![mock_listing],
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
                        Some(Response::Thread(login_session(true).window()))
                    }
                    Request::UpdateAccount { .. } => Some(Response::Ok),
                    _ => None,
                }
            });
            client.set_accounts_for_test([(AgentId::new("mock"), accounts)].into(), cx);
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
    click("agent-row-mock", cx);
    let sent = |request: &Request| requests.borrow().contains(request);

    // Its line says Paused where its limits would be; the next account is the default.
    assert!(cx.debug_bounds("account-tag-paused-2").is_some());
    assert!(cx.debug_bounds("account-tag-paused-1").is_none());
    assert!(cx.debug_bounds("limit-line-1-bar-0").is_some());
    assert!(cx.debug_bounds("limit-line-2-bar-0").is_none());

    // An account that's on pauses from its card.
    click("account-line-1", cx);
    assert!(cx.debug_bounds("account-tag-default-1").is_some());
    assert!(cx.debug_bounds("account-paused-1").is_none());
    assert!(cx.debug_bounds("limit-1-window-0").is_some());
    click("account-enabled-1", cx);
    assert!(sent(&Request::UpdateAccount {
        agent_id: mock.clone(),
        account: Some(AccountId(1)),
        change: AccountChange::SetPaused(true),
    }));
    click("account-dialog-close", cx);

    // A paused card has no limits or read, and its Enabled is off.
    click("account-line-2", cx);
    assert!(cx.debug_bounds("account-card-2").is_some());
    assert!(cx.debug_bounds("account-paused-2").is_some());
    assert!(cx.debug_bounds("limit-2-window-0").is_none());
    assert!(cx.debug_bounds("account-read-2").is_none());
    let enabled = cx
        .debug_bounds("account-enabled-2")
        .expect("the card has Enabled");
    let at_limit = cx
        .debug_bounds("at-limit-2")
        .expect("its other settings stay");
    assert!(enabled.top() < at_limit.top());
    click("account-enabled-2", cx);
    assert!(sent(&Request::UpdateAccount {
        agent_id: mock,
        account: Some(AccountId(2)),
        change: AccountChange::SetPaused(false),
    }));
    // Its usage isn't read while it's paused, so its menu has no Refresh Usage.
    click("account-menu-2", cx);
    assert!(cx.debug_bounds("account-menu-refresh").is_none());
}
