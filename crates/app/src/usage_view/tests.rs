//! The Usage sheet's tests: a card per login across machines, two to a row under its agent,
//! the timeline under them, the status line, and the machine filter the app's settings keep.

use std::cell::RefCell;
use std::time::{Duration, SystemTime};

use agentz_protocol::accounts::{
    Account, AccountChoices, AccountStatus, AccountSupport, AgentAccounts, LimitWindow,
    SettingsSource, StatusRead,
};
use agentz_protocol::agents::{
    AgentListing, AgentSettings, InstallState, RegistryAgentMetadata, RegistrySnapshot,
};
use agentz_protocol::spaces::SpacesSnapshot;
use gpui::{Modifiers, TestAppContext, VisualTestContext};

use super::card::read_tooltip;
use super::*;
use crate::app_settings::AppSettings;
use crate::server_client::ServerClient;

fn mock_listing() -> AgentListing {
    AgentListing {
        metadata: RegistryAgentMetadata {
            id: AgentId::new("mock"),
            name: "Mock".into(),
            description: "Mock, for tests".into(),
            version: "2.0.0".into(),
            repository: None,
            website: None,
            license_url: None,
            icon: None,
        },
        supports_current_platform: true,
        install_state: InstallState::Installed {
            version: "2.0.0".into(),
            update_available: false,
        },
        custom_command: None,
        accounts: Some(AccountSupport {
            folder: "/tmp/agentz-test/accounts/mock".into(),
            reads_usage: true,
            ..AccountSupport::default()
        }),
    }
}

/// A logged-in account read `age` ago, with a 5-hour window `used` percent used.
fn account(id: u64, label: Option<&str>, email: &str, used: f64, age: Duration) -> Account {
    Account {
        id: AccountId(id),
        choices: AccountChoices {
            label: label.map(str::to_string),
            ..AccountChoices::default()
        },
        settings: AgentSettings::default(),
        settings_from: SettingsSource::default(),
        logged_in: Some(true),
        logs_in_with_key: false,
        status: Some(StatusRead {
            status: AccountStatus {
                email: Some(email.to_string()),
                plan: Some("Pro".to_string()),
                windows: vec![LimitWindow {
                    label: "5-hour".into(),
                    used_percent: used,
                    resets_at: Some(SystemTime::now() + Duration::from_secs(7200)),
                    length: Some(Duration::from_secs(5 * 3600)),
                }],
                ..AccountStatus::default()
            },
            read_at: SystemTime::now() - age,
        }),
        read_error: None,
    }
}

/// This Mac and devbox1 connected, proton still connecting: Dana's login is on all three,
/// Sam's on This Mac only and Kim's on devbox1 only.
fn usage_sheet(cx: &mut TestAppContext) -> (Entity<UsageView>, &mut VisualTestContext) {
    let minute = Duration::from_secs(60);
    cx.update(|cx| {
        crate::init_for_test(cx);
        let machines = [
            (
                MachineId::Local,
                "This Mac",
                vec![
                    account(1, Some("Work"), "dana@example.com", 30., 10 * minute),
                    account(2, Some("Side"), "sam@example.com", 5., 10 * minute),
                ],
            ),
            (
                MachineId::Remote(1),
                "devbox1",
                vec![
                    account(1, Some("Devbox"), "Dana@example.com", 64., minute),
                    account(2, None, "kim@example.com", 12., minute),
                ],
            ),
            (
                MachineId::Remote(2),
                "proton",
                vec![account(3, None, "dana@example.com", 40., 30 * minute)],
            ),
        ];
        let clients = machines
            .into_iter()
            .map(|(machine, label, accounts)| {
                let client = ServerClient::new_for_test(
                    machine,
                    label.into(),
                    SpacesSnapshot::default(),
                    cx,
                );
                client
                    .read(cx)
                    .registry()
                    .clone()
                    .update(cx, |registry, cx| {
                        registry.set_snapshot(
                            RegistrySnapshot {
                                agents: vec![mock_listing()],
                                is_fetching: false,
                                fetch_error: None,
                            },
                            cx,
                        )
                    });
                client.update(cx, |client, cx| {
                    let last_id = accounts.iter().map(|account| account.id.0).max();
                    client.set_accounts_for_test(
                        [(
                            AgentId::new("mock"),
                            AgentAccounts {
                                accounts,
                                last_id: last_id.unwrap_or_default(),
                                ..AgentAccounts::default()
                            },
                        )]
                        .into(),
                        cx,
                    );
                    if machine != MachineId::Remote(2) {
                        client.set_session_loaded_for_test(cx);
                    }
                });
                client
            })
            .collect();
        crate::machines::init_for_test(clients, cx);
    });
    let (view, cx) = cx.add_window_view(|_, cx| UsageView::new(cx));
    cx.simulate_resize(gpui::size(px(980.), px(2000.)));
    cx.run_until_parked();
    (view, cx)
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> gpui::Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
}

