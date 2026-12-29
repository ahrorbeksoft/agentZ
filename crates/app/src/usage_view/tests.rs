//! The Usage sheet's tests: a row per login across machines in its agent's group, what its
//! accounts have left in the group's header and the timeline under them, a row's hover card, the status line, and
//! the machine filter the app's settings keep.

mod empty;

use std::cell::RefCell;
use std::time::Duration;

use agentz_protocol::accounts::{
    Account, AccountChoices, AccountStatus, AccountSupport, AgentAccounts, LimitPool, LimitWindow,
    SettingsSource, StatusRead,
};
use agentz_protocol::agents::{
    AgentListing, AgentSettings, InstallState, RegistryAgentMetadata, RegistrySnapshot,
};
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
        exit_error: None,
        status: Some(StatusRead {
            status: AccountStatus {
                email: Some(email.to_string()),
                plan: Some("Pro".to_string()),
                windows: vec![LimitWindow {
                    label: "5-hour".into(),
                    used_percent: used,
                    resets_at: Some(crate::clock::now() + Duration::from_secs(7200)),
                    length: Some(Duration::from_secs(5 * 3600)),
                }],
                ..AccountStatus::default()
            },
            read_at: crate::clock::now() - age,
        }),
        read_error: None,
        sync_targets: Vec::new(),
        credential_revision: 0,
        credential_sha256: None,
        synced_from: None,
        long_lived_login: Default::default(),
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
            resets_at: Some(crate::clock::now() + Duration::from_secs(3600)),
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
            resets_at: Some(crate::clock::now() + resets_in),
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
            let client = ServerClient::new_for_test(machine, label.into(), cx);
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
/// newer read; the rows sit one under another in their unified agent card, the timeline under
/// them, and a click on a row opens nothing.
#[gpui::test]
fn a_login_on_several_machines_is_one_row(cx: &mut TestAppContext) {
    let (view, cx) = usage_sheet(cx);
    let agent = bounds(cx, "usage-mock");
    let dana = bounds(cx, "usage-mock-local-1");
    let sam = bounds(cx, "usage-mock-local-2");
    let kim = bounds(cx, "usage-mock-remote-1-2");
    assert!(cx.debug_bounds("usage-mock-remote-1-1").is_none());
    assert!(cx.debug_bounds("usage-mock-remote-2-3").is_none());
    assert!(agent.contains(&bounds(cx, "usage-tile-mock-0").center()));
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

    // A row is no link: a stray click must not leave the sheet.
    let opened = std::rc::Rc::new(RefCell::new(0));
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(&view, move |_, event, _| {
            if let UsageViewEvent::OpenAccount { .. } = event {
                *opened.borrow_mut() += 1;
            }
        })
        .detach();
    });
    cx.simulate_click(dana.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(*opened.borrow(), 0);
}

/// Each agent's card has its own ↻, which reads that agent's accounts again on every
/// machine that's in, and spins until the reads come in; the sheet's header has none.
#[gpui::test]
fn each_agent_refreshes_its_own_accounts(cx: &mut TestAppContext) {
    let (view, cx) = usage_sheet(cx);
    assert!(cx.debug_bounds("usage-refresh").is_none());
    let requests: std::rc::Rc<RefCell<Vec<(MachineId, Request)>>> = Default::default();
    cx.update(|_, cx| {
        for client in Machines::global(cx).read(cx).clients().to_vec() {
            let machine = client.read(cx).machine();
            let requests = requests.clone();
            client.update(cx, |client, _| {
                client.answer_for_test(move |request| {
                    requests.borrow_mut().push((machine, request.clone()));
                    matches!(request, Request::RefreshUsage { .. })
                        .then_some(agentz_protocol::Response::Ok)
                })
            });
        }
    });
    let refresh = bounds(cx, "usage-refresh-mock");
    cx.simulate_click(refresh.center(), Modifiers::none());
    cx.run_until_parked();
    let mut refreshed: Vec<_> = requests
        .borrow()
        .iter()
        .filter_map(|(machine, request)| match request {
            Request::RefreshUsage { agent_id, account } => {
                Some((*machine, agent_id.0.to_string(), *account))
            }
            _ => None,
        })
        .collect();
    refreshed.sort_by_key(|(machine, _, account)| (format!("{machine:?}"), *account));
    // proton is still connecting, so only This Mac's and devbox1's are read.
    assert_eq!(
        refreshed,
        vec![
            (MachineId::Local, "mock".to_string(), Some(AccountId(1))),
            (MachineId::Local, "mock".to_string(), Some(AccountId(2))),
            (MachineId::Remote(1), "mock".to_string(), Some(AccountId(1))),
            (MachineId::Remote(1), "mock".to_string(), Some(AccountId(2))),
        ]
    );
    assert!(view.read_with(cx, |view, _| view.is_refreshing(&AgentId::new("mock"))));
}

