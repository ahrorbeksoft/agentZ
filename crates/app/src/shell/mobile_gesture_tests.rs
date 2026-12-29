//! The phone pages' edge swipe back, driven as touch scrolls (`design/mobile-view`, topic 14 A).

use std::time::Duration;

use gpui::{
    Modifiers, ScrollDelta, ScrollEvent, ScrollSource, TestAppContext, TouchPhase, point, size,
};

use super::mobile_tests::init_shell_with_thread;
use super::*;
use crate::OpenSettings;
use crate::web_routes::Route;

fn touch_scroll(
    cx: &mut gpui::VisualTestContext,
    phase: TouchPhase,
    start_x: f32,
    delta_x: f32,
    source: ScrollSource,
) {
    cx.simulate_event(ScrollEvent {
        position: point(px(start_x), px(420.)),
        delta: ScrollDelta::Pixels(point(px(delta_x), px(0.))),
        touch_phase: phase,
        source,
        modifiers: Modifiers::none(),
    });
    cx.run_until_parked();
}

fn edge_pan(cx: &mut gpui::VisualTestContext, start_x: f32, deltas: &[f32], source: ScrollSource) {
    for (index, delta) in deltas.iter().enumerate() {
        let phase = if index == 0 {
            TouchPhase::Started
        } else {
            TouchPhase::Moved
        };
        touch_scroll(cx, phase, start_x, *delta, source);
    }
    touch_scroll(cx, TouchPhase::Ended, start_x, 0., source);
}

fn settle_edge_swipe(cx: &mut gpui::VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
}

fn pushed_thread(cx: &mut TestAppContext) -> (gpui::Entity<Shell>, &mut gpui::VisualTestContext) {
    let key = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(key, window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-thread-header").is_some());
    (shell, cx)
}

#[gpui::test]
fn a_long_left_edge_swipe_goes_back_home(cx: &mut TestAppContext) {
    let (shell, cx) = pushed_thread(cx);
    edge_pan(cx, 10., &[30., 100., 100.], ScrollSource::Touch);
    settle_edge_swipe(cx);

    assert!(cx.debug_bounds("mobile-home").is_some());
    assert!(cx.debug_bounds("mobile-thread-header").is_none());
    shell.update_in(cx, |shell, window, _| {
        assert_eq!(shell.current_route(window), Route::Home);
    });
}

#[gpui::test]
fn a_short_edge_swipe_stays_on_the_thread(cx: &mut TestAppContext) {
    let (_shell, cx) = pushed_thread(cx);
    edge_pan(cx, 10., &[30.], ScrollSource::Touch);
    settle_edge_swipe(cx);

    assert!(cx.debug_bounds("mobile-thread-header").is_some());
    assert!(cx.debug_bounds("mobile-home").is_none());
}

#[gpui::test]
fn a_long_swipe_away_from_the_edge_stays_on_the_thread(cx: &mut TestAppContext) {
    let (_shell, cx) = pushed_thread(cx);
    edge_pan(cx, 120., &[30., 100., 100.], ScrollSource::Touch);
    settle_edge_swipe(cx);

    assert!(cx.debug_bounds("mobile-thread-header").is_some());
    assert!(cx.debug_bounds("mobile-home").is_none());
}

#[gpui::test]
fn a_pointer_scroll_at_the_edge_is_not_a_swipe_back(cx: &mut TestAppContext) {
    let (_shell, cx) = pushed_thread(cx);
    edge_pan(cx, 10., &[30., 100., 100.], ScrollSource::Pointer);
    settle_edge_swipe(cx);

    assert!(cx.debug_bounds("mobile-thread-header").is_some());
    assert!(cx.debug_bounds("mobile-home").is_none());
}

#[gpui::test]
fn the_settings_edge_swipe_returns_to_the_root_list(cx: &mut TestAppContext) {
    let _ = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();
    shell.update_in(cx, |shell, window, cx| {
        shell.open_settings(&OpenSettings, window, cx);
    });
    cx.run_until_parked();
    let account = cx
        .debug_bounds("settings-nav-account")
        .expect("Account row in the root list");
    cx.simulate_click(account.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-settings-back").is_some());

    edge_pan(cx, 10., &[30., 100., 100.], ScrollSource::Touch);
    settle_edge_swipe(cx);

    assert!(cx.debug_bounds("mobile-settings-root-header").is_some());
    assert!(cx.debug_bounds("mobile-settings-back").is_none());
}

/// A swipe goes where the header's Back does: from the changes to their thread, which shows
/// underneath, and only from there to the list.
#[gpui::test]
fn the_edge_swipe_from_changes_returns_to_the_thread(cx: &mut TestAppContext) {
    let (shell, cx) = pushed_thread(cx);
    shell.update_in(cx, |shell, window, cx| {
        window.focus(&shell.focus_handle, cx)
    });
    cx.run_until_parked();
    cx.dispatch_action(crate::ToggleDiff);
    cx.run_until_parked();
    assert!(cx.debug_bounds("diff-panel").is_some());

    touch_scroll(cx, TouchPhase::Started, 10., 30., ScrollSource::Touch);
    touch_scroll(cx, TouchPhase::Moved, 10., 200., ScrollSource::Touch);
    assert!(cx.debug_bounds("mobile-home").is_none());
    touch_scroll(cx, TouchPhase::Ended, 10., 0., ScrollSource::Touch);
    settle_edge_swipe(cx);
    assert!(cx.debug_bounds("diff-panel").is_none());
    assert!(cx.debug_bounds("mobile-thread-header").is_some());
    assert!(cx.debug_bounds("mobile-home").is_none());

    edge_pan(cx, 10., &[30., 100., 100.], ScrollSource::Touch);
    settle_edge_swipe(cx);
    assert!(cx.debug_bounds("mobile-home").is_some());
}

/// Under a page Back leaves for another than the root list, the swipe shows that page's bar.
#[gpui::test]
fn the_settings_edge_swipe_shows_the_page_it_returns_to(cx: &mut TestAppContext) {
    let _ = init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();
    shell.update_in(cx, |shell, window, cx| {
        shell.open_machine_registry(MachineId::Local, window, cx);
    });
    cx.run_until_parked();

    touch_scroll(cx, TouchPhase::Started, 10., 30., ScrollSource::Touch);
    touch_scroll(cx, TouchPhase::Moved, 10., 200., ScrollSource::Touch);
    assert!(cx.debug_bounds("mobile-settings-page-under").is_some());
    assert!(cx.debug_bounds("mobile-settings-root-header").is_none());
    touch_scroll(cx, TouchPhase::Ended, 10., 0., ScrollSource::Touch);
    settle_edge_swipe(cx);
    assert!(cx.debug_bounds("mobile-settings-back").is_some());
    assert!(cx.debug_bounds("mobile-settings-root-header").is_none());
}
