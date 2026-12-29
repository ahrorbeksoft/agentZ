//! Usage and Stats as sheets: the sidebar foot's buttons that open them, what closes them,
//! the focus they give back, and the Stats header's picks the app's settings keep.

use agentz_protocol::accounts::AccountSupport;
use agentz_protocol::agents::{
    AgentId, AgentListing, InstallState, RegistryAgentMetadata, RegistrySnapshot,
};
use gpui::{Modifiers, TestAppContext, VisualTestContext, point};

use super::settings_sheet_tests::{shell_with_a_terminal, terminal_is_focused};
use super::sheets::{SHEET_INSET, SHEET_MAX, SHEET_MIN, sheet_size};
use super::*;
use crate::app_settings::AppSettingsStore;
use crate::stats_view::{StatsMetric, StatsRange};
use crate::{OpenStats, OpenUsage};

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> gpui::Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
}

/// A sheet sits centered in the dimmed window under the title bar, at its size for it
/// (topic 12 A).
pub(super) fn assert_fills_the_window(sheet: gpui::Bounds<Pixels>, backdrop: gpui::Bounds<Pixels>) {
    assert_eq!(sheet.size, sheet_size(backdrop.size));
    assert_eq!(sheet.center(), backdrop.center());
}

/// 85% of the window, between SHEET_MIN (860 × 580) and SHEET_MAX (1020 × 820), never past its
/// edges (`design/app-redesign` topic 6 B).
#[test]
fn sheets_grow_with_the_window_within_bounds() {
    use gpui::size;
    // A 1440 × 900 window's space under the title bar caps width at 1020 px.
    assert_eq!(
        sheet_size(size(px(1440.), px(860.))),
        size(px(1020.), px(731.))
    );
    assert_eq!(sheet_size(size(px(3000.), px(2000.))), SHEET_MAX);
    assert_eq!(sheet_size(size(px(1000.), px(660.))), SHEET_MIN);
    assert_eq!(
        sheet_size(size(px(800.), px(500.))),
        size(px(800.) - SHEET_INSET * 2., px(500.) - SHEET_INSET * 2.)
    );
}

fn shown_sheet(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<&'static str> {
    shell.read_with(cx, |shell, _| {
        if shell.settings_page.is_some() {
            return Some("settings");
        }
        shell.usage_sheet.as_ref().map(|(sheet, _)| sheet.name())
    })
}

