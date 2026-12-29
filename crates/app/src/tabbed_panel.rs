//! What a thread's side panel holds (`design/panels`, topics 6 to 11; `design/december-26`,
//! topics 3, 4, 8 and 17): its tabs (its changes, each of its terminals, files, and threads:
//! subthreads, side chats and any thread dragged in), in groups split as panes are (`layout`),
//! each group with its own selected tab, and whether a group is zoomed. Each thread has its own, kept on
//! this device by `panel_layouts`, and so is the one [`PanelState`] of the app. The shell draws
//! it (`shell/tabbed_panel.rs`).
//!
//! While the panel is full screen the thread itself is one of its tabs, [`PanelTab::Own`],
//! which is dragged and split as the others are and never closes. Beside the thread it keeps
//! its place among them without being drawn, and so does a group it has for itself: what's
//! drawn is what [`PanelTabs::set_shows_own`] says.

use layout::{Direction, NavDirection, Node, PaneId, TileLayout};
use projects::ThreadId;
use serde::{Deserialize, Serialize};

use crate::machines::{MachineId, ThreadKey};

pub mod layout;

/// How the side panel is, one state for the whole app: only its icon and its Full Screen
/// button change it, not what's opened nor going to another thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelState {
    /// What's opened takes the thread's place.
    #[default]
    Closed,
    /// It's a tab beside the thread.
    Open,
    /// The same, over the thread's place, the thread being a tab too.
    FullScreen,
}

/// One tab's contents.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PanelTab {
    /// The thread whose panel it is, a tab only while the panel is full screen.
    Own,
    /// The thread's changes (today's Changes panel).
    Changes,
    /// One of a thread's terminals, by the number its server gave it: the panel's own thread's,
    /// or those of a subthread that's a tab there too.
    Terminal {
        machine: String,
        thread: u64,
        number: u32,
    },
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
            Self::Own | Self::Changes | Self::Terminal { .. } | Self::File { .. } => None,
        }
    }

    pub fn terminal(key: ThreadKey, number: u32) -> Self {
        Self::Terminal {
            machine: key.machine.slug(),
            thread: key.thread.0,
            number,
        }
    }

    /// Whose terminal a terminal's tab shows, and its number.
    pub fn terminal_place(&self) -> Option<(ThreadKey, u32)> {
        match self {
            Self::Terminal {
                machine,
                thread,
                number,
            } => Some((
                ThreadKey {
                    machine: MachineId::from_slug(machine)?,
                    thread: ThreadId(*thread),
                },
                *number,
            )),
            Self::Own | Self::Changes | Self::Thread { .. } | Self::File { .. } => None,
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
            Self::Own | Self::Changes | Self::Terminal { .. } | Self::Thread { .. } => None,
        }
    }
}

/// A group's tabs, side by side in its bar.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(from = "SavedTabGroup")]
pub struct TabGroup {
    pub tabs: Vec<PanelTab>,
    /// The thread's own, where it was selected last, also while it isn't drawn: what shows is
    /// [`PanelTabs::selected`].
    selected: usize,
    /// The tabs that were in front before the selected one, the latest last: that one shows
    /// again as the selected one closes, and beside the thread while its own is selected.
    #[serde(skip)]
    shown_before: Vec<PanelTab>,
}

/// What was in front before isn't kept, so it's no change to write.
impl PartialEq for TabGroup {
    fn eq(&self, other: &Self) -> bool {
        self.tabs == other.tabs && self.selected == other.selected
    }
}

/// A group as saved, whose tabs may be of kinds agentZ had before: those are left out.
#[derive(Deserialize)]
struct SavedTabGroup {
    tabs: Vec<serde_json::Value>,
    selected: usize,
}

impl From<SavedTabGroup> for TabGroup {
    fn from(saved: SavedTabGroup) -> Self {
        let mut group = Self {
            tabs: Vec::with_capacity(saved.tabs.len()),
            selected: saved.selected,
            shown_before: Vec::new(),
        };
        for (index, tab) in saved.tabs.into_iter().enumerate() {
            match serde_json::from_value(tab) {
                Ok(tab) => group.tabs.push(tab),
                Err(error) => {
                    log::info!("left out a saved tab: {error}");
                    if index < saved.selected {
                        group.selected -= 1;
                    }
                }
            }
        }
        group.selected = group.selected.min(group.tabs.len().saturating_sub(1));
        group
    }
}

