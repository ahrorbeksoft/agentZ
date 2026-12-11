//! The Usage sheet's tests: a row per login across machines in its agent's group, the strip
//! of tiles over them and the timeline under them, a row's hover card, the status line, and
//! the machine filter the app's settings keep.

use std::cell::RefCell;
use std::time::{Duration, SystemTime};

use agentz_protocol::accounts::{
    Account, AccountChoices, AccountStatus, AccountSupport, AgentAccounts, LimitPool, LimitWindow,
    SettingsSource, StatusRead,
};
use agentz_protocol::agents::{
    AgentListing, AgentSettings, InstallState, RegistryAgentMetadata, RegistrySnapshot,
};
use agentz_protocol::spaces::SpacesSnapshot;
use gpui::{Modifiers, TestAppContext, VisualTestContext};

use super::hover_card::read_tooltip;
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
pub(super) fn account(
    id: u64,
    label: Option<&str>,
    email: &str,
    used: f64,
    age: Duration,
) -> Account {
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

fn with_third_party_pool(mut account: Account) -> Account {
    let status = &mut account.status.as_mut().expect("a read").status;
    status.pool = Some("Gemini Models".into());
    status.other_pools = vec![LimitPool {
        label: "Claude and GPT models".into(),
        windows: vec![LimitWindow {
            label: "5-hour".into(),
            used_percent: 80.,
            resets_at: Some(SystemTime::now() + Duration::from_secs(3600)),
            length: Some(Duration::from_secs(5 * 3600)),
        }],
    }];
    account
}

/// Antigravity's four windows: its Gemini pool's 5-hour and weekly, and the "Claude and GPT
/// models" pool's, two of them running out before they reset.
fn with_four_windows(mut account: Account) -> Account {
    let hour = Duration::from_secs(3600);
    let window =
        |label: &str, used_percent: f64, resets_in: Duration, length: Duration| LimitWindow {
            label: label.into(),
            used_percent,
            resets_at: Some(SystemTime::now() + resets_in),
            length: Some(length),
        };
    let status = &mut account.status.as_mut().expect("a read").status;
    status.pool = Some("Gemini Models".into());
    status.windows = vec![
        window("5-hour", 34., 2 * hour, 5 * hour),
        window("Weekly", 52., 100 * hour, 168 * hour),
    ];
    status.other_pools = vec![LimitPool {
        label: "Claude and GPT models".into(),
        windows: vec![
            window("5-hour", 71., hour, 5 * hour),
            window("Weekly", 88., 150 * hour, 168 * hour),
        ],
    }];
    account
}

/// This Mac and devbox1 connected, proton still connecting: Dana's login is on all three,
/// Sam's on This Mac only and Kim's on devbox1 only.
fn usage_sheet(cx: &mut TestAppContext) -> (Entity<UsageView>, &mut VisualTestContext) {
    let sam = account(
        2,
        Some("Side"),
        "sam@example.com",
        5.,
        Duration::from_secs(600),
    );
    usage_sheet_with(sam, cx)
}

/// The usage sheet with Sam's account as given.
fn usage_sheet_with(
    sam: Account,
    cx: &mut TestAppContext,
) -> (Entity<UsageView>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        set_up_machines(sam, cx);
    });
    let (view, cx) = cx.add_window_view(|_, cx| UsageView::new(cx));
    cx.simulate_resize(gpui::size(px(980.), px(2000.)));
    cx.run_until_parked();
    (view, cx)
}

