//! Dragging a pane to another place in its tab.

use super::*;
use crate::spaces_view::pane_drag::{
    CARRIED_PANE_SIZE, PANE_DROP_PREVIEW_DELAY, PaneDrop, find_pane_drop, pane_drop_edge,
    tree_after_drop,
};

#[test]
fn a_pane_drop_is_by_the_ninth_of_the_pane_the_pointer_is_in() {
    let bounds = Bounds::new(gpui::point(px(10.), px(10.)), gpui::size(px(90.), px(60.)));
    let at = |x: f32, y: f32| pane_drop_edge(bounds, gpui::point(px(x), px(y)));
    // The whole top row is above, corners too, and the whole bottom row below.
    for x in [12., 55., 98.] {
        assert_eq!(at(x, 12.), Some(NavDirection::Up));
        assert_eq!(at(x, 29.), Some(NavDirection::Up));
        assert_eq!(at(x, 51.), Some(NavDirection::Down));
        assert_eq!(at(x, 68.), Some(NavDirection::Down));
    }
    // The middle row's sides are beside it, and its middle swaps.
    assert_eq!(at(12., 40.), Some(NavDirection::Left));
    assert_eq!(at(39., 31.), Some(NavDirection::Left));
    assert_eq!(at(41., 40.), None);
    assert_eq!(at(55., 49.), None);
    assert_eq!(at(71., 40.), Some(NavDirection::Right));
    assert_eq!(at(98., 40.), Some(NavDirection::Right));
}

/// The tree of the design board's drag: Claude Code (1) on the left, and on the right a
/// shell (2) over npm run dev (3).
fn board_tree() -> Node {
    Node::Split {
        direction: Direction::Horizontal,
        ratio: 0.56,
        first: Box::new(Node::Pane(PaneId(1))),
        second: Box::new(Node::Split {
            direction: Direction::Vertical,
            ratio: 0.5,
            first: Box::new(Node::Pane(PaneId(2))),
            second: Box::new(Node::Pane(PaneId(3))),
        }),
    }
}

#[test]
fn a_dragged_pane_goes_where_the_tab_shows_it_in_one_move() {
    let root = board_tree();
    let dev = PaneId(3);
    let claude = PaneId(1);
    let at = |edge| PaneDrop {
        target: claude,
        edge,
    };
    // From where it is, any place is one move.
    let right = Some(at(Some(NavDirection::Right)));
    assert_eq!(
        find_pane_drop(&root, &root, dev, at(Some(NavDirection::Right))),
        Some(right)
    );

    // Beside Claude Code, swapping with it puts it on Claude Code's other side.
    let beside = tree_after_drop(&root, dev, right).expect("the pane moves");
    assert_eq!(
        find_pane_drop(&root, &beside, dev, at(None)),
        Some(Some(at(Some(NavDirection::Left))))
    );

    // Swapped, swapping back is where it was.
    let swapped = tree_after_drop(&root, dev, Some(at(None))).expect("the panes swap");
    assert_eq!(find_pane_drop(&root, &swapped, dev, at(None)), Some(None));
    // Beside Claude Code in its old place takes more than one move.
    assert_eq!(
        find_pane_drop(&root, &swapped, dev, at(Some(NavDirection::Left))),
        None
    );
}

