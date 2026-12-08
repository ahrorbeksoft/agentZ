//! Settings › Usage's tests: the table per agent, the timeline, and cloud accounts.

use super::*;

/// Settings › Usage has a table per agent: a column per window, "All N accounts" with what's
/// left across them, then a row per account, without the agents that read no usage or the
/// accounts found logged out. A row opens its account on the agent's page.
#[gpui::test]
fn the_usage_page_has_a_table_per_agent(cx: &mut TestAppContext) {
    let hour = Duration::from_secs(3600);
    let mock = AgentId::new("mock");
    let other = AgentId::new("other");
    let installed = InstallState::Installed {
        version: "2.0.0".into(),
        update_available: false,
    };
    let mut mock_listing = listing("mock", "Mock", installed.clone());
    mock_listing.accounts = Some(AccountSupport {
        folder: "/tmp/agentz-test/accounts/mock".into(),
        reads_usage: true,
        ..AccountSupport::default()
    });
    let mut other_listing = listing("other", "Other", installed);
    other_listing.accounts = Some(AccountSupport::default());
    let status = |windows: Vec<LimitWindow>| AccountStatus {
        windows,
        ..AccountStatus::default()
    };
    let five_hour = |used_percent: f64| limit("5-hour", used_percent, 2 * hour, 5 * hour);
    let mut logged_out = account(3, Some("Old"), Some(status(vec![five_hour(0.)])));
    logged_out.logged_in = Some(false);
    let accounts = AgentAccounts {
        accounts: vec![
            account(
                1,
                Some("Work"),
                Some(status(vec![
                    five_hour(100.),
                    limit("Weekly", 56., 72 * hour, 168 * hour),
                ])),
            ),
            account(2, Some("Side"), Some(status(vec![five_hour(0.)]))),
            logged_out,
            account(4, Some("Personal"), Some(status(vec![five_hour(38.)]))),
        ],
        last_id: 4,
        ..AgentAccounts::default()
    };
    let other_accounts = AgentAccounts {
        accounts: vec![account(1, None, Some(status(vec![five_hour(10.)])))],
        last_id: 1,
        ..AgentAccounts::default()
    };

    // Each account counts the same: 62, 0 and 100 left are 54 across them.
    let table = UsageTable::new(account_entries(&accounts));
    assert_eq!(table.columns, vec!["5-hour", "Weekly"]);
    let rows: Vec<Option<AccountId>> = table.rows.iter().map(|entry| entry.account).collect();
    assert_eq!(
        rows,
        vec![Some(AccountId(1)), Some(AccountId(2)), Some(AccountId(4))]
    );
    let now = SystemTime::now();
    let pooled: Vec<Option<u8>> = (0..3)
        .map(|column| {
            table
                .pooled(column, now)
                .map(|window| window.left_percent())
        })
        .collect();
    assert_eq!(pooled, vec![Some(54), Some(44), None]);
    // Past their resets, the 5-hour windows are left out until they're read again.
    let later = now + 3 * hour;
    let pooled: Vec<Option<u8>> = (0..2)
        .map(|column| {
            table
                .pooled(column, later)
                .map(|window| window.left_percent())
        })
        .collect();
    assert_eq!(pooled, vec![None, Some(44)]);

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
                    agents: vec![mock_listing, other_listing],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        client.update(cx, |client, cx| {
            client.answer_for_test(move |request| match request {
                Request::OpenLoginSession { account, .. } => {
                    Some(Response::LoginSessionOpened(account.map_or(100, |id| id.0)))
                }
                Request::SubscribeThread(ConnectionId::LoginSession(_)) => {
                    Some(Response::Thread(login_session(true)))
                }
                _ => None,
            });
            client.set_accounts_for_test(
                [(mock.clone(), accounts), (other, other_accounts)].into(),
                cx,
            );
        });
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Usage, window, cx)
    });
    cx.run_until_parked();

    assert!(cx.debug_bounds("usage-mock").is_some());
    assert!(cx.debug_bounds("usage-other").is_none());
    let all = cx
        .debug_bounds("usage-mock-all")
        .expect("the accounts together");
    let work = cx.debug_bounds("usage-mock-1").expect("an account");
    let side = cx.debug_bounds("usage-mock-2").expect("another account");
    let personal = cx.debug_bounds("usage-mock-4").expect("a third account");
    assert!(all.top() < work.top() && work.top() < side.top());
    assert!(side.top() < personal.top());
    assert!(cx.debug_bounds("usage-mock-3").is_none());
    assert!(cx.debug_bounds("limit-usage-mock-all-bar-1").is_some());
    assert!(cx.debug_bounds("limit-usage-mock-4-bar-0").is_some());
    assert!(cx.debug_bounds("limit-usage-mock-4-bar-1").is_none());

    let weekly = cx
        .debug_bounds("limit-usage-mock-1-bar-1")
        .expect("Work's weekly window");
    assert!(weekly.left() > work.left() + work.size.width / 2.);
    cx.simulate_click(work.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(agent_page_id(&page, cx).as_deref(), Some("mock"));
    page.read_with(cx, |page, _| {
        assert!(page.section == Section::Agents);
        assert!(
            page.agent_panel()
                .is_some_and(|panel| panel.tab == AgentTab::Account)
        );
    });
}

