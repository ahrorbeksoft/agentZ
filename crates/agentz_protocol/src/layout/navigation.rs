//! Finding what lies in a direction from a pane: the pane focus moves to, and the split that
//! keyboard resizing moves. Plain geometry over the laid-out panes and splits, apart from the
//! tree.

use std::cmp::Reverse;

use super::{Direction, NavDirection, PaneId, PaneInfo, Rect, SplitBorder};

/// The nearest pane in `direction` from `focused`.
pub fn find_in_direction(
    focused: &PaneInfo,
    direction: NavDirection,
    panes: &[PaneInfo],
) -> Option<PaneId> {
    let focused_rect = focused.rect;

    panes
        .iter()
        .enumerate()
        .filter(|(_, pane)| pane.id != focused.id)
        .filter(|(_, pane)| {
            let rect = pane.rect;
            let fr = focused_rect;
            match direction {
                NavDirection::Left => {
                    rect.x + rect.width <= fr.x
                        && ranges_overlap(rect.y, rect.height, fr.y, fr.height)
                }
                NavDirection::Right => {
                    rect.x >= fr.x + fr.width
                        && ranges_overlap(rect.y, rect.height, fr.y, fr.height)
                }
                NavDirection::Up => {
                    rect.y + rect.height <= fr.y
                        && ranges_overlap(rect.x, rect.width, fr.x, fr.width)
                }
                NavDirection::Down => {
                    rect.y >= fr.y + fr.height && ranges_overlap(rect.x, rect.width, fr.x, fr.width)
                }
            }
        })
        .min_by_key(|(index, pane)| {
            let rect = pane.rect;
            let fr = focused_rect;
            let edge_distance = match direction {
                NavDirection::Left => fr.x.saturating_sub(rect.x + rect.width),
                NavDirection::Right => rect.x.saturating_sub(fr.x + fr.width),
                NavDirection::Up => fr.y.saturating_sub(rect.y + rect.height),
                NavDirection::Down => rect.y.saturating_sub(fr.y + fr.height),
            };
            let (overlap, center_distance) = match direction {
                NavDirection::Left | NavDirection::Right => (
                    range_overlap_amount(rect.y, rect.height, fr.y, fr.height),
                    range_center_distance(rect.y, rect.height, fr.y, fr.height),
                ),
                NavDirection::Up | NavDirection::Down => (
                    range_overlap_amount(rect.x, rect.width, fr.x, fr.width),
                    range_center_distance(rect.x, rect.width, fr.x, fr.width),
                ),
            };
            (edge_distance, Reverse(overlap), center_distance, *index)
        })
        .map(|(_, pane)| pane.id)
}

fn ranges_overlap(a_start: u16, a_len: u16, b_start: u16, b_len: u16) -> bool {
    a_start < b_start + b_len && a_start + a_len > b_start
}

fn split_on_requested_edge(split: &SplitBorder, focused: Rect, nav: NavDirection) -> bool {
    split_edge_distance(split, focused, nav) <= 1
}

fn split_area_overlaps_focused_pane(split: &SplitBorder, focused: Rect, nav: NavDirection) -> bool {
    match nav {
        NavDirection::Left | NavDirection::Right => {
            ranges_overlap(split.area.y, split.area.height, focused.y, focused.height)
        }
        NavDirection::Up | NavDirection::Down => {
            ranges_overlap(split.area.x, split.area.width, focused.x, focused.width)
        }
    }
}

pub(super) fn nearest_resize_split(
    splits: &[SplitBorder],
    target_direction: Direction,
    focused: Rect,
    nav: NavDirection,
) -> Option<&SplitBorder> {
    splits
        .iter()
        .filter(|split| split.direction == target_direction)
        .filter(|split| split_area_overlaps_focused_pane(split, focused, nav))
        .filter(|split| split_on_requested_edge(split, focused, nav))
        .min_by_key(|split| split_edge_distance(split, focused, nav))
}

pub(super) fn opposite(nav: NavDirection) -> NavDirection {
    match nav {
        NavDirection::Left => NavDirection::Right,
        NavDirection::Right => NavDirection::Left,
        NavDirection::Up => NavDirection::Down,
        NavDirection::Down => NavDirection::Up,
    }
}

fn split_edge_distance(split: &SplitBorder, focused: Rect, nav: NavDirection) -> u32 {
    let pos = i32::from(split.pos);
    match nav {
        NavDirection::Left => (pos - i32::from(focused.x)).unsigned_abs(),
        NavDirection::Right => (pos - i32::from(focused.x + focused.width)).unsigned_abs(),
        NavDirection::Up => (pos - i32::from(focused.y)).unsigned_abs(),
        NavDirection::Down => (pos - i32::from(focused.y + focused.height)).unsigned_abs(),
    }
}

fn range_overlap_amount(a_start: u16, a_len: u16, b_start: u16, b_len: u16) -> u16 {
    let a_end = a_start.saturating_add(a_len);
    let b_end = b_start.saturating_add(b_len);
    a_end.min(b_end).saturating_sub(a_start.max(b_start))
}

fn range_center_distance(a_start: u16, a_len: u16, b_start: u16, b_len: u16) -> u16 {
    let a_center = a_start.saturating_mul(2).saturating_add(a_len);
    let b_center = b_start.saturating_mul(2).saturating_add(b_len);
    a_center.abs_diff(b_center)
}
