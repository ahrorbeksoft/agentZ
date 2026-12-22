//! Where panes are: opening one, moving it with its terminal to another place in its tab, to
//! another tab or to one of its own, and the tabs' going between the top and the panes. A pane
//! keeps its id wherever it goes, which its terminal is known by. When the pane a tree names
//! leaves, the next one sharing its place is named instead.

use agentz_protocol::layout::{Direction, NavDirection, Node, PaneId, TileLayout};
use agentz_protocol::spaces::{
    Pane, PaneContent, PaneLocation, PanePlace, Space, SpaceId, Tab, TabId,
};
use anyhow::{Context as _, Result};

use super::SpaceStore;

impl SpaceStore {
    /// Opens a pane, returning where it is and the pane it took the place of, now closed.
    pub(crate) fn open_pane(
        &mut self,
        content: PaneContent,
        at: PanePlace,
    ) -> Result<(PaneLocation, Option<Pane>)> {
        self.check_place(at)?;
        let id = PaneId(self.allocate_id());
        let placed = self.put_pane(Pane::new(id, content), at)?;
        self.changed();
        Ok(placed)
    }

    /// Moves a pane, returning where it is and the pane it took the place of, now closed.
    pub(crate) fn move_pane(
        &mut self,
        id: PaneId,
        to: PanePlace,
    ) -> Result<(PaneLocation, Option<Pane>)> {
        self.check_place(to)?;
        let to = self.place_without(id, to)?;
        let (space, tab, _) = self.pane_index(id)?;
        let from = self.spaces[space].id;
        let left = &mut self.spaces[space].tabs[tab];
        // The name of a tab with one pane is that pane's.
        let tab_name = (left.panes.len() == 1).then(|| left.name.take()).flatten();
        let mut pane = self.take_pane(id)?;
        pane.name = tab_name.or(pane.name);
        let placed = self.put_pane(pane, to)?;
        // Once it's placed: the empty tab would shift where it goes in the same space.
        if let Ok(space) = self.space_index(from) {
            self.fill_space(space);
        }
        self.changed();
        Ok(placed)
    }

    /// Two panes of one tab take each other's place.
    pub(crate) fn swap_panes(&mut self, first: PaneId, second: PaneId) -> Result<()> {
        let (space, tab, first_index) = self.pane_index(first)?;
        let tab = &mut self.spaces[space].tabs[tab];
        let second_index = tab
            .panes
            .iter()
            .position(|pane| pane.id == second)
            .filter(|_| first != second)
            .context("those panes aren't two panes of one tab")?;
        let other = |id: PaneId| match id {
            id if id == first => second,
            id if id == second => first,
            id => id,
        };
        tab.root.rename_panes(&other);
        let first_shares = tab.panes[first_index].shares;
        tab.panes[first_index].shares = tab.panes[second_index].shares;
        tab.panes[second_index].shares = first_shares;
        for pane in &mut tab.panes {
            pane.shares = pane.shares.map(other);
        }
        tab.panes.swap(first_index, second_index);
        self.changed();
        Ok(())
    }

    /// Makes `into`'s tab the only one, each pane of the others a tab where `into` is. Returns
    /// the empty panes, closed.
    pub(crate) fn gather_tabs(&mut self, space: SpaceId, into: PaneId) -> Result<Vec<Pane>> {
        let space = self.space_index(space)?;
        let tabs = &mut self.spaces[space].tabs;
        let kept = tabs
            .iter()
            .position(|tab| tab.pane(into).is_some())
            .context("no such pane in the workspace")?;
        if tabs.len() == 1 {
            return Ok(Vec::new());
        }
        let mut kept_tab = tabs.remove(kept);
        let place = kept_tab.place(into).context("no such pane")?;
        let mut closed = Vec::new();
        for mut tab in tabs.drain(..) {
            let name = tab.name.take().filter(|_| tab.panes.len() == 1);
            for mut pane in in_order(tab) {
                if pane.content == PaneContent::Empty {
                    closed.push(pane);
                    continue;
                }
                pane.shares = Some(place);
                pane.name = name.clone().or(pane.name);
                kept_tab.panes.push(pane);
            }
        }
        // An empty pane gives its place to what came.
        if let Some(index) = kept_tab
            .panes
            .iter()
            .position(|pane| pane.id == into && pane.content == PaneContent::Empty)
            && kept_tab.sharing(place).count() > 1
        {
            closed.push(remove_shared(&mut kept_tab, index));
        }
        tabs.push(kept_tab);
        self.changed();
        Ok(closed)
    }

