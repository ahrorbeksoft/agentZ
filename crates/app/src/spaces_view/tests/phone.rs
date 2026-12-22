//! Workspaces with the phone chrome: pane dots and swipe, and the New Workspace picker's
//! invisible anchor (`design/mobile-view`, topic 14 E).

use gpui::{Modifiers, ScrollEvent, ScrollSource, TestAppContext, TouchPhase, point, size};

use super::*;

fn phone_size(cx: &mut gpui::VisualTestContext) {
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();
}

fn pane_pan(cx: &mut gpui::VisualTestContext, total_x: f32) {
    let position = point(px(195.), px(500.));
    for (phase, delta) in [
        (TouchPhase::Started, total_x * 0.2),
        (TouchPhase::Moved, total_x * 0.8),
        (TouchPhase::Ended, 0.),
    ] {
        cx.simulate_event(ScrollEvent {
            position,
            delta: gpui::ScrollDelta::Pixels(point(px(delta), px(0.))),
            touch_phase: phase,
            source: ScrollSource::Touch,
            modifiers: Modifiers::none(),
        });
        cx.run_until_parked();
    }
}

#[gpui::test]
fn phone_chrome_shows_pane_dots_and_swipes_between_panes(cx: &mut TestAppContext) {
    let (view, _client, cx) = workspace_with(spaces(), cx);
    phone_size(cx);

    assert!(cx.debug_bounds("mobile-pane-dots").is_some());
    assert!(cx.debug_bounds("mobile-pane-switcher").is_none());
    let focused = view.read_with(cx, |view, cx| view.focused_pane(cx));
    assert_eq!(focused.map(|pane| pane.pane), Some(PaneId(3)));

    // A right swipe on the first pane has nowhere to go.
    pane_pan(cx, 100.);
    let focused = view.read_with(cx, |view, cx| view.focused_pane(cx));
    assert_eq!(focused.map(|pane| pane.pane), Some(PaneId(3)));

    // Left shows the next pane in the tab's order, right returns.
    pane_pan(cx, -100.);
    let focused = view.read_with(cx, |view, cx| view.focused_pane(cx));
    assert_eq!(focused.map(|pane| pane.pane), Some(PaneId(4)));
    pane_pan(cx, 100.);
    let focused = view.read_with(cx, |view, cx| view.focused_pane(cx));
    assert_eq!(focused.map(|pane| pane.pane), Some(PaneId(3)));
}

#[gpui::test]
fn narrow_desktop_keeps_the_pill_pane_switcher(cx: &mut TestAppContext) {
    let _desktop = crate::responsive::desktop_chrome_for_test();
    let (_view, _client, cx) = workspace_with(spaces(), cx);
    phone_size(cx);

    assert!(cx.debug_bounds("mobile-pane-switcher").is_some());
    assert!(cx.debug_bounds("mobile-pane-dots").is_none());
}

#[gpui::test]
fn new_workspace_opens_at_phone_width(cx: &mut TestAppContext) {
    let (view, _client, cx) = workspace_with(SpacesSnapshot::default(), cx);
    phone_size(cx);

    let new_workspace = cx
        .debug_bounds("no-workspace-New Workspace…")
        .expect("New Workspace is listed");
    cx.simulate_click(new_workspace.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.new_space_handle.is_deployed()));
}
