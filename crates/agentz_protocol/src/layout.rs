//! A tab's tree of split panes, ported from herdr's `layout.rs` (`TileLayout`).
//!
//! The tree is shared state: the server keeps it, and clients render it. Focus, and the focus
//! history closing a pane uses, belong to each client. Pane ids come from the caller rather
//! than a global counter, since the server hands them out per workspace and saves them.
//! Geometry works in whole units (pixels in the app), as herdr's works in cells.

mod navigation;
#[cfg(test)]
mod tests;
mod tree;

use serde::{Deserialize, Serialize};

pub use navigation::find_in_direction;
use navigation::{nearest_resize_split, opposite};
pub use tree::valid_split_ratio;
use tree::{
    collect_ids, collect_panes, collect_splits, count_panes, find_pane_mut, get_ratio_at,
    remove_pane, set_ratio_at, split_node, split_ratios, swap_pane_ids,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PaneId(pub u64);

/// How a split divides its area: `Horizontal` puts its children side by side (split right),
/// `Vertical` stacks them (split down).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Direction {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

impl Rect {
    pub const fn new(x: u16, y: u16, width: u16, height: u16) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// A pane's position and focus after layout.
#[derive(Debug, Clone, PartialEq)]
pub struct PaneInfo {
    pub id: PaneId,
    pub rect: Rect,
    pub is_focused: bool,
}

/// A split's divider, for resizing with the mouse.
#[derive(Debug, Clone, PartialEq)]
pub struct SplitBorder {
    /// Where the divider is: x for a horizontal split, y for a vertical one.
    pub pos: u16,
    pub direction: Direction,
    /// The first child's share.
    pub ratio: f32,
    /// The split's whole area.
    pub area: Rect,
    /// From the root to this split (false = first child, true = second).
    pub path: Vec<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NavDirection {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Node {
    Pane(PaneId),
    Split {
        direction: Direction,
        ratio: f32,
        first: Box<Node>,
        second: Box<Node>,
    },
}

impl Node {
    /// The top-left pane.
    pub fn first_pane(&self) -> PaneId {
        match self {
            Node::Pane(id) => *id,
            Node::Split { first, .. } => first.first_pane(),
        }
    }

    /// Every pane, from the top left.
    pub fn pane_ids(&self) -> Vec<PaneId> {
        let mut ids = Vec::new();
        collect_ids(self, &mut ids);
        ids
    }

    /// Names every pane anew, keeping the splits.
    pub fn rename_panes(&mut self, name: &impl Fn(PaneId) -> PaneId) {
        match self {
            Node::Pane(id) => *id = name(*id),
            Node::Split { first, second, .. } => {
                first.rename_panes(name);
                second.rename_panes(name);
            }
        }
    }
}

/// A tree of splits and the focused pane.
#[derive(Debug, Clone, PartialEq)]
pub struct TileLayout {
    root: Node,
    focus: PaneId,
    /// The pane focused before `focus`, which `close_focused` returns to. Only a real focus
    /// move writes it; tree edits go through the primitives that take a target (`split_pane`,
    /// `close_pane`, unfocused `insert_pane_near`), so they never disturb it.
    prev_focus: Option<PaneId>,
}

impl TileLayout {
    /// A layout with one pane.
    pub fn new(root_id: PaneId) -> Self {
        Self {
            root: Node::Pane(root_id),
            focus: root_id,
            prev_focus: None,
        }
    }

    /// A layout for a saved tree, focused on `focus` when it's there and on the first pane
    /// otherwise.
    pub fn from_saved(root: Node, focus: PaneId) -> Self {
        let mut ids = Vec::new();
        collect_ids(&root, &mut ids);
        let focus = if ids.contains(&focus) {
            focus
        } else {
            ids.first().copied().unwrap_or(focus)
        };
        Self {
            root,
            focus,
            prev_focus: None,
        }
    }

    /// Takes a newer tree, as the server sends it, keeping focus and its history where the
    /// panes still exist.
    pub fn set_root(&mut self, root: Node) {
        let mut ids = Vec::new();
        collect_ids(&root, &mut ids);
        if self.prev_focus.is_some_and(|prev| !ids.contains(&prev)) {
            self.prev_focus = None;
        }
        if !ids.contains(&self.focus) {
            let old_ids = self.pane_ids();
            let next = old_ids
                .iter()
                .position(|id| *id == self.focus)
                .and_then(|position| {
                    old_ids[position + 1..]
                        .iter()
                        .chain(old_ids[..position].iter().rev())
                        .find(|id| ids.contains(id))
                        .copied()
                });
            self.focus = match self.prev_focus.take() {
                Some(prev) => prev,
                None => next.or_else(|| ids.first().copied()).unwrap_or(self.focus),
            };
        }
        self.root = root;
    }

    /// Moves focus, remembering the pane being left.
    fn set_focus(&mut self, id: PaneId) {
        if id != self.focus {
            self.prev_focus = Some(self.focus);
            self.focus = id;
        }
    }

    pub fn focused(&self) -> PaneId {
        self.focus
    }

    pub fn pane_count(&self) -> usize {
        count_panes(&self.root)
    }

    /// Every pane's rect in `area`.
    pub fn panes(&self, area: Rect) -> Vec<PaneInfo> {
        let mut result = Vec::new();
        collect_panes(&self.root, area, self.focus, &mut result);
        result
    }

    /// Every split's divider in `area`.
    pub fn splits(&self, area: Rect) -> Vec<SplitBorder> {
        let mut result = Vec::new();
        collect_splits(&self.root, area, &mut Vec::new(), &mut result);
        result
    }

    /// Splits the focused pane and focuses the new one.
    pub fn split_focused(&mut self, direction: Direction, new_id: PaneId) -> bool {
        self.split_focused_with_ratio(direction, new_id, 0.5)
    }

    pub fn split_focused_with_ratio(
        &mut self,
        direction: Direction,
        new_id: PaneId,
        ratio: f32,
    ) -> bool {
        if !self.split_pane(self.focus, direction, new_id, ratio) {
            return false;
        }
        self.set_focus(new_id);
        true
    }

    /// Splits `target` into it and `new_id`, without moving focus. False when `target` isn't
    /// in the layout or `new_id` already is.
    pub fn split_pane(
        &mut self,
        target: PaneId,
        direction: Direction,
        new_id: PaneId,
        ratio: f32,
    ) -> bool {
        self.insert_pane_near(target, new_id, direction, ratio, false)
    }

    /// Puts `moved`, which isn't in the layout, next to `target`. Focus and its history stay
    /// unless `focus` is set.
    pub fn insert_pane_near(
        &mut self,
        target: PaneId,
        moved: PaneId,
        direction: Direction,
        ratio: f32,
        focus: bool,
    ) -> bool {
        if target == moved {
            return false;
        }
        if self.pane_ids().contains(&moved) {
            return false;
        }
        let Some(node) = find_pane_mut(&mut self.root, target) else {
            return false;
        };
        *node = split_node(target, direction, moved, valid_split_ratio(ratio));
        if focus {
            self.set_focus(moved);
        }
        true
    }

    /// Closes the focused pane, returning focus to the pane it came from when that one is
    /// still open. False for the last pane.
    pub fn close_focused(&mut self) -> bool {
        if self.pane_count() <= 1 {
            return false;
        }
        let target = self.focus;
        let ids = self.pane_ids();
        let Some(position) = ids.iter().position(|id| *id == target) else {
            return false;
        };
        let ordered = if position + 1 < ids.len() {
            ids[position + 1]
        } else {
            ids[position - 1]
        };
        let new_focus = match self.prev_focus {
            Some(prev) if prev != target && ids.contains(&prev) => prev,
            _ => ordered,
        };
        // With two panes or more, removing one always leaves a tree.
        let old = std::mem::replace(&mut self.root, Node::Pane(target));
        let Some(new_root) = remove_pane(old, target) else {
            return false;
        };
        self.root = new_root;
        self.focus = new_focus;
        self.prev_focus = None;
        true
    }

    /// Closes any pane. Focus and its history stay unless it's the focused one.
    pub fn close_pane(&mut self, id: PaneId) -> bool {
        if self.focus == id {
            return self.close_focused();
        }
        if self.pane_count() <= 1 || !self.pane_ids().contains(&id) {
            return false;
        }
        let old = std::mem::replace(&mut self.root, Node::Pane(id));
        let Some(new_root) = remove_pane(old, id) else {
            return false;
        };
        self.root = new_root;
        if self.prev_focus == Some(id) {
            self.prev_focus = None;
        }
        true
    }

    pub fn focus_pane(&mut self, id: PaneId) {
        if self.pane_ids().contains(&id) {
            self.set_focus(id);
        }
    }

    /// Swaps two panes, keeping the splits. True only when both exist and differ.
    pub fn swap_panes(&mut self, first: PaneId, second: PaneId) -> bool {
        if first == second {
            return false;
        }
        let ids = self.pane_ids();
        if !ids.contains(&first) || !ids.contains(&second) {
            return false;
        }
        swap_pane_ids(&mut self.root, first, second);
        true
    }

    /// Takes `moved` out of its split and puts it beside `target`, on `edge`'s side of it,
    /// splitting `target` in half. Focus and its history stay. True only when both exist and
    /// differ.
    pub fn move_pane(&mut self, moved: PaneId, target: PaneId, edge: NavDirection) -> bool {
        if moved == target {
            return false;
        }
        let ids = self.pane_ids();
        if !ids.contains(&moved) || !ids.contains(&target) {
            return false;
        }
        let Some(mut root) = remove_pane(self.root.clone(), moved) else {
            return false;
        };
        let Some(node) = find_pane_mut(&mut root, target) else {
            return false;
        };
        let (direction, moved_first) = match edge {
            NavDirection::Left => (Direction::Horizontal, true),
            NavDirection::Right => (Direction::Horizontal, false),
            NavDirection::Up => (Direction::Vertical, true),
            NavDirection::Down => (Direction::Vertical, false),
        };
        let (first, second) = if moved_first {
            (moved, target)
        } else {
            (target, moved)
        };
        *node = Node::Split {
            direction,
            ratio: 0.5,
            first: Box::new(Node::Pane(first)),
            second: Box::new(Node::Pane(second)),
        };
        self.root = root;
        true
    }

    /// Sets the ratio of the split at `path`.
    pub fn set_ratio_at(&mut self, path: &[bool], ratio: f32) -> bool {
        set_ratio_at(&mut self.root, path, ratio.clamp(0.1, 0.9))
    }

    pub fn ratio_at(&self, path: &[bool]) -> Option<f32> {
        get_ratio_at(&self.root, path)
    }

    /// Moves the nearest split in `nav`'s direction for the focused pane. A positive `delta`
    /// grows it.
    pub fn resize_focused(&mut self, nav: NavDirection, delta: f32, area: Rect) {
        let panes = self.panes(area);
        let Some(focused) = panes.iter().find(|pane| pane.is_focused) else {
            return;
        };
        let focused_rect = focused.rect;
        let splits = self.splits(area);

        let target_direction = match nav {
            NavDirection::Left | NavDirection::Right => Direction::Horizontal,
            NavDirection::Up | NavDirection::Down => Direction::Vertical,
        };
        let grows = matches!(nav, NavDirection::Right | NavDirection::Down);

        let best =
            nearest_resize_split(&splits, target_direction, focused_rect, nav).or_else(|| {
                nearest_resize_split(&splits, target_direction, focused_rect, opposite(nav))
            });

        if let Some(split) = best {
            let path = split.path.clone();
            let current_ratio = get_ratio_at(&self.root, &path).unwrap_or(0.5);
            let adjustment = if grows { delta } else { -delta };
            self.set_ratio_at(&path, current_ratio + adjustment);
        }
    }

    /// Like [`Self::resize_focused`] for any pane. True when a ratio changed.
    pub fn resize_pane(
        &mut self,
        pane_id: PaneId,
        nav: NavDirection,
        delta: f32,
        area: Rect,
    ) -> bool {
        if !self.pane_ids().contains(&pane_id) {
            return false;
        }
        let before = split_ratios(&self.root);
        let previous_focus = self.focus;
        self.focus = pane_id;
        self.resize_focused(nav, delta, area);
        self.focus = previous_focus;
        split_ratios(&self.root) != before
    }

    pub fn pane_ids(&self) -> Vec<PaneId> {
        let mut ids = Vec::new();
        collect_ids(&self.root, &mut ids);
        ids
    }

    pub fn root(&self) -> &Node {
        &self.root
    }

    pub fn into_root(self) -> Node {
        self.root
    }
}
