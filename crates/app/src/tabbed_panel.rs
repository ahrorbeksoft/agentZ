//! What a thread's tabbed panel holds (`design/panels`, topics 6 to 11): its tabs (Changes, and
//! threads: subthreads, side chats and any thread dragged in), in groups split as a Workspaces
//! tab splits its panes (`agentz_protocol::layout`), each group with its own selected tab, and
//! whether the panel is open, full screen or has a group zoomed. Each thread has its own, kept
//! on this device by `panel_layouts`. The shell draws it (`shell/tabbed_panel.rs`).

use agentz_protocol::layout::{Direction, NavDirection, Node, PaneId, TileLayout};
use projects::ThreadId;
use serde::{Deserialize, Serialize};

use crate::machines::{MachineId, ThreadKey};

/// One tab's contents.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PanelTab {
    /// The thread's changes (today's Changes panel).
    Changes,
    /// The thread's terminals: its drawer, moved into the panel.
    Terminal,
    /// A thread, live, with its composer: a subthread, a side chat or any other.
    Thread { machine: String, thread: u64 },
    /// A file on a machine, in the viewer (`design/panels`, topics 6 E and 15).
    File { machine: String, path: String },
}

impl PanelTab {
    pub fn thread(key: ThreadKey) -> Self {
        Self::Thread {
            machine: key.machine.slug(),
            thread: key.thread.0,
        }
    }

    pub fn thread_key(&self) -> Option<ThreadKey> {
        match self {
            Self::Thread { machine, thread } => Some(ThreadKey {
                machine: MachineId::from_slug(machine)?,
                thread: ThreadId(*thread),
            }),
            Self::Changes | Self::Terminal | Self::File { .. } => None,
        }
    }

    /// A file's tab. Its path drops `.` and doubled separators, which an agent's links may have
    /// (`./src/pay.ts`), so one file is one tab. `..` stays: past a symlink it's another file.
    pub fn file(machine: MachineId, path: &std::path::Path) -> Self {
        // On Windows this would turn another machine's separators into its own.
        let path = if cfg!(windows) {
            path.to_path_buf()
        } else {
            path.components().collect()
        };
        Self::File {
            machine: machine.slug(),
            path: path.to_string_lossy().into_owned(),
        }
    }

    /// A file tab's machine and path.
    pub fn file_place(&self) -> Option<(MachineId, std::path::PathBuf)> {
        match self {
            Self::File { machine, path } => Some((
                MachineId::from_slug(machine)?,
                std::path::PathBuf::from(path),
            )),
            Self::Changes | Self::Terminal | Self::Thread { .. } => None,
        }
    }
}

/// A group's tabs, side by side in its bar.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TabGroup {
    pub tabs: Vec<PanelTab>,
    pub selected: usize,
}

impl TabGroup {
    pub fn selected_tab(&self) -> Option<&PanelTab> {
        self.tabs.get(self.selected)
    }

    /// Takes a tab out, keeping the selected one selected; the next along is when it was it.
    fn remove(&mut self, index: usize) {
        self.tabs.remove(index);
        if self.selected > index || self.selected >= self.tabs.len() {
            self.selected = self.selected.saturating_sub(1);
        }
    }
}

/// Where a dragged tab lands in another group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabDrop {
    /// In the group's bar, before the tab at this index (or at its end).
    Bar(usize),
    /// At an edge of the group's area, as a new group there.
    Edge(NavDirection),
}

/// A thread's panel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PanelTabs {
    /// The groups' split tree; a group's id is its pane id.
    root: Node,
    focus: PaneId,
    /// By the group's id.
    groups: Vec<(u64, TabGroup)>,
    #[serde(default)]
    pub is_open: bool,
    #[serde(default)]
    pub is_full_screen: bool,
    /// A group filling the panel, by its id.
    #[serde(default)]
    pub zoomed: Option<u64>,
}

impl Default for PanelTabs {
    fn default() -> Self {
        Self {
            root: Node::Pane(PaneId(1)),
            focus: PaneId(1),
            groups: vec![(1, TabGroup::default())],
            is_open: false,
            is_full_screen: false,
            zoomed: None,
        }
    }
}

impl PanelTabs {
    fn layout(&self) -> TileLayout {
        TileLayout::from_saved(self.root.clone(), self.focus)
    }

    fn set_layout(&mut self, layout: TileLayout) {
        self.focus = layout.focused();
        self.root = layout.into_root();
    }