#[gpui::test]
fn a_dragged_pane_shows_where_it_would_go_and_stays_where_it_is_let_go(cx: &mut TestAppContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), spaces(), cx);
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (view, cx) = cx.add_window_view(|window, cx| SpacesView::new(window, cx));
    view.update_in(cx, |view, window, cx| view.set_visible(true, window, cx));
    cx.run_until_parked();
    let sent = |cx: &mut gpui::VisualTestContext| -> Vec<Request> {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .into_iter()
                .filter(|request| matches!(request, Request::Spaces(_)))
                .collect()
        })
    };
    let bounds = |cx: &mut gpui::VisualTestContext, name: &'static str| {
        cx.debug_bounds(name)
            .unwrap_or_else(|| panic!("{name} is drawn"))
    };
    let sizes_held =
        |cx: &mut gpui::VisualTestContext| cx.update(|_, cx| terminal_entity::sizes_held(cx));
    let none = gpui::Modifiers::none();
    let header = bounds(cx, "pane-header-4");
    let left = bounds(cx, "pane-3");
    let top = bounds(cx, "pane-4");
    let bottom = bounds(cx, "pane-5");
    let start_drag = |cx: &mut gpui::VisualTestContext| {
        cx.simulate_mouse_down(header.center(), MouseButton::Left, none);
        cx.simulate_mouse_move(
            header.center() + gpui::point(px(20.), px(0.)),
            MouseButton::Left,
            none,
        );
    };
    let wait_at_rest = |cx: &mut gpui::VisualTestContext| {
        cx.executor().advance_clock(PANE_DROP_PREVIEW_DELAY);
        cx.run_until_parked();
    };

    // In the left pane's middle-left ninth, nothing moves while the pointer does.
    start_drag(cx);
    assert!(sizes_held(cx));
    let edge = gpui::point(left.left() + px(5.), left.center().y);
    cx.simulate_mouse_move(edge, MouseButton::Left, none);
    assert_eq!(bounds(cx, "pane-4"), top);
    cx.executor().advance_clock(PANE_DROP_PREVIEW_DELAY / 2);
    let edge = edge + gpui::point(px(0.), px(4.));
    cx.simulate_mouse_move(edge, MouseButton::Left, none);
    cx.executor().advance_clock(PANE_DROP_PREVIEW_DELAY / 2);
    cx.run_until_parked();
    assert_eq!(bounds(cx, "pane-4"), top);
    // While the button is held, the platform repeats the last move, and a hand strays a
    // little: neither starts the wait over. Once the pointer has rested long enough, the
    // top pane is shown beside the left one, and the bottom pane takes the right side.
    cx.simulate_mouse_move(edge, MouseButton::Left, none);
    cx.simulate_mouse_move(edge + gpui::point(px(1.), px(-1.)), MouseButton::Left, none);
    cx.simulate_mouse_move(edge, MouseButton::Left, none);
    cx.executor().advance_clock(PANE_DROP_PREVIEW_DELAY / 2);
    cx.run_until_parked();
    let moved = bounds(cx, "pane-4");
    assert!(f32::from(moved.left() - left.left()).abs() <= 1.);
    assert_close(moved.size.width / left.size.width, 0.5);
    assert_eq!(moved.top(), left.top());
    assert_eq!(moved.bottom(), left.bottom());
    let rest = bounds(cx, "pane-5");
    assert_eq!(rest.top(), top.top());
    assert_eq!(rest.bottom(), bottom.bottom());
    // Its stand-in is carried with the pointer in its middle.
    let carried = bounds(cx, "carried-pane");
    assert_eq!(carried.size, CARRIED_PANE_SIZE);
    assert!(f32::from((carried.center().x - edge.x).abs()) <= 1.);
    assert!(f32::from((carried.center().y - edge.y).abs()) <= 1.);
    // Over its new place, nothing changes.
    cx.simulate_mouse_move(moved.center(), MouseButton::Left, none);
    wait_at_rest(cx);
    assert_eq!(bounds(cx, "pane-4"), moved);
    // Letting go moves it there, and it stays there while the server moves it.
    cx.simulate_mouse_up(moved.center(), MouseButton::Left, none);
    cx.run_until_parked();
    let move_pane = Request::Spaces(SpaceRequest::MovePane {
        pane: PaneId(4),
        target: PaneId(3),
        edge: NavDirection::Left,
    });
    assert_eq!(sent(cx), std::slice::from_ref(&move_pane));
    assert!(cx.debug_bounds("carried-pane").is_none());
    assert!(!sizes_held(cx));
    assert_eq!(bounds(cx, "pane-4"), moved);
    // This server never does, so in a while the tab shows its own tree again.
    cx.executor().advance_clock(DROPPED_TIMEOUT);
    cx.run_until_parked();
    assert_eq!(bounds(cx, "pane-4"), top);

    // Resting in the middle of the bottom pane, the two swap.
    start_drag(cx);
    cx.simulate_mouse_move(bottom.center(), MouseButton::Left, none);
    wait_at_rest(cx);
    assert_eq!(bounds(cx, "pane-4"), bottom);
    assert_eq!(bounds(cx, "pane-5"), top);
    // Over the bottom pane in its old place, they swap back.
    cx.simulate_mouse_move(top.center(), MouseButton::Left, none);
    assert_eq!(bounds(cx, "pane-4"), bottom);
    wait_at_rest(cx);
    assert_eq!(bounds(cx, "pane-4"), top);
    assert_eq!(bounds(cx, "pane-5"), bottom);
    // With the pointer out of the tab, it's back where it was at once.
    cx.simulate_mouse_move(bottom.center(), MouseButton::Left, none);
    wait_at_rest(cx);
    assert_eq!(bounds(cx, "pane-4"), bottom);
    let above = gpui::point(top.center().x, top.top() - px(10.));
    cx.simulate_mouse_move(above, MouseButton::Left, none);
    assert_eq!(bounds(cx, "pane-4"), top);
    // Letting go there leaves it.
    cx.simulate_mouse_up(above, MouseButton::Left, none);
    cx.run_until_parked();
    assert_eq!(sent(cx), std::slice::from_ref(&move_pane));
    assert_eq!(bounds(cx, "pane-4"), top);

    // Letting go in the middle of the bottom pane swaps the two, though the tab doesn't
    // show it yet.
    start_drag(cx);
    cx.simulate_mouse_move(bottom.center(), MouseButton::Left, none);
    assert_eq!(bounds(cx, "pane-4"), top);
    cx.simulate_mouse_up(bottom.center(), MouseButton::Left, none);
    cx.run_until_parked();
    let swap = Request::Spaces(SpaceRequest::SwapPanes(PaneId(4), PaneId(5)));
    assert_eq!(sent(cx), [move_pane, swap]);
}
