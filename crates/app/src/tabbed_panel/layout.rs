//! The tree of split groups in a tabbed panel, ported from herdr's `layout.rs` (`TileLayout`),
//! which tiles its panes this way: a pane here is a group of tabs. Kept with the panel on this
//! device (`panel_layouts`), so what the tree serializes to doesn't change.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaneId(pub u64);

/// How a split divides its area: `Horizontal` puts its children side by side (split right),
/// `Vertical` stacks them (split down).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
        /// The first child's share.
        ratio: f32,
        first: Box<Node>,
        second: Box<Node>,
    },
}

/// A tree of splits and the focused pane.
#[derive(Debug, Clone, PartialEq)]
pub struct TileLayout {
    root: Node,
    focus: PaneId,
}

impl TileLayout {
    /// A layout for a saved tree, focused on `focus` when it's there and on the first pane
    /// otherwise.
    pub fn from_saved(root: Node, focus: PaneId) -> Self {
        let mut this = Self { root, focus };
        let ids = this.pane_ids();
        if !ids.contains(&focus) {
            this.focus = ids.first().copied().unwrap_or(focus);
        }
        this
    }

    pub fn into_root(self) -> Node {
        self.root
    }

    pub fn focused(&self) -> PaneId {
        self.focus
    }

    pub fn focus_pane(&mut self, id: PaneId) {
        if self.pane_ids().contains(&id) {
            self.focus = id;
        }
    }

    /// Every pane, from the top left.
    pub fn pane_ids(&self) -> Vec<PaneId> {
        let mut ids = Vec::new();
        collect_ids(&self.root, &mut ids);
        ids
    }

    /// Splits `target` in half, `new_id` going on `edge`'s side of it, without moving focus.
    /// False when `target` isn't in the layout or `new_id` already is.
    pub fn split_pane(&mut self, target: PaneId, new_id: PaneId, edge: NavDirection) -> bool {
        if self.pane_ids().contains(&new_id) {
            return false;
        }
        let Some(node) = find_pane_mut(&mut self.root, target) else {
            return false;
        };
        let (direction, first, second) = match edge {
            NavDirection::Left => (Direction::Horizontal, new_id, target),
            NavDirection::Right => (Direction::Horizontal, target, new_id),
            NavDirection::Up => (Direction::Vertical, new_id, target),
            NavDirection::Down => (Direction::Vertical, target, new_id),
        };
        *node = Node::Split {
            direction,
            ratio: 0.5,
            first: Box::new(Node::Pane(first)),
            second: Box::new(Node::Pane(second)),
        };
        true
    }

    /// Closes a pane, the focused one giving the focus to the one after it, or before it at the
    /// end. False for the last pane.
    pub fn close_pane(&mut self, id: PaneId) -> bool {
        let ids = self.pane_ids();
        let Some(position) = ids.iter().position(|pane| *pane == id) else {
            return false;
        };
        let Some(neighbor) = ids
            .get(position + 1)
            .or_else(|| ids.get(position.checked_sub(1)?))
        else {
            return false;
        };
        let Some(root) = remove_pane(self.root.clone(), id) else {
            return false;
        };
        self.root = root;
        if self.focus == id {
            self.focus = *neighbor;
        }
        true
    }

    /// Sets the first child's share of the split at `path`, from the root to it (false = first
    /// child, true = second).
    pub fn set_ratio_at(&mut self, path: &[bool], ratio: f32) -> bool {
        set_ratio_at(&mut self.root, path, ratio.clamp(0.1, 0.9))
    }
}

fn collect_ids(node: &Node, ids: &mut Vec<PaneId>) {
    match node {
        Node::Pane(id) => ids.push(*id),
        Node::Split { first, second, .. } => {
            collect_ids(first, ids);
            collect_ids(second, ids);
        }
    }
}

fn find_pane_mut(node: &mut Node, target: PaneId) -> Option<&mut Node> {
    match node {
        Node::Pane(id) if *id == target => Some(node),
        Node::Pane(_) => None,
        Node::Split { first, second, .. } => {
            find_pane_mut(first, target).or_else(|| find_pane_mut(second, target))
        }
    }
}

