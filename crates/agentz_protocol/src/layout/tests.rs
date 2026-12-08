//! `TileLayout`'s tests, apart since they're longer than the layout itself.

use super::*;

fn pane(id: u64) -> PaneId {
    PaneId(id)
}

/// A layout with one pane, and an id source for new ones.
fn fresh() -> (TileLayout, PaneId, impl FnMut() -> PaneId) {
    let mut next = 100;
    let root = pane(next);
    let allocate = move || {
        next += 1;
        pane(next)
    };
    (TileLayout::new(root), root, allocate)
}

fn split_focused(layout: &mut TileLayout, direction: Direction, id: PaneId) -> PaneId {
    assert!(layout.split_focused(direction, id));
    id
}

fn sample_layout() -> TileLayout {
    TileLayout::from_saved(
        Node::Split {
            direction: Direction::Horizontal,
            ratio: 0.3,
            first: Box::new(Node::Pane(pane(1))),
            second: Box::new(Node::Split {
                direction: Direction::Vertical,
                ratio: 0.6,
                first: Box::new(Node::Pane(pane(2))),
                second: Box::new(Node::Split {
                    direction: Direction::Horizontal,
                    ratio: 0.4,
                    first: Box::new(Node::Pane(pane(3))),
                    second: Box::new(Node::Pane(pane(4))),
                }),
            }),
        },
        pane(2),
    )
}

fn pane_rects(layout: &TileLayout) -> Vec<(PaneId, Rect)> {
    layout
        .panes(Rect::new(0, 0, 100, 40))
        .into_iter()
        .map(|info| (info.id, info.rect))
        .collect()
}

fn pane_rect(layout: &TileLayout, pane_id: PaneId) -> Rect {
    pane_rects(layout)
        .into_iter()
        .find_map(|(id, rect)| (id == pane_id).then_some(rect))
        .expect("pane should exist")
}

fn split_snapshot(layout: &TileLayout) -> Vec<(Direction, f32)> {
    fn collect(node: &Node, out: &mut Vec<(Direction, f32)>) {
        if let Node::Split {
            direction,
            ratio,
            first,
            second,
        } = node
        {
            out.push((*direction, *ratio));
            collect(first, out);
            collect(second, out);
        }
    }

    let mut out = Vec::new();
    collect(layout.root(), &mut out);
    out
}

#[test]
fn split_paths_preserve_preorder_geometry_and_resize_targets() {
    let ids = [pane(1), pane(2), pane(3), pane(4)];
    let mut layout = TileLayout::from_saved(
        Node::Split {
            direction: Direction::Horizontal,
            ratio: 0.5,
            first: Box::new(split_node(ids[0], Direction::Vertical, ids[1], 0.5)),
            second: Box::new(split_node(ids[2], Direction::Vertical, ids[3], 0.25)),
        },
        ids[0],
    );
    let area = Rect::new(3, 7, 120, 80);
    let splits = layout.splits(area);
    assert_eq!(splits.len(), 3);
    for (split, (path, direction, pos, rect)) in splits.iter().zip([
        (vec![], Direction::Horizontal, 63, area),
        (
            vec![false],
            Direction::Vertical,
            47,
            Rect::new(3, 7, 60, 80),
        ),
        (
            vec![true],
            Direction::Vertical,
            27,
            Rect::new(63, 7, 60, 80),
        ),
    ]) {
        assert_eq!(
            (split.path.clone(), split.direction, split.pos, split.area),
            (path, direction, pos, rect)
        );
    }
    assert!(layout.set_ratio_at(&splits[2].path, 0.5));
    let resized = layout.splits(area);
    assert_eq!(resized[1].pos, splits[1].pos);
    assert_eq!(resized[2].pos, 47);
}

