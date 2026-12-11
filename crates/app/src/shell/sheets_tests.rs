//! Usage and Stats as sheets: the sidebar foot's buttons that open them, what closes them,
//! the focus they give back, and the Stats header's picks the app's settings keep.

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

/// The sidebar ends in Settings, Usage and Stats, 28 px icon buttons in a row at its left.
/// Usage opens its own sheet the size of Settings', almost the whole window, Escape closes it, and Stats opens its sheet
/// the same way, over an empty body, which a click on the dimmed app closes.
#[gpui::test]
fn the_sidebar_foot_opens_usage_and_stats_as_sheets(cx: &mut TestAppContext) {
    let (shell, cx) = shell_with_a_terminal(cx);
    let settings = bounds(cx, "sidebar-foot-settings");
    let usage = bounds(cx, "sidebar-foot-usage");
    let stats = bounds(cx, "sidebar-foot-stats");
    for button in [settings, usage, stats] {
        assert_eq!((button.size.width, button.size.height), (px(28.), px(28.)));
        assert_eq!(button.top(), settings.top());
    }
    assert!(settings.right() <= usage.left() && usage.right() <= stats.left());

    cx.simulate_click(usage.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(shown_sheet(&shell, cx), Some("usage"));
    let sheet = bounds(cx, "usage-sheet");
    assert_fills_the_window(sheet, bounds(cx, "usage-backdrop"));
    assert!(sheet.contains(&bounds(cx, "close-usage").center()));
    assert!(cx.debug_bounds("usage-machines").is_some());
    assert!(cx.debug_bounds("usage-refresh").is_some());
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

    cx.simulate_click(stats.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(shown_sheet(&shell, cx), Some("stats"));
    let sheet = bounds(cx, "stats-sheet");
    assert_fills_the_window(sheet, bounds(cx, "stats-backdrop"));
    for part in [
        "stats-machines",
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

/// The Stats header's range and Cost | Tokens are kept in the app's settings, so the sheet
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