    pub fn root(&self) -> &Node {
        &self.root
    }

    /// The focused group's id, which a new tab goes to.
    pub fn focused(&self) -> u64 {
        self.focus.0
    }

    pub fn group_count(&self) -> usize {
        self.groups.len()
    }

    pub fn group(&self, id: u64) -> Option<&TabGroup> {
        self.groups
            .iter()
            .find(|(group, _)| *group == id)
            .map(|(_, group)| group)
    }

    fn group_mut(&mut self, id: u64) -> Option<&mut TabGroup> {
        self.groups
            .iter_mut()
            .find(|(group, _)| *group == id)
            .map(|(_, group)| group)
    }

    /// Every tab, with its group's id.
    pub fn tabs(&self) -> impl Iterator<Item = (u64, &PanelTab)> {
        self.groups
            .iter()
            .flat_map(|(id, group)| group.tabs.iter().map(move |tab| (*id, tab)))
    }

    /// The groups drawn: the zoomed one alone, or all of them.
    pub fn visible_groups(&self) -> Vec<u64> {
        match self.zoomed.filter(|id| self.group(*id).is_some()) {
            Some(id) => vec![id],
            None => self.groups.iter().map(|(id, _)| *id).collect(),
        }
    }

    /// The tabs drawn now: each visible group's selected tab, while the panel is open.
    pub fn shown_tabs(&self) -> Vec<&PanelTab> {
        if !self.is_open {
            return Vec::new();
        }
        self.visible_groups()
            .into_iter()
            .filter_map(|id| self.group(id)?.selected_tab())
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.groups.iter().all(|(_, group)| group.tabs.is_empty())
    }

    /// The group showing `tab`, and its index there.
    pub fn find(&self, tab: &PanelTab) -> Option<(u64, usize)> {
        self.groups
            .iter()
            .find_map(|(id, group)| Some((*id, group.tabs.iter().position(|shown| shown == tab)?)))
    }

    /// Whether `tab` shows: the panel is open and it's the selected tab of a group drawn now,
    /// which a zoomed group's neighbors aren't.
    pub fn shows(&self, tab: &PanelTab) -> bool {
        self.shown_tabs().contains(&tab)
    }

    pub fn focus_group(&mut self, id: u64) {
        if self.group(id).is_some() {
            self.focus = PaneId(id);
        }
    }

    /// Opens the panel at `tab`: selected where it already is, or added after the focused
    /// group's selected tab.
    pub fn open(&mut self, tab: PanelTab) {
        self.is_open = true;
        if let Some((group, index)) = self.find(&tab) {
            self.select(group, index);
            return;
        }
        let focused = self.focused();
        if let Some(group) = self.group_mut(focused) {
            let at = if group.tabs.is_empty() {
                0
            } else {
                group.selected + 1
            };
            group.tabs.insert(at, tab);
            group.selected = at;
        }
    }

    pub fn select(&mut self, group: u64, index: usize) {
        if let Some(shown) = self.group_mut(group)
            && index < shown.tabs.len()
        {
            shown.selected = index;
            self.focus = PaneId(group);
            // Behind a zoomed group the tab would open out of sight.
            if self.zoomed != Some(group) {
                self.zoomed = None;
            }
        }
    }

    /// ⌘D's toggle: Changes opens or is selected, or, shown already, the panel closes.
    pub fn toggle(&mut self, tab: PanelTab) {
        if self.shows(&tab) {
            self.is_open = false;
            self.is_full_screen = false;
        } else {
            self.open(tab);
        }
    }

    /// The header's panel button: a shown panel hides, and a hidden one shows its tabs as
    /// they were left, or opens at `first` when it has none.
    pub fn toggle_shown(&mut self, first: Option<PanelTab>) {
        if self.is_open && !self.is_empty() {
            self.is_open = false;
            self.is_full_screen = false;
        } else if !self.is_empty() {
            self.is_open = true;
        } else if let Some(tab) = first {
            self.open(tab);
        }
    }

    /// Closes a tab. A group left without tabs goes, and the panel closes with its last tab.
    pub fn close_tab(&mut self, group: u64, index: usize) {
        let Some(shown) = self.group_mut(group) else {
            return;
        };
        if index >= shown.tabs.len() {
            return;
        }
        shown.remove(index);
        if shown.tabs.is_empty() {
            self.close_group(group);
        }
    }