    /// Leaves one pane in each place, the one of `shown` there, and gives each other a tab of
    /// its own after the space's others. Returns the empty panes, closed.
    pub(crate) fn spread_tabs(&mut self, space: SpaceId, shown: &[PaneId]) -> Result<Vec<Pane>> {
        let space_index = self.space_index(space)?;
        let mut closed = Vec::new();
        let mut leaving = Vec::new();
        for tab in &mut self.spaces[space_index].tabs {
            for place in tab.root.pane_ids() {
                let sharing: Vec<PaneId> = tab.sharing(place).map(|pane| pane.id).collect();
                let kept = sharing
                    .iter()
                    .copied()
                    .find(|pane| shown.contains(pane))
                    .unwrap_or(place);
                for id in sharing.into_iter().filter(|id| *id != kept) {
                    if let Some(index) = tab.panes.iter().position(|pane| pane.id == id) {
                        leaving.push(remove_shared(tab, index));
                    }
                }
            }
            // A pane alone in its tab names the tab.
            if let [pane] = tab.panes.as_mut_slice()
                && tab.name.is_none()
            {
                tab.name = pane.name.take();
            }
        }
        if leaving.is_empty() {
            return Ok(closed);
        }
        for pane in leaving {
            if pane.content == PaneContent::Empty {
                closed.push(pane);
            } else {
                self.put_pane(pane, PanePlace::Tab { space, index: None })?;
            }
        }
        self.changed();
        Ok(closed)
    }

    /// Takes a pane out of its tab, whose tree gives its place to the next pane sharing it or
    /// else to the pane beside it. A tab left with none goes; its space may have none then.
    pub(super) fn take_pane(&mut self, id: PaneId) -> Result<Pane> {
        let (space, tab_index, index) = self.pane_index(id)?;
        let tab = &mut self.spaces[space].tabs[tab_index];
        if tab.sharing(tab.panes[index].place()).count() > 1 {
            return Ok(remove_shared(tab, index));
        }
        if tab.panes.len() == 1 {
            let mut tab = self.spaces[space].tabs.remove(tab_index);
            return tab.panes.pop().context("the tab had no pane");
        }
        let mut layout = TileLayout::from_saved(tab.root.clone(), id);
        anyhow::ensure!(layout.close_pane(id), "the pane isn't in its tab");
        tab.root = layout.into_root();
        Ok(tab.panes.remove(index))
    }

    fn check_place(&self, at: PanePlace) -> Result<()> {
        match at {
            PanePlace::Tab { space, .. } => self.space_index(space).map(|_| ()),
            PanePlace::Beside { target, .. }
            | PanePlace::InPlaceOf(target)
            | PanePlace::With { target, .. } => self.pane_index(target).map(|_| ()),
        }
    }

    /// `to`, for a pane about to leave where it is: beside or with itself is beside or with
    /// another that shares its place.
    fn place_without(&self, id: PaneId, to: PanePlace) -> Result<PanePlace> {
        let other = |target: PaneId| -> Result<PaneId> {
            if target != id {
                return Ok(target);
            }
            let (space, tab, pane) = self.pane_index(id)?;
            let tab = &self.spaces[space].tabs[tab];
            tab.sharing(tab.panes[pane].place())
                .map(|pane| pane.id)
                .find(|other| *other != id)
                .context("the pane is there already")
        };
        Ok(match to {
            PanePlace::Tab { .. } => to,
            PanePlace::Beside { target, edge } => PanePlace::Beside {
                target: other(target)?,
                edge,
            },
            PanePlace::InPlaceOf(target) => {
                anyhow::ensure!(target != id, "the pane is there already");
                to
            }
            PanePlace::With { target, index } => PanePlace::With {
                target: other(target)?,
                index,
            },
        })
    }