/// The unified agent card's header pools each window with its pool qualifier (Dana's
/// `5-hour · Gemini Models` at 36% and `5-hour · Claude and GPT models` at 20%, plus Sam's
/// 95% and Kim's 88% pooled as `5-hour` at 92%).
#[gpui::test]
fn the_agent_card_pools_an_agents_accounts(cx: &mut TestAppContext) {
    let (view, cx) = usage_sheet(cx);
    let card = bounds(cx, "usage-mock");
    assert!(card.contains(&bounds(cx, "usage-tile-mock-0").center()));
    view.read_with(cx, |view, cx| {
        let agents = view.usage_agents(cx);
        let now = crate::clock::now();
        let pools = pool::pooled_windows(&agents[0], now);
        assert_eq!(
            pools
                .iter()
                .map(|p| (p.label.as_str(), p.left_percent))
                .collect::<Vec<_>>(),
            vec![
                ("5-hour · Gemini Models", 36),
                ("5-hour · Claude and GPT models", 20),
                ("5-hour", 92),
            ]
        );
    });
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
    let now = crate::clock::now();
    assert!(read_tooltip("devbox1", now).starts_with("on devbox1 at "));
    // Another day's has the day in place of "at", as the app's other times.
    let days_ago = read_tooltip("devbox1", now - Duration::from_secs(3 * 86_400));
    assert!(
        days_ago.starts_with("on devbox1 ") && !days_ago.contains(" at "),
        "{days_ago}"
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
        let mut machines = machine_filter(cx);
        machines.set_shown(&MachineId::Remote(2), false);
        sheet_header::set_machine_filter(machines, cx);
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

    let machines = cx.update(|_, cx| machine_filter(cx));
    assert!(!machines.shows(&MachineId::Remote(1)));
    assert!(machines.shows(&MachineId::Local));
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
    assert_eq!(read.usage_filters.machines, machines);
}

/// Each row adapts its grid to its window count: 1 window takes full width, 2 or 4 windows lay
/// out in 2 clean columns (so 4 windows become a 2 × 2 grid without empty voids), and each
/// window's label, remaining percentage and reset countdown stay cleanly inside its card.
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
    let near = |a: Pixels, b: Pixels| (a - b).abs() < px(1.);
    let sam = "usage-mock-local-2";
    let first = window(cx, sam, 0);
    let second = window(cx, sam, 1);
    let third = window(cx, sam, 2);
    let fourth = window(cx, sam, 3);
    // 4 windows form a clean 2 × 2 grid.
    assert_eq!(first.top(), second.top());
    assert!(second.left() > first.right());
    assert!(near(first.size.width, second.size.width));
    assert_eq!(third.left(), first.left());
    assert_eq!(fourth.left(), second.left());
    assert!(third.top() >= first.bottom());
    assert_eq!(third.top(), fourth.top());
    assert!(fourth.right() <= bounds(cx, sam).right());
    // 1 window spans the full windows area (much wider than a half-width card).
    let single = window(cx, "usage-mock-remote-1-2", 0);
    assert!(single.size.width > first.size.width * 1.5);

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
            assert!(note.right() <= window.right(), "{row} {index}: {note:?}");
        }
    }
}

