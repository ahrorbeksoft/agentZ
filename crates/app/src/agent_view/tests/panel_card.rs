//! Tests of the thread panel as t3code's card (`design/panels`, topics 1 A and 2 A): over the
//! conversation's top right, staying open, with the conversation's column clear of it; and
//! docked, its edge (topic 3 A). And of the terminal drawer's edge.

use super::*;

fn use_card(cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| settings.thread_panel = crate::app_settings::ThreadPanelStyle::Card,
                cx,
            )
        })
    });
    cx.run_until_parked();
}

/// The card sits 12 px in from the conversation's top right and stays open on a click in the
/// conversation, whose centered column keeps 32 px clear of it; too narrow even for that, it's
/// the popover from the header's button, as docked.
#[gpui::test]
fn the_card_stays_open_over_the_conversation(cx: &mut TestAppContext) {
    crate::responsive::stand_in_for_a_desktop_pane();
    let (view, cx) = open_in(snapshot(Some("Fix the login")), 2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx)
    });
    use_card(cx);
    cx.simulate_resize(gpui::size(px(1300.), px(700.)));
    cx.run_until_parked();

    // Its rows' marks are cut out of the card's color, which the docked panel doesn't have.
    let behind = view.read_with(cx, |view, cx| {
        let inspector = view.inspector.as_ref().expect("the thread's");
        inspector.read(cx).background(cx)
    });
    let colors = cx.update(|_, cx| cx.theme().colors().clone());
    assert_ne!(behind, colors.panel_background);
    assert_eq!(behind, colors.elevated_surface_background);

    let card = cx.debug_bounds("thread-inspector").expect("the card");
    let conversation = cx
        .debug_bounds("agent-conversation")
        .expect("the conversation");
    // Over the conversation, not beside it.
    assert!(conversation.right() > card.left());
    assert_eq!(card.right(), px(1300. - 12.));
    // The composer's column, centered in what's left, keeps 32 px clear of the card.
    let composer = cx.debug_bounds("composer").expect("the composer");
    assert!(
        composer.right() + px(32.) <= card.left() + px(1.),
        "{composer:?} {card:?}"
    );
    assert!(
        composer.right() + px(64.) > card.left(),
        "the column moved only as far as needed: {composer:?} {card:?}"
    );

    cx.simulate_click(
        gpui::point(conversation.left() + px(20.), conversation.top() + px(20.)),
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-inspector").is_some());

    // The header's button hides it and shows it again.
    let details = cx
        .debug_bounds("thread-header-details")
        .expect("the panel's button");
    cx.simulate_click(details.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-inspector").is_none());
    cx.simulate_click(details.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-inspector").is_some());

    // Too narrow for the card beside a 560 px conversation: the popover, as docked.
    cx.simulate_resize(gpui::size(px(800.), px(700.)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-inspector").is_none());
}

/// Docked, the panel's left edge drags its width, from its 240 px minimum up to what leaves the
/// conversation 560 px, and a double-click puts it back.
#[gpui::test]
fn the_docked_panels_edge_drags_and_double_clicks_back(cx: &mut TestAppContext) {
    crate::responsive::stand_in_for_a_desktop_pane();
    let (_view, cx) = open_in(snapshot(Some("Fix the login")), 2, false, cx);
    cx.simulate_resize(gpui::size(px(1300.), px(700.)));
    cx.run_until_parked();
    let panel_width = |cx: &mut VisualTestContext| {
        cx.debug_bounds("thread-inspector")
            .map(|bounds| px((f32::from(bounds.size.width) / 2.).round() * 2.))
    };
    assert_eq!(panel_width(cx), Some(px(280.)));
    let drag = |by: f32, cx: &mut VisualTestContext| {
        let edge = cx
            .debug_bounds("thread-panel-resize-edge")
            .expect("the panel's edge");
        let none = gpui::Modifiers::none();
        cx.simulate_mouse_down(edge.center(), gpui::MouseButton::Left, none);
        let picked_up = edge.center() + gpui::point(px(by.signum() * 2.), px(0.));
        cx.simulate_mouse_move(picked_up, gpui::MouseButton::Left, none);
        let dragged = edge.center() + gpui::point(px(by), px(0.));
        cx.simulate_mouse_move(dragged, gpui::MouseButton::Left, none);
        cx.simulate_mouse_move(dragged, gpui::MouseButton::Left, none);
        cx.simulate_mouse_up(dragged, gpui::MouseButton::Left, none);
        cx.run_until_parked();
    };
    drag(-80., cx);
    assert_eq!(panel_width(cx), Some(px(360.)));
    drag(400., cx);
    assert_eq!(panel_width(cx), Some(px(240.)));
    drag(-2000., cx);
    assert_eq!(panel_width(cx), Some(px(1300. - 560.)));

    let edge = cx
        .debug_bounds("thread-panel-resize-edge")
        .expect("the panel's edge");
    cx.simulate_event(gpui::MouseDownEvent {
        button: gpui::MouseButton::Left,
        position: edge.center(),
        modifiers: gpui::Modifiers::none(),
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_event(gpui::MouseUpEvent {
        button: gpui::MouseButton::Left,
        position: edge.center(),
        modifiers: gpui::Modifiers::none(),
        click_count: 2,
    });
    cx.run_until_parked();
    assert_eq!(panel_width(cx), Some(px(280.)));
}

/// A drawer dragged tall gives way as the window gets shorter, leaving the conversation and its
/// composer the room a drag leaves them, and is as tall as it was set once there's room again.
#[gpui::test]
fn a_tall_drawer_gives_way_in_a_shorter_window(cx: &mut TestAppContext) {
    crate::responsive::stand_in_for_a_desktop_pane();
    let (view, cx) = open_in(snapshot(None), 2, false, cx);
    cx.simulate_resize(gpui::size(px(1000.), px(1200.)));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.toggle_terminal_drawer(&ToggleTerminalDrawer, window, cx)
        })
    });
    cx.run_until_parked();
    let drawer = |cx: &mut VisualTestContext| {
        cx.debug_bounds("terminal-drawer")
            .expect("the drawer")
            .size
            .height
    };
    let drag = |to: gpui::Pixels, cx: &mut VisualTestContext| {
        let edge = cx
            .debug_bounds("drawer-resize-edge")
            .expect("the drawer's edge")
            .center();
        let none = gpui::Modifiers::none();
        let to = gpui::point(edge.x, to);
        cx.simulate_mouse_down(edge, gpui::MouseButton::Left, none);
        for _ in 0..3 {
            cx.simulate_mouse_move(to, gpui::MouseButton::Left, none);
        }
        cx.simulate_mouse_up(to, gpui::MouseButton::Left, none);
        cx.run_until_parked();
    };
    drag(px(300.), cx);
    assert_eq!(drawer(cx), px(900.));

    cx.simulate_resize(gpui::size(px(1000.), px(700.)));
    cx.run_until_parked();
    assert_eq!(drawer(cx), px(540.));
    // Dragged past the top there, it neither moves nor keeps the height it's held to.
    drag(px(20.), cx);
    assert_eq!(drawer(cx), px(540.));
    cx.simulate_resize(gpui::size(px(1000.), px(1200.)));
    cx.run_until_parked();
    assert_eq!(drawer(cx), px(900.));
}