    /// Takes `tab` out wherever it is: its thread is gone.
    pub fn remove(&mut self, tab: &PanelTab) {
        while let Some((group, index)) = self.find(tab) {
            self.close_tab(group, index);
        }
    }

    /// Closes a group with its tabs; the last one closes the panel and stays, empty.
    pub fn close_group(&mut self, id: u64) {
        if self.zoomed == Some(id) {
            self.zoomed = None;
        }
        if self.groups.len() <= 1 {
            if let Some(group) = self.group_mut(id) {
                *group = TabGroup::default();
            }
            self.is_open = false;
            self.is_full_screen = false;
            return;
        }
        let mut layout = self.layout();
        if layout.close_pane(PaneId(id)) {
            self.groups.retain(|(group, _)| *group != id);
            self.set_layout(layout);
        }
    }

    fn next_group_id(&self) -> u64 {
        self.groups.iter().map(|(id, _)| *id).max().unwrap_or(0) + 1
    }

    /// Split Right or Split Down: the group's selected tab moves to a new group beside it. A
    /// group of one tab has nothing to leave behind, so it doesn't split.
    pub fn split(&mut self, id: u64, direction: Direction) -> bool {
        let Some(group) = self.group(id) else {
            return false;
        };
        if group.tabs.len() < 2 {
            return false;
        }
        let index = group.selected;
        let edge = match direction {
            Direction::Horizontal => NavDirection::Right,
            Direction::Vertical => NavDirection::Down,
        };
        self.move_tab(id, index, id, TabDrop::Edge(edge))
    }

    /// Moves a tab to another group's bar or edge (or within its own bar). A group it leaves
    /// empty goes.
    pub fn move_tab(&mut self, from: u64, index: usize, to: u64, drop: TabDrop) -> bool {
        let Some(tab) = self
            .group(from)
            .and_then(|group| group.tabs.get(index))
            .cloned()
        else {
            return false;
        };
        if self.group(to).is_none() {
            return false;
        }
        match drop {
            TabDrop::Bar(at) => {
                let Some(source) = self.group_mut(from) else {
                    return false;
                };
                source.remove(index);
                let at = if from == to && at > index { at - 1 } else { at };
                let Some(target) = self.group_mut(to) else {
                    return false;
                };
                let at = at.min(target.tabs.len());
                target.tabs.insert(at, tab);
                target.selected = at;
                if from != to {
                    self.fix_source(from);
                }
                self.focus = PaneId(to);
                true
            }
            TabDrop::Edge(edge) => {
                // Its own only tab, split off its own group, would leave it empty.
                if from == to && self.group(from).is_some_and(|group| group.tabs.len() < 2) {
                    return false;
                }
                let new_id = self.next_group_id();
                let mut layout = self.layout();
                let direction = match edge {
                    NavDirection::Left | NavDirection::Right => Direction::Horizontal,
                    NavDirection::Up | NavDirection::Down => Direction::Vertical,
                };
                // Split in half, then put the new group on the edge it was dropped at.
                if !layout.split_pane(PaneId(to), direction, PaneId(new_id), 0.5)
                    || !layout.move_pane(PaneId(new_id), PaneId(to), edge)
                {
                    return false;
                }
                layout.focus_pane(PaneId(new_id));
                self.set_layout(layout);
                self.groups.push((
                    new_id,
                    TabGroup {
                        tabs: vec![tab],
                        selected: 0,
                    },
                ));
                if let Some(source) = self.group_mut(from) {
                    source.remove(index);
                }
                self.fix_source(from);
                self.zoomed = None;
                true
            }
        }
    }

    /// The group a tab left goes once empty.
    fn fix_source(&mut self, id: u64) {
        let Some(group) = self.group(id) else {
            return;
        };
        if group.tabs.is_empty() && self.groups.len() > 1 {
            let mut layout = self.layout();
            if layout.close_pane(PaneId(id)) {
                self.groups.retain(|(group, _)| *group != id);
                self.set_layout(layout);
            }
        }
    }

    /// Zoom: the group fills the panel, or the others come back.
    pub fn toggle_zoom(&mut self, id: u64) {
        self.zoomed = if self.zoomed == Some(id) {
            None
        } else {
            Some(id)
        };
        self.focus_group(id);
    }

    /// Sets a divider's share, by its path from the root.
    pub fn set_ratio(&mut self, path: &[bool], ratio: f32) {
        let mut layout = self.layout();
        if layout.set_ratio_at(path, ratio) {
            self.set_layout(layout);
        }
    }

