//! Dragging workspace rows up and down the sidebar.

use agentz_protocol::spaces::SpaceGit;

use super::*;
use crate::spaces_view::space_drag::move_block;

#[gpui::test]
fn a_dragged_workspace_row_slides_up_and_down_the_list_and_stays_where_it_is_let_go(
    cx: &mut TestAppContext,
) {
    let mut state = spaces();
    state.spaces.push(named_space(7, "second"));
    state.spaces.push(named_space(11, "third"));
    let (_, client, cx) = sidebar_with(state, cx);
    let none = gpui::Modifiers::none();
    let first = bounds(cx, "workspace-local-1");
    let second = bounds(cx, "workspace-local-7");
    let third = bounds(cx, "workspace-local-11");
    let step = second.top() - first.top();
    assert_eq!(third.top() - second.top(), step);

    // The first row goes down until its top passes the middle of the second's place, the
    // pointer far off to the side.
    let down = first.origin + gpui::point(px(30.), px(10.));
    cx.simulate_mouse_down(down, MouseButton::Left, none);
    let start = down + gpui::point(px(0.), px(4.));
    cx.simulate_mouse_move(start, MouseButton::Left, none);
    let pointer = start + gpui::point(px(300.), step / 2. + px(2.));
    cx.simulate_mouse_move(pointer, MouseButton::Left, none);
    cx.simulate_mouse_move(pointer, MouseButton::Left, none);
    let raised = bounds(cx, "raised-rows");
    let place = bounds(cx, "dragged-row-place");
    assert!(f32::from(raised.top() - (first.top() + step / 2. + px(2.))).abs() <= 1.);
    // It stays in the list, as wide as its place there, which is where the second was.
    assert_eq!(
        (raised.left(), raised.size.width),
        (place.left(), place.size.width)
    );
    assert_eq!(place.top(), second.top());
    // Held far below, it stops at the last place.
    cx.simulate_mouse_move(
        pointer + gpui::point(px(0.), px(500.)),
        MouseButton::Left,
        none,
    );
    assert!(f32::from(bounds(cx, "raised-rows").top() - third.top()).abs() <= 1.);
    assert_eq!(bounds(cx, "dragged-row-place").top(), third.top());
    cx.simulate_mouse_move(pointer, MouseButton::Left, none);
    assert_eq!(bounds(cx, "dragged-row-place").top(), second.top());

    cx.simulate_mouse_up(pointer, MouseButton::Left, none);
    cx.run_until_parked();
    assert!(cx.debug_bounds("raised-rows").is_none());
    assert_eq!(
        sent_space_requests(&client, cx),
        [Request::Spaces(SpaceRequest::MoveSpace {
            space: SpaceId(1),
            index: 1,
        })]
    );
    // It stays there while the server moves it.
    assert_eq!(bounds(cx, "workspace-local-1").top(), second.top());
}

#[gpui::test]
fn a_group_parent_takes_its_worktrees_along_and_they_stay_under_it(cx: &mut TestAppContext) {
    let git = |checkout: &str| SpaceGit {
        branch: Some("main".to_string()),
        checkout: Some(PathBuf::from(checkout)),
        main_checkout: Some(PathBuf::from("/repo")),
        ..SpaceGit::default()
    };
    let mut state = spaces();
    state.spaces[0].git = Some(git("/repo"));
    state.spaces.push(Space {
        git: Some(git("/repo-feature")),
        ..named_space(7, "feature")
    });
    state.spaces.push(named_space(11, "other"));
    let (_, client, cx) = sidebar_with(state, cx);
    let none = gpui::Modifiers::none();
    let parent = bounds(cx, "workspace-local-1");
    let worktree = bounds(cx, "workspace-local-7");
    let other = bounds(cx, "workspace-local-11");
    assert!(
        worktree.left() > parent.left(),
        "the worktree sits under its parent"
    );

    // The worktree doesn't drag.
    let down = worktree.origin + gpui::point(px(30.), px(10.));
    cx.simulate_mouse_down(down, MouseButton::Left, none);
    cx.simulate_mouse_move(down + gpui::point(px(0.), px(8.)), MouseButton::Left, none);
    cx.simulate_mouse_move(other.center(), MouseButton::Left, none);
    assert!(cx.debug_bounds("raised-rows").is_none());
    cx.simulate_mouse_up(
        other.center() + gpui::point(px(400.), px(0.)),
        MouseButton::Left,
        none,
    );
    cx.run_until_parked();

    // The parent takes it below the other row.
    let step = other.top() - worktree.top();
    let down = parent.origin + gpui::point(px(30.), px(10.));
    cx.simulate_mouse_down(down, MouseButton::Left, none);
    let start = down + gpui::point(px(0.), px(4.));
    cx.simulate_mouse_move(start, MouseButton::Left, none);
    let pointer = start + gpui::point(px(0.), step / 2. + px(2.));
    cx.simulate_mouse_move(pointer, MouseButton::Left, none);
    cx.simulate_mouse_move(pointer, MouseButton::Left, none);
    let raised = bounds(cx, "raised-rows");
    assert!(f32::from(raised.size.height - (worktree.bottom() - parent.top())).abs() <= 1.);
    cx.simulate_mouse_up(pointer, MouseButton::Left, none);
    cx.run_until_parked();
    assert_eq!(
        sent_space_requests(&client, cx),
        [
            Request::Spaces(SpaceRequest::MoveSpace {
                space: SpaceId(1),
                index: 2,
            }),
            Request::Spaces(SpaceRequest::MoveSpace {
                space: SpaceId(7),
                index: 2,
            }),
        ]
    );
    assert_eq!(bounds(cx, "workspace-local-11").top(), parent.top());
    assert_eq!(
        bounds(cx, "workspace-local-7").top() - bounds(cx, "workspace-local-1").top(),
        worktree.top() - parent.top()
    );
}