#[test]
fn rejected_splits_and_insertions_preserve_layout_and_focus_history() {
    let (mut layout, root, mut allocate) = fresh();
    let second = split_focused(&mut layout, Direction::Horizontal, allocate());
    let absent = allocate();
    let before = pane_rects(&layout);
    let splits = split_snapshot(&layout);
    assert!(!layout.split_pane(absent, Direction::Vertical, allocate(), 0.5));
    assert!(!layout.split_pane(root, Direction::Vertical, second, 0.5));
    for (target, moved) in [(absent, allocate()), (root, second), (root, root)] {
        assert!(!layout.insert_pane_near(target, moved, Direction::Vertical, 0.3, true));
    }
    assert_eq!(pane_rects(&layout), before);
    assert_eq!(split_snapshot(&layout), splits);
    assert_eq!(layout.focused(), second);
    assert_eq!(layout.prev_focus, Some(root));
    assert!(layout.close_focused());
    assert_eq!(layout.focused(), root);
}

#[test]
fn splitting_a_deep_leaf_preserves_other_branches_and_focus() {
    let (mut layout, root, mut allocate) = fresh();
    let right = allocate();
    assert!(layout.split_pane(root, Direction::Horizontal, right, 0.6));
    let bottom_left = allocate();
    assert!(layout.split_pane(root, Direction::Vertical, bottom_left, 0.4));
    let right_rect = pane_rect(&layout, right);
    let focus = layout.focused();
    let new = allocate();
    assert!(layout.split_pane(bottom_left, Direction::Horizontal, new, f32::NAN));
    assert_eq!(layout.pane_ids(), [root, bottom_left, new, right]);
    assert_eq!(pane_rect(&layout, right), right_rect);
    assert_eq!(layout.focused(), focus);
    assert_eq!(
        split_snapshot(&layout),
        [
            (Direction::Horizontal, 0.6),
            (Direction::Vertical, 0.4),
            (Direction::Horizontal, 0.5)
        ]
    );
}

#[test]
fn swap_panes_exchanges_leaf_ids_without_changing_cells() {
    let mut layout = sample_layout();
    let before_rects = pane_rects(&layout);
    let before_splits = split_snapshot(&layout);

    assert!(layout.swap_panes(pane(2), pane(4)));

    assert_eq!(layout.pane_count(), 4);
    assert_eq!(split_snapshot(&layout), before_splits);
    assert_eq!(layout.focused(), pane(2));

    let after_rects = pane_rects(&layout);
    assert_eq!(after_rects[0], before_rects[0]);
    assert_eq!(after_rects[1], (pane(4), before_rects[1].1));
    assert_eq!(after_rects[2], before_rects[2]);
    assert_eq!(after_rects[3], (pane(2), before_rects[3].1));
}

#[test]
fn swap_panes_is_noop_for_same_or_missing_pane() {
    let mut layout = sample_layout();
    let before_rects = pane_rects(&layout);
    let before_splits = split_snapshot(&layout);
    let before_focus = layout.focused();

    assert!(!layout.swap_panes(pane(2), pane(2)));
    assert!(!layout.swap_panes(pane(2), pane(99)));
    assert!(!layout.swap_panes(pane(99), pane(2)));

    assert_eq!(pane_rects(&layout), before_rects);
    assert_eq!(split_snapshot(&layout), before_splits);
    assert_eq!(layout.focused(), before_focus);
}

#[test]
fn move_pane_splits_the_target_on_the_edge_side() {
    // 1 | (2 / (3 | 4)): moving 4 above 1 leaves 3 where 3 | 4 was.
    let mut layout = sample_layout();
    assert!(layout.move_pane(pane(4), pane(1), NavDirection::Up));
    assert_eq!(layout.pane_ids(), [pane(4), pane(1), pane(2), pane(3)]);
    assert_eq!(
        split_snapshot(&layout),
        [
            (Direction::Horizontal, 0.3),
            (Direction::Vertical, 0.5),
            (Direction::Vertical, 0.6)
        ]
    );
    assert_eq!(pane_rect(&layout, pane(4)), Rect::new(0, 0, 30, 20));
    assert_eq!(pane_rect(&layout, pane(1)), Rect::new(0, 20, 30, 20));
    assert_eq!(pane_rect(&layout, pane(3)), Rect::new(30, 24, 70, 16));
    assert_eq!(layout.focused(), pane(2));

    // The right and bottom edges put it second.
    assert!(layout.move_pane(pane(4), pane(3), NavDirection::Right));
    assert_eq!(layout.pane_ids(), [pane(1), pane(2), pane(3), pane(4)]);
    assert_eq!(pane_rect(&layout, pane(4)), Rect::new(65, 24, 35, 16));
    assert!(layout.move_pane(pane(1), pane(2), NavDirection::Down));
    assert_eq!(layout.pane_ids(), [pane(2), pane(1), pane(3), pane(4)]);
    assert_eq!(pane_rect(&layout, pane(1)), Rect::new(0, 12, 100, 12));
}

