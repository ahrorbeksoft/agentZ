//! Where a held thread or pane can go (`design/small-and-wide`, topic 21 A), what letting go
//! there does, and Escape.

use crate::sidebar::SidebarLine;
use gpui::{Modifiers, Point, VisualTestContext, point};

use super::*;
use crate::spaces_view::places::PaneTarget;

/// Thread 5 at the left, an empty pane and a shell at the right, and a tab of thread 7.
fn state() -> SpacesSnapshot {
    let mut state = spaces_of([
        PaneContent::Thread(projects::ThreadId(5)),
        PaneContent::Empty,
        new_shell(),
    ]);
    let mut other = pane(12, None);
    other.content = PaneContent::Thread(projects::ThreadId(7));
    state.spaces[0].tabs.push(Tab {
        id: TabId(10),
        name: None,
        root: Node::Pane(PaneId(12)),
        panes: vec![other],
    });
    state
}

fn open(
    cx: &mut TestAppContext,
) -> (
    Entity<SpacesView>,
    Entity<ServerClient>,
    &mut VisualTestContext,
) {
    let (view, client, cx) = workspace_with(state(), cx);
    cx.simulate_resize(gpui::size(px(1600.), px(1000.)));
    add_threads(&client, cx);
    (view, client, cx)
}

/// What the topmost place at `at` does with a thread.
fn offer(
    view: &Entity<SpacesView>,
    thread: u64,
    at: Point<Pixels>,
    cx: &mut VisualTestContext,
) -> Option<(PaneTarget, &'static str)> {
    view.read_with(cx, |view, cx| {
        view.places_for_line(SidebarLine::Thread(thread_key(thread)), cx)
            .into_iter()
            .find(|offer| offer.bounds.contains(&at))
            .map(|offer| (offer.target, offer.does))
    })
}

#[gpui::test]
fn a_thread_can_go_in_a_pane_beside_it_or_in_a_tab(cx: &mut TestAppContext) {
    let (view, client, cx) = open(cx);
    let empty = bounds(cx, "pane-4");
    assert_eq!(
        offer(&view, 6, empty.center(), cx),
        Some((PaneTarget::Middle(PaneId(4)), "Open Here"))
    );
    let right = point(empty.right() - px(20.), empty.center().y);
    assert_eq!(
        offer(&view, 6, right, cx),
        Some((
            PaneTarget::Split(PaneId(4), NavDirection::Right),
            "Split Right"
        ))
    );
    let bottom = point(empty.center().x, empty.bottom() - px(20.));
    assert_eq!(
        offer(&view, 6, bottom, cx),
        Some((
            PaneTarget::Split(PaneId(4), NavDirection::Down),
            "Split Down"
        ))
    );
    let end_of_bar = point(
        bounds(cx, "new-workspace-tab").center().x,
        bounds(cx, "workspace-tab-local-2").center().y,
    );
    assert_eq!(
        offer(&view, 6, end_of_bar, cx),
        Some((PaneTarget::Bar(2), "New Tab"))
    );

    view.update_in(cx, |view, window, cx| {
        view.drop_line(
            SidebarLine::Thread(thread_key(6)),
            PaneTarget::Split(PaneId(4), NavDirection::Right),
            window,
            cx,
        );
        // One with a pane already moves with it.
        view.drop_line(
            SidebarLine::Thread(thread_key(7)),
            PaneTarget::Middle(PaneId(4)),
            window,
            cx,
        );
        view.drop_line(
            SidebarLine::Thread(thread_key(5)),
            PaneTarget::Middle(PaneId(4)),
            window,
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(
        sent_space_requests(&client, cx),
        [
            Request::Spaces(SpaceRequest::OpenPane {
                content: PaneContent::Thread(projects::ThreadId(6)),
                at: PanePlace::Beside {
                    target: PaneId(4),
                    edge: NavDirection::Right,
                },
            }),
            Request::Spaces(SpaceRequest::MovePane {
                pane: PaneId(12),
                to: PanePlace::InPlaceOf(PaneId(4)),
            }),
            // Both in one tab, they swap.
            Request::Spaces(SpaceRequest::SwapPanes(PaneId(3), PaneId(4))),
        ]
    );
}

/// Presses on a pane's header and carries it to `at`.
fn hold_header(header: &'static str, at: Point<Pixels>, cx: &mut VisualTestContext) {
    let start = bounds(cx, header).center();
    let none = Modifiers::none();
    cx.simulate_mouse_down(start, MouseButton::Left, none);
    cx.simulate_mouse_move(start + point(px(4.), px(0.)), MouseButton::Left, none);
    for _ in 0..2 {
        cx.simulate_mouse_move(at, MouseButton::Left, none);
    }
    cx.run_until_parked();
}

#[gpui::test]
fn a_pane_held_by_its_header_swaps_or_becomes_a_tab(cx: &mut TestAppContext) {
    let (_, client, cx) = open(cx);
    let empty = bounds(cx, "pane-4").center();
    hold_header("pane-title-5", empty, cx);
    assert!(cx.debug_bounds("held-thread-does-Swap").is_some());
    assert!(cx.debug_bounds("pane-target").is_some());
    cx.simulate_mouse_up(empty, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("held-thread-label").is_none());

    let bar = bounds(cx, "new-workspace-tab").center();
    hold_header("pane-title-5", bar, cx);
    assert!(cx.debug_bounds("held-thread-does-New Tab").is_some());
    cx.simulate_mouse_up(bar, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        sent_space_requests(&client, cx),
        [
            Request::Spaces(SpaceRequest::SwapPanes(PaneId(5), PaneId(4))),
            Request::Spaces(SpaceRequest::MovePane {
                pane: PaneId(5),
                to: PanePlace::Tab {
                    space: SpaceId(1),
                    index: Some(2),
                },
            }),
        ]
    );
}

#[gpui::test]
fn a_canceled_drag_moves_nothing(cx: &mut TestAppContext) {
    let (view, client, cx) = open(cx);
    let empty = bounds(cx, "pane-4").center();
    hold_header("pane-title-5", empty, cx);
    // As the shell does on Escape.
    view.update_in(cx, |view, window, cx| {
        view.cancel_drag(cx);
        cx.stop_active_drag(window);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("held-thread-label").is_none());
    assert!(cx.debug_bounds("pane-target").is_none());
    cx.simulate_mouse_up(empty, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert!(sent_space_requests(&client, cx).is_empty());
}