/// In a window as narrow as a phone a row's meters go under its account, one under another or
/// side by side as they fit, none past the row's edge.
#[gpui::test]
fn meters_stay_in_a_narrow_window(cx: &mut TestAppContext) {
    let sam = with_four_windows(account(
        2,
        Some("Side"),
        "sam@example.com",
        5.,
        Duration::from_secs(600),
    ));
    let (_, cx) = usage_sheet_with(sam, cx);
    let row = "usage-mock-local-2";
    for width in [px(320.), px(390.), px(560.)] {
        cx.simulate_resize(gpui::size(width, px(3000.)));
        cx.run_until_parked();
        let edges = bounds(cx, row);
        assert!(edges.right() <= width, "{edges:?} at {width:?}");
        for index in 0..4 {
            let card = bounds(cx, format!("{row}-window-{index}").leak());
            assert!(
                card.left() >= edges.left() && card.right() <= edges.right(),
                "{card:?} in {edges:?} at {width:?}"
            );
            assert!(card.size.width >= px(131.), "{card:?} at {width:?}");
        }
    }
    // Under the account where only one would fit beside it, two across once there's room.
    for (width, two_across) in [(px(320.), false), (px(460.), true)] {
        cx.simulate_resize(gpui::size(width, px(3000.)));
        cx.run_until_parked();
        let avatar = bounds(cx, "usage-mock-local-2-avatar");
        let first = bounds(cx, "usage-mock-local-2-window-0");
        let second = bounds(cx, "usage-mock-local-2-window-1");
        assert!(first.top() > avatar.bottom(), "{width:?}");
        assert_eq!(first.top() == second.top(), two_across, "{width:?}");
    }
}

/// Three windows side by side, the first running out: at the sheet's narrowest and widest its
/// "Runs out in …" is whole, with the reset beside it or wrapped under it, never cut off.
#[gpui::test]
fn the_pace_is_not_cut_off_three_across(cx: &mut TestAppContext) {
    let hour = Duration::from_secs(3600);
    let mut sam = account(
        2,
        Some("Side"),
        "sam@example.com",
        5.,
        Duration::from_secs(600),
    );
    let window =
        |label: &str, used_percent: f64, resets_in: Duration, length: Duration| LimitWindow {
            label: label.into(),
            used_percent,
            resets_at: Some(crate::clock::now() + resets_in),
            length: Some(length),
        };
    sam.status.as_mut().expect("a read").status.windows = vec![
        window("Session", 70., 2 * hour, 5 * hour),
        window("Weekly", 72., 51 * hour, 168 * hour),
        window("Fable", 7., 51 * hour, 168 * hour),
    ];
    let (_, cx) = usage_sheet_with(sam, cx);
    let row = "usage-mock-local-2";
    for width in [px(860.), px(1020.)] {
        cx.simulate_resize(gpui::size(width, px(2000.)));
        cx.run_until_parked();
        let window = bounds(cx, "usage-mock-local-2-window-0");
        let third = bounds(cx, "usage-mock-local-2-window-2");
        assert_eq!(window.top(), third.top(), "three across at {width:?}");
        let pace = bounds(cx, "limit-usage-mock-local-2-pace-0");
        let note = bounds(cx, "usage-mock-local-2-window-0-note");
        let text = cx.update(|window, cx| {
            let pace = crate::usage_limits::pace(
                &LimitWindow {
                    label: "Session".into(),
                    used_percent: 70.,
                    resets_at: Some(crate::clock::now() + 2 * hour),
                    length: Some(5 * hour),
                },
                crate::clock::now(),
            );
            let Some(crate::usage_limits::Pace::RunsOut {
                runs_out_in: Some(runs_out_in),
                ..
            }) = pace
            else {
                panic!("the session runs out: {pace:?}");
            };
            let text = format!("Runs out in {}", crate::times::format_span(runs_out_in));
            let font_size = ui::TextSize::Small.rems(cx).to_pixels(window.rem_size());
            let font = gpui::Font {
                weight: gpui::FontWeight::SEMIBOLD,
                ..window.text_style().font()
            };
            window
                .text_system()
                .shape_line(
                    text.clone().into(),
                    font_size,
                    &[gpui::TextRun {
                        len: text.len(),
                        font,
                        color: gpui::black(),
                        ..gpui::TextRun::default()
                    }],
                    None,
                )
                .width
        });
        assert!(
            pace.size.width >= text - px(0.5),
            "{row} at {width:?}: {pace:?} holds {text:?}"
        );
        assert!(pace.right() <= window.right(), "{pace:?} in {window:?}");
        assert!(note.right() <= window.right(), "{note:?} in {window:?}");
        assert!(
            note.left() >= pace.right() || note.top() >= pace.bottom(),
            "{note:?} clear of {pace:?}"
        );
    }
}