/// The machines and their accounts `usage_sheet` reads, Sam's as given.
fn set_up_machines(sam: Account, cx: &mut App) {
    let minute = Duration::from_secs(60);
    let dana = with_third_party_pool(account(
        1,
        Some("Work"),
        "dana@example.com",
        30.,
        10 * minute,
    ));
    let machines = [
        (MachineId::Local, "This Mac", vec![dana, sam]),
        (
            MachineId::Remote(1),
            "devbox1",
            vec![
                with_third_party_pool(account(1, Some("Devbox"), "Dana@example.com", 64., minute)),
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
            let client =
                ServerClient::new_for_test(machine, label.into(), SpacesSnapshot::default(), cx);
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
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> gpui::Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
}

/// One login on three machines is one row, named as This Mac names it and showing devbox1's
/// newer read; the rows sit one under another in their agent's group, under the strip, the
/// timeline under them, and a click on a row opens the account on This Mac's agent page.
#[gpui::test]
fn a_login_on_several_machines_is_one_row(cx: &mut TestAppContext) {
    let (view, cx) = usage_sheet(cx);
    let strip = bounds(cx, "usage-strip");
    let agent = bounds(cx, "usage-mock");
    let dana = bounds(cx, "usage-mock-local-1");
    let sam = bounds(cx, "usage-mock-local-2");
    let kim = bounds(cx, "usage-mock-remote-1-2");
    assert!(cx.debug_bounds("usage-mock-remote-1-1").is_none());
    assert!(cx.debug_bounds("usage-mock-remote-2-3").is_none());
    assert!(agent.top() > strip.bottom());
    assert!(agent.contains(&dana.center()));
    assert_eq!(dana.left(), sam.left());
    assert!(sam.top() >= dana.bottom());
    assert!(kim.top() >= sam.bottom());
    // The group holds all its rows rather than clipping them.
    assert!(agent.bottom() >= kim.bottom());
    assert!(bounds(cx, "usage-timeline").top() > agent.bottom());
    // Each window sits in its row, its bar under its figures.
    let window = bounds(cx, "usage-mock-local-1-window-0");
    assert!(dana.contains(&window.center()));
    assert!(window.contains(&bounds(cx, "limit-usage-mock-local-1-bar-0").center()));
    // Its other pool is another window beside it, without changing which machine's read is newest.
    let third_party = bounds(cx, "usage-mock-local-1-window-1");
    assert!(dana.contains(&third_party.center()));
    assert!(third_party.left() >= window.right());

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

/// The agent's tile pools each window over its accounts (Dana's 36%, Sam's 95% and Kim's
/// 88% left: 73%), and names the account with most left.
#[gpui::test]
fn the_strip_pools_an_agents_accounts(cx: &mut TestAppContext) {
    let (view, cx) = usage_sheet(cx);
    let tile = bounds(cx, "usage-tile-mock");
    assert!(tile.contains(&bounds(cx, "usage-tile-mock-0").center()));
    view.read_with(cx, |view, cx| {
        let agents = view.usage_agents(cx);
        let now = SystemTime::now();
        let pools = pool::pooled_windows(&agents[0], now);
        assert_eq!(pools.len(), 1);
        assert_eq!(
            (pools[0].label.as_str(), pools[0].left_percent),
            ("5-hour", 73)
        );
        let most = pool::most_left(&agents[0], now).expect("an account");
        assert_eq!(agents[0].accounts[most.account].entry.name.as_ref(), "Side");
    });
}

/// Tiles in a row are one height, each ending in its "most left" line: an agent with more
/// windows than fit its tile's width made its tile alone taller, its line lower than the rest.
#[gpui::test]
fn the_strips_tiles_in_a_row_are_one_height(cx: &mut TestAppContext) {
    let (_view, cx) = usage_sheet(cx);
    cx.update(|_, cx| {
        let mut wide = mock_listing();
        wide.metadata.id = AgentId::new("wide");
        wide.metadata.name = "Wide".into();
        let mut account = account(1, None, "wide@example.com", 10., Duration::from_secs(60));
        let status = &mut account.status.as_mut().expect("a read").status;
        status.windows = ["Session", "Weekly", "Weekly · Opus", "Daily"]
            .into_iter()
            .map(|label| LimitWindow {
                label: label.into(),
                ..status.windows[0].clone()
            })
            .collect();
        let local = crate::machines::Machines::local(cx);
        local
            .read(cx)
            .registry()
            .clone()
            .update(cx, |registry, cx| {
                registry.set_snapshot(
                    RegistrySnapshot {
                        agents: vec![mock_listing(), wide],
                        is_fetching: false,
                        fetch_error: None,
                    },
                    cx,
                )
            });
        local.update(cx, |client, cx| {
            let mut accounts = client.all_accounts().clone();
            accounts.insert(
                AgentId::new("wide"),
                AgentAccounts {
                    accounts: vec![account],
                    last_id: 1,
                    ..AgentAccounts::default()
                },
            );
            client.set_accounts_for_test(accounts, cx);
        });
    });
    // Two tiles side by side, too narrow for four figures in a line.
    cx.simulate_resize(gpui::size(px(520.), px(2000.)));
    cx.run_until_parked();
    let mock = bounds(cx, "usage-tile-mock");
    let wide = bounds(cx, "usage-tile-wide");
    assert_eq!(mock.top(), wide.top(), "side by side");
    assert_eq!(mock.size.height, wide.size.height);
    assert_eq!(
        bounds(cx, "usage-tile-mock-most").bottom(),
        bounds(cx, "usage-tile-wide-most").bottom()
    );
}

/// Hovering a row shows its hover card, with which machine read it and when.
#[gpui::test]
fn a_rows_hover_card_says_when_it_was_read(cx: &mut TestAppContext) {
    let (_, cx) = usage_sheet(cx);
    assert!(cx.debug_bounds("usage-mock-local-1-card").is_none());
    let dana = bounds(cx, "usage-mock-local-1");
    // The avatar and name, clear of the bars' own tooltips.
    cx.simulate_mouse_move(
        gpui::point(dana.left() + px(40.), dana.center().y),
        None,
        Modifiers::none(),
    );
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.debug_bounds("usage-mock-local-1-card").is_some());
    assert!(cx.debug_bounds("usage-mock-local-1-read").is_some());
    assert!(read_tooltip("devbox1", SystemTime::now()).starts_with("on devbox1 at "));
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

/// Every window takes a third of its row's windows area, so the columns line up whatever an
/// account's window count; a fourth wraps under the first, in its column; and a window's
/// name, what's left and when it resets never run into each other: the reset goes first.
#[gpui::test]
fn windows_line_up_in_columns_and_wrap(cx: &mut TestAppContext) {
    let sam = with_four_windows(account(
        2,
        Some("Side"),
        "sam@example.com",
        5.,
        Duration::from_secs(600),
    ));
    let (_view, cx) = usage_sheet_with(sam, cx);
    let window = |cx: &mut VisualTestContext, row: &str, index: usize| {
        bounds(cx, format!("{row}-window-{index}").leak())
    };
    let rows = [
        ("usage-mock-local-1", 2),
        ("usage-mock-local-2", 4),
        ("usage-mock-remote-1-2", 1),
    ];
    // Laid out to half pixels.
    let near = |a: Pixels, b: Pixels| (a - b).abs() < px(1.);
    let sam = "usage-mock-local-2";
    let first = window(cx, sam, 0);
    let second = window(cx, sam, 1);
    let third = window(cx, sam, 2);
    let fourth = window(cx, sam, 3);
    // Three columns of one width, the third ending at the row's content.
    let column = second.left() - first.left();
    assert!(near(third.left() - second.left(), column));
    assert!(near(first.size.width, third.size.width));
    assert!(third.right() <= bounds(cx, sam).right());
    // The fourth wraps under the first.
    assert_eq!(fourth.left(), first.left());
    assert!(near(fourth.size.width, first.size.width));
    assert!(fourth.top() >= first.bottom(), "{fourth:?} under {first:?}");
    // Whatever their count, every row's windows share those columns.
    for (row, count) in rows {
        for index in 0..count {
            let bounds = window(cx, row, index);
            let column_start = [first, second, third][index % 3].left();
            assert!(near(bounds.left(), column_start), "{row}'s window {index}");
            assert!(
                near(bounds.size.width, first.size.width),
                "{row}'s window {index}"
            );
        }
    }

    let area = bounds(cx, "usage-mock-local-2-windows");
    assert!(near(area.size.width / 3., column), "{area:?}");

    for (row, count) in rows {
        for index in 0..count {
            let part = |cx: &mut VisualTestContext, part: &str| {
                cx.debug_bounds(format!("{row}-window-{index}-{part}").leak())
            };
            let window = window(cx, row, index);
            let label = part(cx, "label").expect("the window's name");
            let left = part(cx, "left").expect("what's left");
            let note = part(cx, "note").expect("when it resets");
            assert!(
                label.right() <= left.left(),
                "{row} {index}: {label:?} {left:?}"
            );
            assert!(left.right() <= window.right(), "{row} {index}: {left:?}");
            // Shown on the window's first line only beside them, inside the window.
            if note.top() < left.bottom() {
                assert!(
                    note.left() >= left.right(),
                    "{row} {index}: {note:?} {left:?}"
                );
                assert!(note.right() <= window.right(), "{row} {index}: {note:?}");
            }
        }
    }
}