    /// Drops what no longer exists (`keep` says which tabs do), and puts a tree that lost
    /// track of its groups back to one group.
    pub fn retain(&mut self, keep: impl Fn(&PanelTab) -> bool) {
        let gone: Vec<PanelTab> = self
            .tabs()
            .map(|(_, tab)| tab.clone())
            .filter(|tab| !keep(tab))
            .collect();
        for tab in gone {
            self.remove(&tab);
        }
        let ids = self.layout().pane_ids();
        let consistent =
            ids.len() == self.groups.len() && ids.iter().all(|id| self.group(id.0).is_some());
        if !consistent {
            let tabs: Vec<PanelTab> = self.tabs().map(|(_, tab)| tab.clone()).collect();
            *self = Self {
                groups: vec![(1, TabGroup { tabs, selected: 0 })],
                is_open: self.is_open,
                ..Self::default()
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(id: u64) -> PanelTab {
        PanelTab::thread(ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(id),
        })
    }

    fn tabs_of(panel: &PanelTabs, group: u64) -> Vec<PanelTab> {
        panel
            .group(group)
            .map(|group| group.tabs.clone())
            .unwrap_or_default()
    }

    #[test]
    fn opening_adds_after_the_selected_tab_or_selects_it() {
        let mut panel = PanelTabs::default();
        panel.open(PanelTab::Changes);
        panel.open(thread(2));
        panel.select(1, 0);
        panel.open(thread(3));
        assert_eq!(
            tabs_of(&panel, 1),
            [PanelTab::Changes, thread(3), thread(2)]
        );
        panel.open(thread(2));
        assert_eq!(panel.group(1).map(|group| group.selected), Some(2));
        assert!(panel.shows(&thread(2)));
    }

    #[test]
    fn toggling_opens_selects_then_closes() {
        let mut panel = PanelTabs::default();
        panel.toggle(PanelTab::Changes);
        assert!(panel.shows(&PanelTab::Changes));
        panel.open(thread(2));
        panel.toggle(PanelTab::Changes);
        assert!(panel.shows(&PanelTab::Changes));
        panel.toggle(PanelTab::Changes);
        assert!(!panel.is_open);
        // The tabs stay for next time.
        assert_eq!(tabs_of(&panel, 1), [PanelTab::Changes, thread(2)]);
    }

    #[test]
    fn the_panel_button_shows_the_tabs_as_left_or_opens_at_changes() {
        let mut panel = PanelTabs::default();
        // A chat has nothing to open.
        panel.toggle_shown(None);
        assert!(!panel.is_open);
        panel.toggle_shown(Some(PanelTab::Changes));
        assert!(panel.shows(&PanelTab::Changes));
        panel.open(thread(2));
        panel.toggle_shown(Some(PanelTab::Changes));
        assert!(!panel.is_open);
        panel.toggle_shown(Some(PanelTab::Changes));
        assert!(panel.shows(&thread(2)));
        assert_eq!(tabs_of(&panel, 1), [PanelTab::Changes, thread(2)]);
    }

    #[test]
    fn closing_the_last_tab_closes_the_panel() {
        let mut panel = PanelTabs::default();
        panel.open(thread(2));
        panel.open(thread(3));
        panel.close_tab(1, 1);
        assert_eq!(panel.group(1).map(|group| group.selected), Some(0));
        panel.close_tab(1, 0);
        assert!(!panel.is_open);
        assert!(panel.is_empty());
    }

    #[test]
    fn splitting_moves_the_selected_tab_to_a_new_group() {
        let mut panel = PanelTabs::default();
        panel.open(PanelTab::Changes);
        assert!(
            !panel.split(1, Direction::Horizontal),
            "one tab doesn't split"
        );
        panel.open(thread(2));
        assert!(panel.split(1, Direction::Horizontal));
        assert_eq!(panel.group_count(), 2);
        assert_eq!(tabs_of(&panel, 1), [PanelTab::Changes]);
        assert_eq!(tabs_of(&panel, 2), [thread(2)]);
        assert_eq!(panel.focused(), 2);
        // Dragged back into the first group's bar, its emptied group goes.
        assert!(panel.move_tab(2, 0, 1, TabDrop::Bar(0)));
        assert_eq!(panel.group_count(), 1);
        assert_eq!(tabs_of(&panel, 1), [thread(2), PanelTab::Changes]);
    }

    /// A link's spelling of a file's path doesn't open the file twice.
    #[test]
    fn one_file_is_one_tab() {
        let file = |path: &str| PanelTab::file(MachineId::Local, std::path::Path::new(path));
        let mut panel = PanelTabs::default();
        panel.open(file("/tmp/demo/src/pay.ts"));
        panel.open(file("/tmp/demo/./src//pay.ts"));
        assert_eq!(panel.tabs().count(), 1);
        panel.open(file("/tmp/demo/src/../pay.ts"));
        assert_eq!(panel.tabs().count(), 2);
    }

    /// A tab taken out from before the selected one leaves the selected one showing.
    #[test]
    fn a_tab_leaving_a_group_keeps_the_selected_one() {
        for drop in [TabDrop::Edge(NavDirection::Right), TabDrop::Bar(0)] {
            let mut panel = PanelTabs::default();
            panel.open(PanelTab::Changes);
            for id in 2..=4 {
                panel.open(thread(id));
            }
            assert!(panel.split(1, Direction::Horizontal));
            panel.select(1, 1);
            let to = match drop {
                TabDrop::Edge(_) => 1,
                TabDrop::Bar(_) => 2,
            };
            assert!(panel.move_tab(1, 0, to, drop));
            assert_eq!(tabs_of(&panel, 1), [thread(2), thread(3)]);
            assert_eq!(
                panel.group(1).and_then(TabGroup::selected_tab),
                Some(&thread(2)),
                "{drop:?}"
            );
        }
    }

    /// A tab opened in a group behind the zoomed one shows, rather than being selected out of
    /// sight.
    #[test]
    fn opening_a_tab_behind_a_zoomed_group_zooms_out() {
        let mut panel = PanelTabs::default();
        panel.open(PanelTab::Changes);
        panel.open(thread(2));
        assert!(panel.split(1, Direction::Horizontal));
        panel.toggle_zoom(2);
        assert!(!panel.shows(&PanelTab::Changes));
        // ⌘D shows Changes instead of taking it for shown and closing the panel.
        panel.toggle(PanelTab::Changes);
        assert!(panel.is_open);
        assert_eq!(panel.visible_groups(), [1, 2]);
        assert!(panel.shows(&PanelTab::Changes));
        // A tab of the zoomed group itself keeps the zoom.
        panel.toggle_zoom(2);
        panel.open(thread(2));
        assert_eq!(panel.visible_groups(), [2]);
    }

    #[test]
    fn a_tab_dragged_to_an_edge_makes_a_group_there() {
        let mut panel = PanelTabs::default();
        panel.open(PanelTab::Changes);
        panel.open(thread(2));
        panel.open(thread(3));
        assert!(panel.move_tab(1, 0, 1, TabDrop::Edge(NavDirection::Down)));
        assert_eq!(tabs_of(&panel, 2), [PanelTab::Changes]);
        assert!(matches!(
            panel.root(),
            Node::Split {
                direction: Direction::Vertical,
                ..
            }
        ));
        // Reordered within its bar.
        assert!(panel.move_tab(1, 1, 1, TabDrop::Bar(0)));
        assert_eq!(tabs_of(&panel, 1), [thread(3), thread(2)]);
    }

    #[test]
    fn closing_a_group_zoomed_unzooms_and_the_last_group_stays() {
        let mut panel = PanelTabs::default();
        panel.open(PanelTab::Changes);
        panel.open(thread(2));
        panel.split(1, Direction::Vertical);
        panel.toggle_zoom(2);
        assert_eq!(panel.zoomed, Some(2));
        panel.close_group(2);
        assert_eq!(panel.zoomed, None);
        assert_eq!(panel.group_count(), 1);
        panel.close_group(1);
        assert!(!panel.is_open);
        assert_eq!(panel.group_count(), 1);
    }

    #[test]
    fn gone_threads_leave_and_it_round_trips() {
        let mut panel = PanelTabs::default();
        panel.open(PanelTab::Changes);
        panel.open(thread(2));
        panel.open(thread(3));
        panel.split(1, Direction::Horizontal);
        panel.retain(|tab| *tab != thread(3));
        assert_eq!(panel.group_count(), 1);
        assert_eq!(tabs_of(&panel, 1), [PanelTab::Changes, thread(2)]);
        let json = serde_json::to_string(&panel).expect("serializes");
        let back: PanelTabs = serde_json::from_str(&json).expect("deserializes");
        assert_eq!(back, panel);
    }
}