fn remove_pane(node: Node, target: PaneId) -> Option<Node> {
    match node {
        Node::Pane(id) if id == target => None,
        Node::Pane(_) => Some(node),
        Node::Split {
            direction,
            ratio,
            first,
            second,
        } => match (remove_pane(*first, target), remove_pane(*second, target)) {
            (None, Some(second)) => Some(second),
            (Some(first), None) => Some(first),
            (Some(first), Some(second)) => Some(Node::Split {
                direction,
                ratio,
                first: Box::new(first),
                second: Box::new(second),
            }),
            (None, None) => None,
        },
    }
}

fn set_ratio_at(node: &mut Node, path: &[bool], new_ratio: f32) -> bool {
    let Node::Split {
        ratio,
        first,
        second,
        ..
    } = node
    else {
        return false;
    };
    match path.split_first() {
        None => {
            *ratio = new_ratio;
            true
        }
        Some((true, rest)) => set_ratio_at(second, rest, new_ratio),
        Some((false, rest)) => set_ratio_at(first, rest, new_ratio),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(direction: Direction, ratio: f32, first: Node, second: Node) -> Node {
        Node::Split {
            direction,
            ratio,
            first: Box::new(first),
            second: Box::new(second),
        }
    }

    fn pane(id: u64) -> Node {
        Node::Pane(PaneId(id))
    }

    /// 1 | (2 / (3 | 4)), with 2 focused.
    fn sample() -> TileLayout {
        use Direction::{Horizontal, Vertical};
        let right = split(
            Vertical,
            0.6,
            pane(2),
            split(Horizontal, 0.4, pane(3), pane(4)),
        );
        TileLayout::from_saved(split(Horizontal, 0.3, pane(1), right), PaneId(2))
    }

    #[test]
    fn a_split_goes_on_the_edges_side_and_keeps_the_rest() {
        use Direction::{Horizontal, Vertical};
        for (edge, expected) in [
            (NavDirection::Left, split(Horizontal, 0.5, pane(9), pane(3))),
            (
                NavDirection::Right,
                split(Horizontal, 0.5, pane(3), pane(9)),
            ),
            (NavDirection::Up, split(Vertical, 0.5, pane(9), pane(3))),
            (NavDirection::Down, split(Vertical, 0.5, pane(3), pane(9))),
        ] {
            let mut layout = sample();
            assert!(layout.split_pane(PaneId(3), PaneId(9), edge));
            assert_eq!(layout.focused(), PaneId(2));
            let right = split(
                Vertical,
                0.6,
                pane(2),
                split(Horizontal, 0.4, expected, pane(4)),
            );
            assert_eq!(layout.into_root(), split(Horizontal, 0.3, pane(1), right));
        }
        let mut layout = sample();
        assert!(!layout.split_pane(PaneId(7), PaneId(9), NavDirection::Left));
        assert!(!layout.split_pane(PaneId(3), PaneId(4), NavDirection::Left));
        assert_eq!(layout, sample());
    }

    #[test]
    fn closing_a_pane_leaves_its_neighbor_the_room_and_the_focus() {
        let mut layout = sample();
        assert!(layout.close_pane(PaneId(1)));
        assert_eq!(layout.focused(), PaneId(2));
        assert!(layout.close_pane(PaneId(2)));
        assert_eq!(layout.focused(), PaneId(3));
        layout.focus_pane(PaneId(4));
        assert!(layout.close_pane(PaneId(4)));
        assert_eq!(layout.focused(), PaneId(3));
        assert!(!layout.close_pane(PaneId(3)), "the last one stays");
        assert_eq!(layout.into_root(), pane(3));
    }

    /// The tree is kept on the device: one from before loads.
    #[test]
    fn a_saved_tree_loads() {
        let root: Node = serde_json::from_str(
            r#"{"Split": {"direction": "Vertical", "ratio": 0.25, "first": {"Pane": 1},
                "second": {"Pane": 2}}}"#,
        )
        .expect("loads");
        let mut layout = TileLayout::from_saved(root, PaneId(7));
        assert_eq!(layout.focused(), PaneId(1), "a missing focus is the first");
        assert!(layout.set_ratio_at(&[], 0.95));
        assert!(!layout.set_ratio_at(&[true], 0.5), "there's no split there");
        assert_eq!(
            layout.into_root(),
            split(Direction::Vertical, 0.9, pane(1), pane(2))
        );
    }
}