#[test]
fn move_pane_is_noop_for_same_or_missing_pane() {
    let mut layout = sample_layout();
    let before_rects = pane_rects(&layout);
    let before_splits = split_snapshot(&layout);

    assert!(!layout.move_pane(pane(2), pane(2), NavDirection::Left));
    assert!(!layout.move_pane(pane(2), pane(99), NavDirection::Left));
    assert!(!layout.move_pane(pane(99), pane(2), NavDirection::Left));

    assert_eq!(pane_rects(&layout), before_rects);
    assert_eq!(split_snapshot(&layout), before_splits);
}

#[test]
fn insert_existing_pane_near_target_preserves_existing_ids_and_focuses_moved_pane() {
    let (mut layout, root, _) = fresh();
    let moved = pane(99);

    assert!(layout.insert_pane_near(root, moved, Direction::Horizontal, 0.25, true));

    assert_eq!(layout.pane_count(), 2);
    assert_eq!(layout.pane_ids(), vec![root, moved]);
    assert_eq!(layout.focused(), moved);
    assert_eq!(split_snapshot(&layout), vec![(Direction::Horizontal, 0.25)]);
    assert_eq!(pane_rect(&layout, root), Rect::new(0, 0, 25, 40));
    assert_eq!(pane_rect(&layout, moved), Rect::new(25, 0, 75, 40));
}

#[test]
fn split_focused_with_ratio_sets_new_split_ratio() {
    let (mut layout, root, mut allocate) = fresh();
    layout.focus_pane(root);

    assert!(layout.split_focused_with_ratio(Direction::Horizontal, allocate(), 0.333));

    let splits = split_snapshot(&layout);
    assert_eq!(splits.len(), 1);
    assert_eq!(splits[0].0, Direction::Horizontal);
    assert!((splits[0].1 - 0.333).abs() < f32::EPSILON);
}

#[test]
fn resize_pane_preserves_focus_and_reports_change() {
    let mut layout = sample_layout();
    let original_focus = layout.focused();

    assert!(layout.resize_pane(pane(1), NavDirection::Right, 0.05, Rect::new(0, 0, 100, 40)));

    assert_eq!(layout.focused(), original_focus);
    let split = split_snapshot(&layout)[0];
    assert_eq!(split.0, Direction::Horizontal);
    assert!((split.1 - 0.35).abs() < f32::EPSILON);
}

#[test]
fn resize_second_child_toward_split_decreases_ratio() {
    let (mut layout, root, mut allocate) = fresh();
    let right = split_focused(&mut layout, Direction::Horizontal, allocate());
    layout.focus_pane(root);

    assert!(layout.resize_pane(right, NavDirection::Left, 0.05, Rect::new(0, 0, 100, 40)));

    let split = split_snapshot(&layout)[0];
    assert_eq!(split.0, Direction::Horizontal);
    assert!((split.1 - 0.45).abs() < f32::EPSILON);
    assert_eq!(layout.focused(), root);
}

#[test]
fn resize_outer_edges_shrink_focused_pane() {
    let area = Rect::new(0, 0, 100, 40);
    for (direction, nav, resize_second, expected) in [
        (Direction::Horizontal, NavDirection::Left, false, 0.45),
        (Direction::Horizontal, NavDirection::Right, true, 0.55),
        (Direction::Vertical, NavDirection::Up, false, 0.45),
        (Direction::Vertical, NavDirection::Down, true, 0.55),
    ] {
        let (mut layout, first, mut allocate) = fresh();
        let second = split_focused(&mut layout, direction, allocate());
        let target = if resize_second { second } else { first };

        assert!(layout.resize_pane(target, nav, 0.05, area));
        let split = split_snapshot(&layout)[0];
        assert_eq!(split.0, direction);
        assert!((split.1 - expected).abs() < f32::EPSILON, "{nav:?}");
    }
}