    fn put_pane(&mut self, mut pane: Pane, at: PanePlace) -> Result<(PaneLocation, Option<Pane>)> {
        let id = pane.id;
        pane.shares = None;
        if let PanePlace::Tab { space, index } = at {
            let tab = Tab {
                id: TabId(self.allocate_id()),
                name: pane.name.take(),
                root: Node::Pane(id),
                panes: vec![pane],
            };
            let location = PaneLocation {
                space,
                tab: tab.id,
                pane: id,
            };
            let tabs = &mut self.space_mut(space)?.tabs;
            tabs.insert(index.unwrap_or(tabs.len()).min(tabs.len()), tab);
            return Ok((location, None));
        }
        let (PanePlace::Beside { target, .. }
        | PanePlace::InPlaceOf(target)
        | PanePlace::With { target, .. }) = at
        else {
            anyhow::bail!("no such place");
        };
        let (space, tab, target_index) = self.pane_index(target)?;
        let Space {
            id: space, tabs, ..
        } = &mut self.spaces[space];
        let tab = &mut tabs[tab];
        let place = tab.panes[target_index].place();
        let is_empty = tab.panes[target_index].content == PaneContent::Empty;
        let mut closed = None;
        match at {
            PanePlace::Beside { edge, .. } => {
                let (direction, goes_first) = match edge {
                    NavDirection::Left => (Direction::Horizontal, true),
                    NavDirection::Right => (Direction::Horizontal, false),
                    NavDirection::Up => (Direction::Vertical, true),
                    NavDirection::Down => (Direction::Vertical, false),
                };
                let mut layout = TileLayout::from_saved(tab.root.clone(), place);
                anyhow::ensure!(
                    layout.split_pane(place, direction, id, 0.5),
                    "the pane isn't in its tab"
                );
                if goes_first {
                    layout.swap_panes(place, id);
                }
                tab.root = layout.into_root();
                tab.panes.push(pane);
            }
            // An empty pane has nothing to keep a tab for.
            PanePlace::With { index, .. } if !is_empty => {
                pane.shares = Some(place);
                let sharing: Vec<usize> = (0..tab.panes.len())
                    .filter(|index| tab.panes[*index].place() == place)
                    .collect();
                let index = index
                    .and_then(|index| sharing.get(index).copied())
                    .or_else(|| sharing.last().map(|last| last + 1))
                    .unwrap_or(tab.panes.len());
                tab.panes.insert(index, pane);
            }
            _ => {
                pane.shares = tab.panes[target_index].shares;
                closed = Some(std::mem::replace(&mut tab.panes[target_index], pane));
                name_place(tab, target, id);
            }
        }
        let location = PaneLocation {
            space: *space,
            tab: tab.id,
            pane: id,
        };
        Ok((location, closed))
    }
}

/// Takes out one of several panes sharing a place, naming the place after the next.
fn remove_shared(tab: &mut Tab, index: usize) -> Pane {
    let mut pane = tab.panes.remove(index);
    let next = tab.sharing(pane.id).map(|next| next.id).next();
    if pane.shares.take().is_none()
        && let Some(next) = next
    {
        name_place(tab, pane.id, next);
    }
    pane
}

/// Names the place `from` had in the tree after `to`, for the panes sharing it too.
fn name_place(tab: &mut Tab, from: PaneId, to: PaneId) {
    tab.root
        .rename_panes(&|id| if id == from { to } else { id });
    for pane in &mut tab.panes {
        if pane.shares == Some(from) {
            pane.shares = (pane.id != to).then_some(to);
        }
    }
}

/// A tab's panes as they're laid out, from the top left.
fn in_order(mut tab: Tab) -> Vec<Pane> {
    let places = tab.root.pane_ids();
    tab.panes.sort_by_key(|pane| {
        places
            .iter()
            .position(|place| *place == pane.place())
            .unwrap_or(places.len())
    });
    tab.panes
}