/// The sidebar ends in a 44 px foot with two labelled 32 px buttons, Settings and Usage
/// (`design/usage-panel` topic 8 A); Stats has no button of its own, being the Usage sheet's
/// "Activity & Cost". Usage opens its own sheet the size of Settings',
/// whose switch goes to Stats and back, Escape closes it, and a click on the dimmed app closes
/// Stats.
#[gpui::test]
fn the_sidebar_foot_opens_usage_and_stats_as_sheets(cx: &mut TestAppContext) {
    let (shell, cx) = shell_with_a_terminal(cx);
    let foot = bounds(cx, "sidebar-foot");
    let settings = bounds(cx, "sidebar-foot-settings");
    let usage = bounds(cx, "sidebar-foot-usage");
    assert!(cx.debug_bounds("sidebar-foot-stats").is_none());
    assert_eq!(foot.size.height, px(44.));
    for button in [settings, usage] {
        assert_eq!(button.size.height, px(32.));
        // Wide enough for its icon and its name.
        assert!(button.size.width > px(56.), "{button:?}");
        // Centered under the foot's 1 px top border.
        assert!(
            (button.center().y - foot.center().y).abs() <= px(1.),
            "{button:?} in {foot:?}"
        );
    }
    assert!(settings.right() <= usage.left());

    cx.simulate_click(usage.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(shown_sheet(&shell, cx), Some("usage"));
    let sheet = bounds(cx, "usage-sheet");
    assert_fills_the_window(sheet, bounds(cx, "usage-backdrop"));
    assert!(sheet.contains(&bounds(cx, "close-usage").center()));
    assert!(cx.debug_bounds("usage-machines").is_some());
    // Each agent's card has its own ↻ in place of the header's.
    assert!(cx.debug_bounds("usage-refresh").is_none());
    // Clicking "Activity & Cost" in the sheet's header tabs switches to Stats in place.
    let tabs = bounds(cx, "usage-sheet-tabs");
    cx.simulate_click(
        point(tabs.left() + tabs.size.width * 0.75, tabs.center().y),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(shown_sheet(&shell, cx), Some("stats"));
    let tabs = bounds(cx, "usage-sheet-tabs");
    cx.simulate_click(
        point(tabs.left() + tabs.size.width * 0.25, tabs.center().y),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(shown_sheet(&shell, cx), Some("usage"));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(shown_sheet(&shell, cx), None);

    cx.simulate_click(usage.center(), Modifiers::none());
    cx.run_until_parked();
    let tabs = bounds(cx, "usage-sheet-tabs");
    cx.simulate_click(
        point(tabs.left() + tabs.size.width * 0.75, tabs.center().y),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(shown_sheet(&shell, cx), Some("stats"));
    let sheet = bounds(cx, "stats-sheet");
    assert_fills_the_window(sheet, bounds(cx, "stats-backdrop"));
    for part in [
        "usage-machines",
        "stats-agents",
        "stats-range",
        "stats-metric",
        "stats-refresh",
        "stats-total",
    ] {
        assert!(
            sheet.contains(&bounds(cx, part).center()),
            "{part} is in the sheet"
        );
    }
    let backdrop = bounds(cx, "stats-backdrop");
    cx.simulate_click(
        point(backdrop.left() + px(4.), backdrop.bottom() - px(4.)),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(shown_sheet(&shell, cx), None);
}

/// Closing Usage gives the terminal its focus back. One sheet shows at a time: Settings opened
/// over Usage takes its place, and closing it gives back the focus from before Usage opened.
#[gpui::test]
fn a_sheet_opened_over_another_takes_its_place(cx: &mut TestAppContext) {
    let (shell, cx) = shell_with_a_terminal(cx);
    let open_usage = |cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            shell.open_usage(&OpenUsage, window, cx)
        });
        cx.run_until_parked();
    };
    open_usage(cx);
    assert!(!terminal_is_focused(&shell, cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(shown_sheet(&shell, cx), None);
    assert!(terminal_is_focused(&shell, cx));

    open_usage(cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_settings(&OpenSettings, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(shown_sheet(&shell, cx), Some("settings"));
    assert!(cx.debug_bounds("usage-sheet").is_none());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(shown_sheet(&shell, cx), None);
    assert!(terminal_is_focused(&shell, cx));
}

/// The header is Settings' bar (`design/usage-3` topic 5 A), the same on both tabs: 48 px,
/// the breadcrumb 20 px in with "Usage › All machines ⌄", the switch and × in the same places.
/// Stats' agent filter and ↻ sit in its own toolbar, under the header.
#[gpui::test]
fn the_header_is_the_same_on_both_tabs(cx: &mut TestAppContext) {
    let (shell, cx) = shell_with_a_terminal(cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_usage(&OpenUsage, window, cx)
    });
    cx.run_until_parked();
    let parts = [
        "usage-header",
        "usage-breadcrumb",
        "usage-machines",
        "usage-sheet-tabs",
        "close-usage",
    ];
    let usage: Vec<_> = parts.iter().map(|part| bounds(cx, part)).collect();
    let header = usage[0];
    assert_eq!(header.size.height, px(48.));
    let sheet = bounds(cx, "usage-sheet");
    // Inside the sheet's 1 px border.
    assert_eq!(header.top() - sheet.top(), px(1.));
    assert_eq!(usage[1].left() - header.left(), px(20.));
    assert!(cx.debug_bounds("stats-agents").is_none());
    assert!(cx.debug_bounds("stats-refresh").is_none());

    shell.update_in(cx, |shell, window, cx| {
        shell.open_stats(&OpenStats, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(shown_sheet(&shell, cx), Some("stats"));
    let stats: Vec<_> = parts.iter().map(|part| bounds(cx, part)).collect();
    assert_eq!(usage, stats);
    let toolbar = bounds(cx, "stats-toolbar");
    assert!(toolbar.top() >= header.bottom());
    for part in ["stats-agents", "stats-refresh"] {
        let part = bounds(cx, part);
        assert!(toolbar.contains(&part.center()), "{part:?} in {toolbar:?}");
    }
    assert_eq!(bounds(cx, "stats-refresh").size.height, px(22.));
}

/// On a phone the switch is under the bar with the machines, which lay under it with both in
/// one, and Back is where every other page has it.
#[gpui::test]
fn the_header_fits_a_phone(cx: &mut TestAppContext) {
    let (shell, cx) = shell_with_a_terminal(cx);
    cx.simulate_resize(gpui::size(px(390.), px(844.)));
    shell.update_in(cx, |shell, window, cx| {
        shell.open_usage(&OpenUsage, window, cx)
    });
    cx.run_until_parked();
    let back = bounds(cx, "close-usage");
    let machines = bounds(cx, "usage-machines");
    let tabs = bounds(cx, "usage-sheet-tabs");
    assert!(back.right() <= machines.left() && machines.right() <= px(390.));
    assert!(machines.bottom() <= tabs.top() && tabs.right() <= px(390.));
    cx.simulate_click(back.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(shown_sheet(&shell, cx), None);
}

/// The Stats toolbar's range and Cost | Tokens are kept in the app's settings, so the sheet
/// opens again as it was left.
#[gpui::test]
fn the_stats_header_picks_are_remembered(cx: &mut TestAppContext) {
    let (shell, cx) = shell_with_a_terminal(cx);
    let open = |cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            shell.open_stats(&OpenStats, window, cx)
        });
        cx.run_until_parked();
    };
    let filters = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            AppSettingsStore::global(cx)
                .read(cx)
                .settings()
                .stats_filters
                .clone()
        })
    };
    open(cx);
    assert_eq!(filters(cx).range, StatsRange::Month);
    assert_eq!(filters(cx).metric, StatsMetric::Cost);
    // The second of four segments, and the second of two.
    let range = bounds(cx, "stats-range");
    cx.simulate_click(
        point(range.left() + range.size.width * 3. / 8., range.center().y),
        Modifiers::none(),
    );
    let metric = bounds(cx, "stats-metric");
    cx.simulate_click(
        point(metric.right() - metric.size.width / 4., metric.center().y),
        Modifiers::none(),
    );
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(shown_sheet(&shell, cx), None);

    open(cx);
    assert_eq!(filters(cx).range, StatsRange::Week);
    assert_eq!(filters(cx).metric, StatsMetric::Tokens);
}

/// An agent that can report limits.
fn mock_listing(install_state: InstallState) -> AgentListing {
    AgentListing {
        metadata: RegistryAgentMetadata {
            id: AgentId::new("mock"),
            name: "Mock".into(),
            description: "Mock, for tests".into(),
            version: "1.0.0".into(),
            repository: None,
            website: None,
            license_url: None,
            icon: None,
        },
        supports_current_platform: true,
        install_state,
        custom_command: None,
        accounts: Some(AccountSupport {
            folder: "/tmp/agentz-test/accounts/mock".into(),
            reads_usage: true,
            ..AccountSupport::default()
        }),
    }
}

/// Usage with no limits to show: Install an Agent… opens Settings' registry in its place, and
/// with an agent that can report limits Add Account… opens the agent's page with Add Account's
/// dialog over it.
#[gpui::test]
fn the_empty_usage_pages_lead_to_settings(cx: &mut TestAppContext) {
    let (shell, cx) = shell_with_a_terminal(cx);
    let client = cx.update(|_, cx| Machines::local(cx));
    client.update(cx, |client, cx| {
        client.hold_unanswered_for_test();
        client.set_session_loaded_for_test(cx)
    });
    let registry = client.read_with(cx, |client, _| client.registry().clone());
    let list_mock = |install_state: InstallState, cx: &mut VisualTestContext| {
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![mock_listing(install_state)],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        shell.update_in(cx, |shell, window, cx| {
            shell.open_usage(&OpenUsage, window, cx)
        });
        cx.run_until_parked();
    };
    let click = |selector: &'static str, cx: &mut VisualTestContext| {
        let button = bounds(cx, selector);
        cx.simulate_click(button.center(), Modifiers::none());
        cx.run_until_parked();
    };
    list_mock(InstallState::NotInstalled, cx);
    click("usage-install-agent", cx);
    assert_eq!(shown_sheet(&shell, cx), Some("settings"));
    assert!(cx.debug_bounds("registry-card-mock").is_some());

    let installed = InstallState::Installed {
        version: "1.0.0".into(),
        update_available: false,
        is_updating: false,
        update_error: None,
    };
    list_mock(installed, cx);
    assert_eq!(shown_sheet(&shell, cx), Some("usage"));
    click("usage-add-account", cx);
    assert_eq!(shown_sheet(&shell, cx), Some("settings"));
    assert!(cx.debug_bounds("add-account-dialog").is_some());
}

/// Activity & Cost's New Thread closes the sheet first, then does what New Thread does: here,
/// with no agent installed, that's Settings › Agents.
#[gpui::test]
fn the_empty_stats_page_starts_a_thread(cx: &mut TestAppContext) {
    let (shell, cx) = shell_with_a_terminal(cx);
    let client = cx.update(|_, cx| Machines::local(cx));
    client.update(cx, |client, cx| client.set_online_for_test(cx));
    shell.update_in(cx, |shell, window, cx| {
        shell.open_stats(&OpenStats, window, cx)
    });
    cx.run_until_parked();
    shell.update(cx, |shell, cx| {
        let Some((super::sheets::UsageSheet::Stats(view), _)) = &shell.usage_sheet else {
            panic!("Stats is open");
        };
        view.update(cx, |_, cx| {
            cx.emit(crate::stats_view::StatsViewEvent::NewThread)
        });
    });
    cx.run_until_parked();
    assert_eq!(shown_sheet(&shell, cx), Some("settings"));
}

/// The browser's Back from a sheet leaves the thread under it as it was, a file in its place or
/// the phone's changes over it, as closing the sheet does. To another thread, it opens that.
#[gpui::test]
fn going_back_from_a_sheet_keeps_what_was_under_it(cx: &mut TestAppContext) {
    use super::full_place::tests::{is_shown, key, open_file, open_five, press};
    use crate::web_routes::Route;

    let (shell, cx) = open_five(cx);
    let show = |route: Route, cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| shell.show_route(route, window, cx));
        cx.run_until_parked();
    };
    open_file(&shell, "/tmp/demo/src/pay.ts", cx);
    assert!(is_shown("full-place", cx));
    show(Route::Settings, cx);
    show(Route::Thread(key(5)), cx);
    assert!(!shell.read_with(cx, |shell, _| shell.has_sheet()));
    assert!(is_shown("full-place", cx));

    show(Route::Usage, cx);
    show(Route::Thread(key(6)), cx);
    assert!(!shell.read_with(cx, |shell, _| shell.has_sheet()));
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.active_thread),
        Some(key(6))
    );

    cx.simulate_resize(gpui::size(px(390.), px(844.)));
    shell.update_in(cx, |shell, window, cx| {
        window.focus(&shell.focus_handle, cx)
    });
    cx.run_until_parked();
    press(crate::ToggleDiff, cx);
    assert!(is_shown("diff-panel", cx));
    show(Route::Settings, cx);
    show(Route::Thread(key(6)), cx);
    assert!(is_shown("diff-panel", cx));
}