/// The card opens from anywhere on the row but the bars, its meters included, and stays while
/// the pointer is on it over a meter.
#[gpui::test]
fn a_rows_hover_card_opens_over_its_meters(cx: &mut TestAppContext) {
    let (_, cx) = usage_sheet(cx);
    let meter = bounds(cx, "usage-mock-local-1-window-0");
    cx.simulate_mouse_move(
        gpui::point(meter.left() + px(20.), meter.top() + px(6.)),
        None,
        Modifiers::none(),
    );
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.debug_bounds("usage-mock-local-1-card").is_some());
}

/// In a narrow window a card keeps room for its words and goes to the next line instead, and
/// on a phone the windows go under the account's name.
#[gpui::test]
fn window_cards_wrap_rather_than_squeeze(cx: &mut TestAppContext) {
    let sam = with_four_windows(account(
        2,
        Some("Side"),
        "sam@example.com",
        5.,
        Duration::from_secs(600),
    ));
    let (_, cx) = usage_sheet_with(sam, cx);
    for width in [px(640.), px(390.)] {
        cx.simulate_resize(gpui::size(width, px(2000.)));
        cx.run_until_parked();
        let row = bounds(cx, "usage-mock-local-2");
        for index in 0..4 {
            let window = bounds(cx, format!("usage-mock-local-2-window-{index}").leak());
            assert!(window.size.width >= px(131.), "{width:?}: {window:?}");
            assert!(window.right() <= row.right(), "{width:?}: {window:?}");
        }
    }
    let avatar = bounds(cx, "usage-mock-local-2-avatar");
    assert!(bounds(cx, "usage-mock-local-2-windows").top() >= avatar.bottom());
}

/// An account on several machines keeps its plan readable: the machines' names give way.
#[gpui::test]
fn a_plan_beside_several_machines_is_whole(cx: &mut TestAppContext) {
    // Kim's login on all three machines, named by its email, so only the plan is beside them.
    let kim = |id| account(id, None, "kim@example.com", 5., Duration::from_secs(600));
    let (view, cx) = usage_sheet_with(kim(2), cx);
    cx.update(|_, cx| {
        let proton = Machines::global(cx)
            .read(cx)
            .client(MachineId::Remote(2), cx)
            .expect("proton");
        proton.update(cx, |client, cx| {
            client.set_accounts_for_test(
                [(
                    AgentId::new("mock"),
                    AgentAccounts {
                        accounts: vec![kim(3)],
                        last_id: 3,
                        ..AgentAccounts::default()
                    },
                )]
                .into(),
                cx,
            )
        });
    });
    cx.run_until_parked();
    let plan = "Pro".to_string();
    view.read_with(cx, |view, cx| {
        let agents = view.usage_agents(cx);
        let account = agents[0]
            .accounts
            .iter()
            .find(|account| account.key == "mock-local-2")
            .expect("Kim's row");
        assert_eq!(super::rows::account_detail(account), plan);
        assert_eq!(account.machines().count(), 3);
    });
    let drawn = bounds(cx, "usage-mock-local-2-detail");
    let row = bounds(cx, "usage-mock-local-2-windows");
    assert!(drawn.right() <= row.left());
    let width = cx.update(|window, cx| {
        let font_size = ui::TextSize::Small.rems(cx).to_pixels(window.rem_size());
        window
            .text_system()
            .shape_line(
                plan.clone().into(),
                font_size,
                &[gpui::TextRun {
                    len: plan.len(),
                    font: window.text_style().font(),
                    color: gpui::black(),
                    ..gpui::TextRun::default()
                }],
                None,
            )
            .width
    });
    assert!(drawn.size.width >= width - px(0.5), "{plan:?}: {drawn:?}");
}