/// One login on three machines is one card, named as This Mac names it and showing devbox1's
/// newer read; the cards sit two to a row under their agent, the timeline under them, and a
/// click on a card opens the account on This Mac's agent page.
#[gpui::test]
fn a_login_on_several_machines_is_one_card(cx: &mut TestAppContext) {
    let (view, cx) = usage_sheet(cx);
    let agent = bounds(cx, "usage-mock");
    let dana = bounds(cx, "usage-mock-local-1");
    let sam = bounds(cx, "usage-mock-local-2");
    let kim = bounds(cx, "usage-mock-remote-1-2");
    assert!(cx.debug_bounds("usage-mock-remote-1-1").is_none());
    assert!(cx.debug_bounds("usage-mock-remote-2-3").is_none());
    assert!(agent.contains(&dana.center()));
    assert_eq!(dana.top(), sam.top());
    assert!(sam.left() > dana.right());
    assert!(kim.top() > dana.bottom());
    assert!(bounds(cx, "usage-timeline").top() > kim.bottom());

    view.read_with(cx, |view, cx| {
        let agents = view.usage_agents(cx);
        let dana = &agents[0].accounts[0];
        assert_eq!(dana.entry.name.as_ref(), "Work");
        assert_eq!(
            dana.machines().collect::<Vec<_>>(),
            vec![MachineId::Local, MachineId::Remote(1), MachineId::Remote(2)]
        );
        assert_eq!(dana.newest_copy().machine, MachineId::Remote(1));
        assert_eq!(dana.entry.windows[0].used_percent, 64.);
    });
    assert!(read_tooltip("devbox1", SystemTime::now()).starts_with("Read on devbox1 at "));
    assert!(cx.debug_bounds("usage-mock-local-1-read").is_some());

    let opened = std::rc::Rc::new(RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&view, move |_, event, _| {
            if let UsageViewEvent::OpenAccount { machine, agent_id } = event {
                opened.borrow_mut().push((*machine, agent_id.clone()));
            }
        })
        .detach();
    });
    cx.simulate_click(dana.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        opened.borrow().as_slice(),
        &[(MachineId::Local, AgentId::new("mock"))]
    );
}

/// A line under the header says what's partial while a machine connects, and none shows once
/// it's left out.
#[gpui::test]
fn the_status_line_names_a_machine_still_connecting(cx: &mut TestAppContext) {
    let (view, cx) = usage_sheet(cx);
    assert!(cx.debug_bounds("usage-status").is_some());
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.machine_state(MachineId::Remote(2), cx),
            Some(("Connecting…".into(), Color::Muted))
        );
        assert_eq!(view.machine_state(MachineId::Remote(1), cx), None);
    });

    cx.update(|_, cx| {
        let mut machines = UsageView::filters(cx).machines;
        machines.set_shown(&MachineId::Remote(2), false);
        UsageView::set_machine_filter(machines, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("usage-status").is_none());
}

/// Unticking devbox1 in "All machines ⌄" leaves out its accounts and keeps the pick in the
/// app's settings, which write it with the rest.
#[gpui::test]
fn the_machine_filter_is_kept_in_the_app_settings(cx: &mut TestAppContext) {
    let (view, cx) = usage_sheet(cx);
    let menu = bounds(cx, "usage-machines");
    cx.simulate_click(menu.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("usage-machines-all").is_some());
    let devbox = bounds(cx, "usage-machines-1");
    cx.simulate_click(devbox.center(), Modifiers::none());
    cx.run_until_parked();

    let filters = cx.update(|_, cx| UsageView::filters(cx));
    assert!(!filters.machines.shows(&MachineId::Remote(1)));
    assert!(filters.machines.shows(&MachineId::Local));
    // The menu stays open for the next tick; Escape closes it.
    assert!(cx.debug_bounds("usage-machines-all").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("usage-mock-remote-1-2").is_none());
    assert!(cx.debug_bounds("usage-mock-local-1").is_some());
    view.read_with(cx, |view, cx| {
        let agents = view.usage_agents(cx);
        let dana = &agents[0].accounts[0];
        assert_eq!(
            dana.machines().collect::<Vec<_>>(),
            vec![MachineId::Local, MachineId::Remote(2)]
        );
    });

    let settings = cx.update(|_, cx| AppSettingsStore::global(cx).read(cx).settings().clone());
    let written = serde_json::to_value(&settings).expect("settings serialize");
    let read: AppSettings = serde_json::from_value(written).expect("settings deserialize");
    assert_eq!(read.usage_filters, filters);
}