impl TabGroup {
    /// Puts a tab in, keeping the selected one selected.
    fn insert(&mut self, index: usize, tab: PanelTab) {
        if !self.tabs.is_empty() && self.selected >= index {
            self.selected += 1;
        }
        self.tabs.insert(index, tab);
    }

    /// Takes a tab out, keeping the selected one selected. When it was it, the one in front
    /// before it is again, or the next along where none was.
    fn remove(&mut self, index: usize) {
        let removed = self.tabs.remove(index);
        self.shown_before.retain(|tab| *tab != removed);
        if self.selected > index {
            self.selected -= 1;
        } else if self.selected == index {
            let before = self.shown_before.pop();
            self.selected = self
                .tabs
                .iter()
                .position(|tab| Some(tab) == before.as_ref())
                .unwrap_or_else(|| index.min(self.tabs.len().saturating_sub(1)));
        }
    }

    fn select(&mut self, index: usize) {
        let Some(tab) = self.tabs.get(index).cloned() else {
            return;
        };
        let shown = self.tabs.get(self.selected).cloned();
        self.shown_before
            .retain(|before| *before != tab && Some(before) != shown.as_ref());
        self.shown_before
            .extend(shown.filter(|shown| *shown != tab));
        self.selected = index;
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
    /// A group filling the panel, by its id.
    #[serde(default)]
    zoomed: Option<u64>,
    /// Whether the thread's own tab is drawn, as the panel is now rather than as it's kept.
    #[serde(skip)]
    shows_own: bool,
}

impl Default for PanelTabs {
    fn default() -> Self {
        Self {
            root: Node::Pane(PaneId(1)),
            focus: PaneId(1),
            groups: vec![(1, TabGroup::default())],
            zoomed: None,
            shows_own: false,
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

    /// The whole tree, whose groups that aren't drawn ([`Self::draws_node`]) leave their half
    /// to the other.
    pub fn root(&self) -> &Node {
        &self.root
    }

    /// Has the thread's own tab drawn with the others, or not. Until it's been dragged it's the
    /// first.
    pub fn set_shows_own(&mut self, shows_own: bool) {
        self.shows_own = shows_own;
        if shows_own && self.find(&PanelTab::Own).is_none() {
            self.put_own_first();
        }
    }

    /// Where the thread's own tab is until it's dragged: before the others of the first group.
    fn first_place(&self) -> Option<(u64, usize)> {
        let panes = self.layout().pane_ids();
        // A group whose tabs were all left out as it loaded goes, and isn't the tab's to keep.
        let group = panes
            .iter()
            .find(|pane| {
                self.group(pane.0)
                    .is_some_and(|group| !group.tabs.is_empty())
            })
            .or(panes.first())?;
        Some((group.0, 0))
    }

    /// Puts the thread's own tab there, what each group shows staying in front.
    fn put_own_first(&mut self) {
        let place = self.first_place();
        let found = self.find(&PanelTab::Own);
        let Some((first, _)) = place.filter(|_| found != place) else {
            return;
        };
        if let Some((from, index)) = found {
            let shown = self.selected(from).unwrap_or(index);
            if let Some(group) = self.group_mut(from) {
                group.select(shown);
                group.remove(index);
            }
        }
        if let Some(group) = self.group_mut(first) {
            group.insert(0, PanelTab::Own);
        }
        if let Some((from, _)) = found {
            self.drop_if_empty(from);
        }
    }

    /// Makes what shows now what's selected, before the thread's own tab joins it: it stays in
    /// front, though the thread was there when its tab was last drawn.
    pub fn keep_selected(&mut self) {
        self.focus = PaneId(self.focused());
        self.zoomed = self.zoomed();
        for id in self.drawn_groups().collect::<Vec<_>>() {
            if let Some(selected) = self.selected(id)
                && let Some(group) = self.group_mut(id)
            {
                group.select(selected);
            }
        }
    }

    fn draws(&self, tab: &PanelTab) -> bool {
        self.shows_own || *tab != PanelTab::Own
    }

    /// Whether the group has a tab to draw: one with only the thread's own has none beside the
    /// thread.
    fn draws_group(&self, id: u64) -> bool {
        self.group(id)
            .is_some_and(|group| group.tabs.iter().any(|tab| self.draws(tab)))
    }

    /// Whether anything of a part of the tree is drawn.
    pub fn draws_node(&self, node: &Node) -> bool {
        match node {
            Node::Pane(id) => self.draws_group(id.0),
            Node::Split { first, second, .. } => self.draws_node(first) || self.draws_node(second),
        }
    }

    fn drawn_groups(&self) -> impl Iterator<Item = u64> {
        self.groups
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| self.draws_group(*id))
    }

    /// How many groups of a part of the tree are above one another where most are.
    pub fn rows(&self, node: &Node) -> usize {
        match node {
            Node::Pane(id) => usize::from(self.draws_group(id.0)),
            Node::Split {
                direction,
                first,
                second,
                ..
            } => {
                let (first, second) = (self.rows(first), self.rows(second));
                match direction {
                    Direction::Horizontal => first.max(second),
                    Direction::Vertical => first + second,
                }
            }
        }
    }

    /// The group's tabs as its bar has them, by their indexes in it.
    pub fn drawn_tabs(&self, id: u64) -> Vec<usize> {
        self.group(id)
            .map(|group| {
                (0..group.tabs.len())
                    .filter(|index| self.draws(&group.tabs[*index]))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The focused group's id, which a new tab goes to.
    pub fn focused(&self) -> u64 {
        if self.draws_group(self.focus.0) {
            return self.focus.0;
        }
        self.drawn_groups().next().unwrap_or(self.focus.0)
    }

    /// How many groups are drawn, the zoomed one's neighbors too.
    pub fn group_count(&self) -> usize {
        self.drawn_groups().count()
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

    /// The group filling the panel.
    pub fn zoomed(&self) -> Option<u64> {
        self.zoomed.filter(|id| self.draws_group(*id))
    }

    /// The groups drawn: the zoomed one alone, or all of them.
    pub fn visible_groups(&self) -> Vec<u64> {
        match self.zoomed() {
            Some(id) => vec![id],
            None => self.drawn_groups().collect(),
        }
    }

    /// The tab a group shows. Beside the thread, where its own was selected it's the one that
    /// showed before it, or else the next one, or the last.
    pub fn selected(&self, id: u64) -> Option<usize> {
        let group = self.group(id)?;
        let mut selected = group.selected;
        if !self.shows_own
            && group.tabs.get(selected) == Some(&PanelTab::Own)
            && let Some(behind) = group
                .shown_before
                .iter()
                .rfind(|tab| **tab != PanelTab::Own)
            && let Some(index) = group.tabs.iter().position(|tab| tab == behind)
        {
            selected = index;
        }
        let drawn = self.drawn_tabs(id);
        drawn
            .iter()
            .find(|index| **index >= selected)
            .or(drawn.last())
            .copied()
    }

    pub fn selected_tab(&self, id: u64) -> Option<&PanelTab> {
        self.group(id)?.tabs.get(self.selected(id)?)
    }

    /// The tabs that show now: each visible group's selected one. With nothing opened there's
    /// no panel, and the thread shows as itself.
    pub fn shown_tabs(&self) -> Vec<&PanelTab> {
        if self.is_empty() {
            return Vec::new();
        }
        self.visible_groups()
            .into_iter()
            .filter_map(|id| self.selected_tab(id))
            .collect()
    }

    /// Whether nothing is opened: the thread itself doesn't count.
    pub fn is_empty(&self) -> bool {
        self.tabs().all(|(_, tab)| *tab == PanelTab::Own)
    }

    /// The group that has `tab`, and its index there.
    pub fn find(&self, tab: &PanelTab) -> Option<(u64, usize)> {
        self.groups
            .iter()
            .find_map(|(id, group)| Some((*id, group.tabs.iter().position(|shown| shown == tab)?)))
    }

    /// Whether `tab` shows: it's the selected tab of a group drawn now, which a zoomed group's
    /// neighbors aren't.
    pub fn shows(&self, tab: &PanelTab) -> bool {
        self.shown_tabs().contains(&tab)
    }

    pub fn focus_group(&mut self, id: u64) {
        if self.group(id).is_some() {
            self.focus = PaneId(id);
        }
    }

    /// Shows `tab`: selected where it already is, or added after the focused group's selected
    /// tab.
    pub fn open(&mut self, tab: PanelTab) {
        if let Some((group, index)) = self.find(&tab) {
            self.select(group, index);
            return;
        }
        let focused = self.focused();
        let at = self
            .selected(focused)
            .or_else(|| self.group(focused)?.tabs.len().checked_sub(1))
            .map_or(0, |selected| selected + 1);
        if let Some(group) = self.group_mut(focused) {
            group.insert(at, tab);
            group.select(at);
        }
        self.focus = PaneId(focused);
    }

    /// With nothing opened yet there's `first`, behind the thread itself: also once that's a
    /// tab, as nobody asked for `first`.
    pub fn fill(&mut self, first: PanelTab) {
        if self.is_empty() {
            self.open(first);
            let shows_own = self.shows_own;
            self.set_shows_own(true);
            self.open(PanelTab::Own);
            self.set_shows_own(shows_own);
        }
    }

    pub fn select(&mut self, group: u64, index: usize) {
        if let Some(shown) = self.group_mut(group)
            && index < shown.tabs.len()
        {
            shown.select(index);
            self.focus = PaneId(group);
            // Behind a zoomed group the tab would open out of sight.
            if self.zoomed != Some(group) {
                self.zoomed = None;
            }
        }
    }

    /// ⌘D's toggle: the tab opens or is selected, or, shown already, it closes.
    pub fn toggle(&mut self, tab: PanelTab) {
        if self.shows(&tab) {
            self.remove(&tab);
        } else {
            self.open(tab);
        }
    }

    /// Closes a tab, but for the thread's own. A group left without tabs goes.
    pub fn close_tab(&mut self, group: u64, index: usize) {
        let Some(shown) = self.group_mut(group) else {
            return;
        };
        if matches!(shown.tabs.get(index), None | Some(PanelTab::Own)) {
            return;
        }
        shown.remove(index);
        self.drop_if_empty(group);
    }

    /// Whether a group has a tab to close beside this one: not the thread's own.
    pub fn has_others(&self, group: u64, index: usize) -> bool {
        self.group(group).is_some_and(|group| {
            group
                .tabs
                .iter()
                .enumerate()
                .any(|(other, tab)| other != index && *tab != PanelTab::Own)
        })
    }

    /// Closes a group's other tabs, but for the thread's own, and shows this one.
    pub fn close_others(&mut self, group: u64, index: usize) {
        let Some(shown) = self.group_mut(group) else {
            return;
        };
        let Some(kept) = shown.tabs.get(index).cloned() else {
            return;
        };
        shown.select(index);
        for other in (0..shown.tabs.len()).rev() {
            if shown.tabs[other] != kept && shown.tabs[other] != PanelTab::Own {
                shown.remove(other);
            }
        }
        self.focus = PaneId(group);
    }

    /// The tab after a group's selected one in its bar, or before it, after the last the first.
    pub fn next_tab(&self, group: u64, forward: bool) -> Option<usize> {
        let drawn = self.drawn_tabs(group);
        let selected = self.selected(group)?;
        let place = drawn.iter().position(|index| *index == selected)?;
        let by = if forward { 1 } else { drawn.len() - 1 };
        drawn.get((place + by) % drawn.len()).copied()
    }

    /// Takes `tab` out wherever it is: its thread is gone.
    pub fn remove(&mut self, tab: &PanelTab) {
        if *tab == PanelTab::Own {
            return;
        }
        while let Some((group, index)) = self.find(tab) {
            self.close_tab(group, index);
        }
    }

    /// Shows `tab` where `gone` was, as a thread made again takes the old one's place.
    pub fn replace(&mut self, gone: &PanelTab, tab: PanelTab) {
        if let Some((id, index)) = self.find(gone)
            && let Some(place) = self
                .group_mut(id)
                .and_then(|group| group.tabs.get_mut(index))
        {
            *place = tab;
        }
    }

    /// Closes a group's tabs, and the group with them unless the thread's own is there.
    pub fn close_group(&mut self, id: u64) {
        let Some(group) = self.group_mut(id) else {
            return;
        };
        group.tabs.retain(|tab| *tab == PanelTab::Own);
        group.shown_before.clear();
        group.selected = 0;
        if self.zoomed == Some(id) {
            self.zoomed = None;
        }
        self.drop_if_empty(id);
    }

    /// The group a tab left goes once empty; the last one stays.
    fn drop_if_empty(&mut self, id: u64) {
        if self.groups.len() <= 1 || self.group(id).is_none_or(|group| !group.tabs.is_empty()) {
            return;
        }
        let mut layout = self.layout();
        if layout.close_pane(PaneId(id)) {
            self.groups.retain(|(group, _)| *group != id);
            self.set_layout(layout);
            // Its id may be another group's later.
            if self.zoomed == Some(id) {
                self.zoomed = None;
            }
        }
    }

    fn next_group_id(&self) -> u64 {
        self.groups.iter().map(|(id, _)| *id).max().unwrap_or(0) + 1
    }

    /// Split Right or Split Down: a tab moves to a new group beside its own. A group of one
    /// tab has nothing to leave behind, so it doesn't split.
    pub fn split(&mut self, id: u64, index: usize, direction: Direction) -> bool {
        let edge = match direction {
            Direction::Horizontal => NavDirection::Right,
            Direction::Vertical => NavDirection::Down,
        };
        self.move_tab(id, index, id, TabDrop::Edge(edge))
    }

    /// Moves a tab to another group's bar or edge (or within its own bar). A group it leaves
    /// empty goes.
    pub fn move_tab(&mut self, from: u64, index: usize, to: u64, drop: TabDrop) -> bool {
        // Beside the thread nobody sees its own tab lose its place to another.
        let keeps_own_first = !self.shows_own
            && self
                .find(&PanelTab::Own)
                .is_some_and(|own| Some(own) == self.first_place());
        let has_moved = self.move_tab_to(from, index, to, drop);
        if has_moved && keeps_own_first {
            self.put_own_first();
        }
        has_moved
    }

    fn move_tab_to(&mut self, from: u64, index: usize, to: u64, drop: TabDrop) -> bool {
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
                target.insert(at, tab);
                target.select(at);
                self.focus = PaneId(to);
                self.drop_if_empty(from);
                true
            }
            TabDrop::Edge(edge) => {
                // The only tab of its group, split off it, would leave nothing there.
                if from == to && self.drawn_tabs(from).len() < 2 {
                    return false;
                }
                let new_id = self.next_group_id();
                let mut layout = self.layout();
                if !layout.split_pane(PaneId(to), PaneId(new_id), edge) {
                    return false;
                }
                layout.focus_pane(PaneId(new_id));
                self.set_layout(layout);
                self.groups.push((
                    new_id,
                    TabGroup {
                        tabs: vec![tab],
                        ..TabGroup::default()
                    },
                ));
                if let Some(source) = self.group_mut(from) {
                    source.remove(index);
                }
                self.drop_if_empty(from);
                self.zoomed = None;
                true
            }
        }
    }

    /// Zoom: the group fills the panel, or the others come back.
    pub fn toggle_zoom(&mut self, id: u64) {
        self.zoomed = if self.zoomed() == Some(id) {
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
        // One whose tabs were all left out as it loaded.
        let ids: Vec<u64> = self.groups.iter().map(|(id, _)| *id).collect();
        for id in ids {
            self.drop_if_empty(id);
        }
        let ids = self.layout().pane_ids();
        let consistent =
            ids.len() == self.groups.len() && ids.iter().all(|id| self.group(id.0).is_some());
        if !consistent {
            let tabs: Vec<PanelTab> = self.tabs().map(|(_, tab)| tab.clone()).collect();
            *self = Self {
                groups: vec![(
                    1,
                    TabGroup {
                        tabs,
                        ..TabGroup::default()
                    },
                )],
                shows_own: self.shows_own,
                ..Self::default()
            };
        }
    }
}

#[cfg(test)]
mod tests;