#[test]
fn resize_outer_edge_falls_back_to_ancestor_splits() {
    for (outer, inner, nav) in [
        (
            Direction::Horizontal,
            Direction::Vertical,
            NavDirection::Left,
        ),
        (Direction::Vertical, Direction::Horizontal, NavDirection::Up),
    ] {
        let mut layout = TileLayout::from_saved(
            Node::Split {
                direction: outer,
                ratio: 0.6,
                first: Box::new(split_node(pane(1), inner, pane(2), 0.5)),
                second: Box::new(Node::Pane(pane(3))),
            },
            pane(1),
        );
        let before = pane_rect(&layout, pane(1));

        assert!(layout.resize_pane(pane(1), nav, 0.05, Rect::new(0, 0, 100, 40)));

        let after = pane_rect(&layout, pane(1));
        match outer {
            Direction::Horizontal => {
                assert_eq!(after.height, before.height);
                assert!(after.width < before.width);
            }
            Direction::Vertical => {
                assert_eq!(after.width, before.width);
                assert!(after.height < before.height);
            }
        }
        let splits = split_snapshot(&layout);
        assert_eq!(splits[0].0, outer);
        assert!((splits[0].1 - 0.55).abs() < f32::EPSILON);
        assert_eq!(splits[1], (inner, 0.5));
    }
}

#[test]
fn resize_uses_split_in_same_branch_when_borders_share_coordinate() {
    let mut layout = TileLayout::from_saved(
        Node::Split {
            direction: Direction::Vertical,
            ratio: 0.5,
            first: Box::new(split_node(pane(1), Direction::Horizontal, pane(2), 0.5)),
            second: Box::new(split_node(pane(3), Direction::Horizontal, pane(4), 0.5)),
        },
        pane(3),
    );

    assert!(layout.resize_pane(pane(3), NavDirection::Right, 0.05, Rect::new(0, 0, 100, 40)));

    let splits = split_snapshot(&layout);
    assert_eq!(splits[0], (Direction::Vertical, 0.5));
    assert_eq!(splits[1], (Direction::Horizontal, 0.5));
    assert_eq!(splits[2].0, Direction::Horizontal);
    assert!((splits[2].1 - 0.55).abs() < f32::EPSILON);
}

#[test]
fn find_in_direction_tiebreaks_by_larger_overlap_before_layout_order() {
    let info = |id, rect| PaneInfo {
        id: pane(id),
        rect,
        is_focused: id == 1,
    };
    let focused = info(1, Rect::new(10, 10, 10, 10));
    let panes = vec![
        focused.clone(),
        info(2, Rect::new(0, 10, 10, 2)),
        info(3, Rect::new(0, 10, 10, 8)),
    ];

    assert_eq!(
        find_in_direction(&focused, NavDirection::Left, &panes),
        Some(pane(3))
    );
}

#[test]
fn close_focused_returns_to_the_pane_focus_came_from() {
    let mut layout = sample_layout();
    layout.focus_pane(pane(4));

    assert!(layout.close_focused());

    assert_eq!(layout.focused(), pane(2));
}

#[test]
fn close_focused_returns_to_the_pane_that_opened_a_split() {
    let (mut layout, first, mut allocate) = fresh();
    let second = split_focused(&mut layout, Direction::Horizontal, allocate());
    let third = split_focused(&mut layout, Direction::Vertical, allocate());
    assert_eq!(layout.pane_ids().len(), 3);

    layout.focus_pane(first);
    let opened = split_focused(&mut layout, Direction::Horizontal, allocate());
    assert_eq!(layout.focused(), opened);

    assert!(layout.close_focused());

    assert_eq!(layout.focused(), first);
    assert!(layout.pane_ids().contains(&second));
    assert!(layout.pane_ids().contains(&third));
}

#[test]
fn closing_a_background_pane_keeps_the_focused_pane_history() {
    let mut layout = sample_layout();
    layout.focus_pane(pane(4));

    assert!(layout.close_pane(pane(1)));
    assert_eq!(layout.focused(), pane(4));

    assert!(layout.close_focused());
    assert_eq!(layout.focused(), pane(2));
}