#[gpui::test]
fn a_row_held_at_the_end_of_a_full_list_scrolls_it(cx: &mut TestAppContext) {
    let mut state = spaces();
    for id in 10..60 {
        state.spaces.push(named_space(id, &format!("space {id}")));
    }
    let (view, client, cx) = sidebar_with(state, cx);
    let none = gpui::Modifiers::none();
    let first = cx
        .debug_bounds("workspace-local-1")
        .expect("the first row is drawn");
    let (list, visible) = view.read_with(cx, |view, _| {
        let list = view.sidebar_scroll.bounds();
        let visible = (0..view.sidebar_scroll.children_count())
            .filter(|index| {
                view.sidebar_scroll
                    .bounds_for_item(*index)
                    .is_some_and(|row| row.bottom() <= list.bottom())
            })
            .count();
        (list, visible)
    });
    assert!(
        visible < 51,
        "the rows overflow the list, which shows {visible}"
    );

    cx.simulate_mouse_down(first.center(), MouseButton::Left, none);
    let start = first.center() + gpui::point(px(0.), px(4.));
    cx.simulate_mouse_move(start, MouseButton::Left, none);
    let held = gpui::point(first.center().x, list.bottom() + px(40.));
    cx.simulate_mouse_move(held, MouseButton::Left, none);
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.sidebar_scroll.offset().y) < px(0.));
    // The raised row stays at the bottom while the rows pass under it.
    let raised = cx.debug_bounds("raised-rows").expect("the row is raised");
    // Short of it by the gap after a row.
    let short = list.bottom() - raised.bottom();
    assert!(short >= px(0.) && short <= px(4.), "{short:?} short");

    cx.simulate_mouse_up(held, MouseButton::Left, none);
    cx.run_until_parked();
    let sent = sent_space_requests(&client, cx);
    let [Request::Spaces(SpaceRequest::MoveSpace { space, index })] = sent.as_slice() else {
        panic!("one workspace moves: {sent:?}");
    };
    assert_eq!(*space, SpaceId(1));
    assert!(
        *index >= visible,
        "moved to {index} of the {visible} shown at first"
    );
}

#[test]
fn a_moved_block_goes_before_the_rows_after_it_as_the_server_moves_it() {
    let ids = |ids: &[u64]| ids.iter().copied().map(SpaceId).collect::<Vec<_>>();
    // A group whose worktree comes after another row goes before the last one.
    let mut spaces = ids(&[1, 2, 3, 4]);
    let moves = move_block(&mut spaces, &ids(&[1, 3]), Some(SpaceId(4)));
    assert_eq!(spaces, ids(&[2, 1, 3, 4]));
    let mut server = ids(&[1, 2, 3, 4]);
    for request in moves {
        let SpaceRequest::MoveSpace { space, index } = request else {
            panic!("only workspaces move: {request:?}");
        };
        let from = server
            .iter()
            .position(|id| *id == space)
            .expect("it's there");
        let space = server.remove(from);
        server.insert(index.min(server.len()), space);
    }
    assert_eq!(server, spaces);
    // Already in place, nothing moves.
    assert!(move_block(&mut spaces, &ids(&[2]), Some(SpaceId(1))).is_empty());
}