/// Under the tables, the timeline has a lane per account under its agent, drawing its
/// longest window that fits two weeks, a tick where its limit reset expires, and a lane
/// for an account with no window counting down. 5-hour draws only the 5-hour windows, and
/// a lane opens its account on the agent's page.
#[gpui::test]
fn the_usage_timeline_has_a_lane_per_account(cx: &mut TestAppContext) {
    let hour = Duration::from_secs(3600);
    let installed = InstallState::Installed {
        version: "2.0.0".into(),
        update_available: false,
    };
    let support = AccountSupport {
        folder: "/tmp/agentz-test/accounts/mock".into(),
        reads_usage: true,
        ..AccountSupport::default()
    };
    let mut mock_listing = listing("mock", "Mock", installed.clone());
    mock_listing.accounts = Some(support.clone());
    let mut codex_listing = listing("codex", "Codex", installed);
    codex_listing.accounts = Some(support);
    let status = |windows: Vec<LimitWindow>| AccountStatus {
        windows,
        ..AccountStatus::default()
    };
    let mut unused_weekly = limit("Weekly", 0., hour, 168 * hour);
    unused_weekly.resets_at = None;
    let mock_accounts = AgentAccounts {
        accounts: vec![
            account(
                1,
                Some("Work"),
                Some(status(vec![
                    limit("5-hour", 30., 2 * hour, 5 * hour),
                    limit("Weekly", 56., 72 * hour, 168 * hour),
                    limit("Monthly", 20., 400 * hour, 720 * hour),
                ])),
            ),
            account(2, Some("Side"), Some(status(vec![unused_weekly]))),
        ],
        last_id: 2,
        ..AgentAccounts::default()
    };
    let codex_accounts = AgentAccounts {
        accounts: vec![account(
            1,
            None,
            Some(AccountStatus {
                limit_resets: Some(LimitResets {
                    available: 1,
                    next_expires_at: Some(SystemTime::now() + 100 * hour),
                }),
                ..status(vec![limit("Weekly", 19., 120 * hour, 168 * hour)])
            }),
        )],
        last_id: 1,
        ..AgentAccounts::default()
    };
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
                    agents: vec![mock_listing, codex_listing],
                    is_fetching: false,
                    fetch_error: None,
                },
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
            );
        });
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(4000.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Usage, window, cx)
    });
    cx.run_until_parked();

    let timeline = cx.debug_bounds("usage-timeline").expect("the timeline");
    let table = cx.debug_bounds("usage-mock").expect("Mock's table");
    assert!(timeline.top() > table.bottom());
    // Codex sorts first, as its table does.
    let codex = cx.debug_bounds("timeline-codex-1").expect("Codex's lane");
    let work = cx.debug_bounds("timeline-mock-1").expect("Work's lane");
    let side = cx.debug_bounds("timeline-mock-2").expect("Side's lane");
    assert!(codex.top() < work.top() && work.top() < side.top());
    assert!(cx.debug_bounds("timeline-mock-1-current").is_some());
    assert!(cx.debug_bounds("timeline-codex-1-limit-reset").is_some());
    assert!(cx.debug_bounds("timeline-mock-2-idle").is_some());
    assert!(cx.debug_bounds("usage-timeline-legend").is_some());

    let zoom = cx
        .debug_bounds("usage-timeline-zoom")
        .expect("the zoom switch");
    let five_hour = gpui::point(zoom.right() - px(20.), zoom.center().y);
    cx.simulate_click(five_hour, gpui::Modifiers::none());
    cx.run_until_parked();
    page.read_with(cx, |page, _| {
        assert_eq!(page.usage_timeline_zoom, TimelineZoom::FiveHour)
    });
    let work = cx
        .debug_bounds("timeline-mock-1")
        .expect("Work's 5-hour lane");
    assert!(cx.debug_bounds("timeline-codex-1").is_none());
    assert!(cx.debug_bounds("timeline-mock-2").is_none());

    cx.simulate_click(
        gpui::point(work.left() + px(40.), work.center().y),
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(agent_page_id(&page, cx).as_deref(), Some("mock"));
}

/// Settings › Usage has a Cloud section after the agents, even with no agent that reads
/// its limits: Proton's balance with Add Credit (design/cloud topic 13 C). An account
/// that's signed out isn't in it.
#[gpui::test]
fn the_usage_page_shows_each_cloud_account(cx: &mut TestAppContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client.update(cx, |client, cx| {
            let mut proton = provider_state(
                Provider::Proton,
                ProviderStatus::SignedIn {
                    version: "1.0.0".into(),
                    account: "me@example.com".into(),
                },
            );
            proton.usage = Some(CloudUsage::Balance {
                balance_micro_usd: Some(24_200_000),
                running_hours: 29.35,
                charged_micro_usd: 804_000,
            });
            client.set_cloud_for_test(
                CloudSnapshot {
                    providers: vec![proton],
                    ..Default::default()
                },
                cx,
            );
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Usage, window, cx)
    });
    cx.run_until_parked();

    assert!(
        cx.debug_bounds("usage-cloud-proton").is_some(),
        "Proton's account is shown"
    );
    assert!(cx.debug_bounds("usage-cloud-proton-add-credit").is_some());

    client.update(cx, |client, cx| {
        let mut cloud = client.cloud().clone();
        cloud.providers[0].status = ProviderStatus::SignedOut {
            version: "1.0.0".into(),
        };
        client.set_cloud_for_test(cloud, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("usage-cloud-proton").is_none());
}