#[test]
fn closing_the_remembered_pane_drops_the_focus_history() {
    let mut layout = sample_layout();
    layout.focus_pane(pane(4));

    assert!(layout.close_pane(pane(2)));

    assert!(layout.close_focused());
    assert_eq!(layout.focused(), pane(3));
}

#[test]
fn close_focused_uses_tree_order_without_focus_history() {
    let mut layout = sample_layout();

    assert!(layout.close_focused());

    assert_eq!(layout.focused(), pane(3));
}

#[test]
fn close_focused_does_not_reuse_history_after_it_is_consumed() {
    let mut layout = sample_layout();
    layout.focus_pane(pane(4));

    assert!(layout.close_focused());
    assert_eq!(layout.focused(), pane(2));

    assert!(layout.close_focused());
    assert_eq!(layout.focused(), pane(3));
}

#[test]
fn resize_does_not_disturb_the_close_focus_target() {
    let mut layout = sample_layout();
    layout.focus_pane(pane(4));
    layout.resize_pane(pane(1), NavDirection::Right, 0.05, Rect::new(0, 0, 100, 40));

    assert!(layout.close_focused());

    assert_eq!(layout.focused(), pane(2));
}

#[test]
fn split_pane_leaves_focus_and_history_untouched() {
    let mut layout = sample_layout();
    layout.focus_pane(pane(4));

    assert!(layout.split_pane(pane(1), Direction::Horizontal, pane(9), 0.5));

    assert!(layout.pane_ids().contains(&pane(9)));
    assert_eq!(layout.focused(), pane(4));
    assert!(layout.close_focused());
    assert_eq!(layout.focused(), pane(2));
}

#[test]
fn split_pane_missing_target_changes_nothing() {
    let mut layout = sample_layout();
    let ids = layout.pane_ids();

    assert!(!layout.split_pane(pane(99), Direction::Horizontal, pane(9), 0.5));

    assert_eq!(layout.pane_ids(), ids);
}

#[test]
fn insert_pane_near_unfocused_keeps_focus_and_history() {
    let mut layout = sample_layout();
    layout.focus_pane(pane(4));

    assert!(layout.insert_pane_near(pane(1), pane(9), Direction::Horizontal, 0.5, false));

    assert_eq!(layout.focused(), pane(4));
    assert!(layout.close_focused());
    assert_eq!(layout.focused(), pane(2));
}

#[test]
fn failed_split_rollback_preserves_focus_history() {
    let mut layout = sample_layout();
    layout.focus_pane(pane(4));

    assert!(layout.split_pane(layout.focused(), Direction::Horizontal, pane(9), 0.5));
    assert!(layout.close_pane(pane(9)));

    assert_eq!(layout.focused(), pane(4));
    assert!(layout.close_focused());
    assert_eq!(layout.focused(), pane(2));
}

#[test]
fn a_newer_tree_keeps_focus_and_its_history_where_they_still_exist() {
    let mut layout = sample_layout();
    layout.focus_pane(pane(4));

    let mut server = sample_layout();
    assert!(server.close_pane(pane(1)));
    layout.set_root(server.root().clone());
    assert_eq!(layout.focused(), pane(4));
    assert_eq!(layout.prev_focus, Some(pane(2)));

    // Another client closed the focused pane: focus goes back where it came from.
    assert!(server.close_pane(pane(4)));
    layout.set_root(server.root().clone());
    assert_eq!(layout.focused(), pane(2));
    assert_eq!(layout.prev_focus, None);

    assert!(server.close_pane(pane(2)));
    layout.set_root(server.root().clone());
    assert_eq!(layout.focused(), pane(3));
}

#[test]
fn trees_round_trip_through_json() {
    let layout = sample_layout();
    let json = serde_json::to_string(layout.root()).expect("encodes");
    let root: Node = serde_json::from_str(&json).expect("decodes");
    assert_eq!(&root, layout.root());
    assert_eq!(
        TileLayout::from_saved(root, pane(7)).focused(),
        pane(1),
        "a missing focus falls back to the first pane"
    );
}
