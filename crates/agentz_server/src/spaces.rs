//! Workspace mode's spaces as the server keeps them: tabs of pane trees, saved after every
//! change and loaded when the server starts again (herdr's session snapshot). `places` opens
//! and moves panes; what a folder shows of git in as few commands as it takes is in
//! `folder_git`.

use std::path::{Path, PathBuf};

use agentz_protocol::layout::{Node, PaneId, TileLayout, valid_split_ratio};
use agentz_protocol::spaces::{
    LayoutNode, Pane, PaneAgent, PaneContent, PaneLocation, Space, SpaceChanges, SpaceCommit,
    SpaceFolder, SpaceGit, SpaceId, SpacesSnapshot, Tab, TabId,
};
use anyhow::{Context as _, Result, anyhow};
use projects::{ProjectId, Saver, ThreadId};
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

mod folder_git;
mod places;

pub(crate) use folder_git::{FolderGit, NO_LOCKS, folder_git};

#[derive(Default, Serialize, Deserialize)]
struct SavedSpaces {
    next_id: u64,
    spaces: Vec<Space>,
}

pub(crate) struct SpaceStore {
    /// Spaces, tabs and panes share one counter, so ids are never reused.
    next_id: u64,
    spaces: Vec<Space>,
    revision: u64,
    saver: Option<Saver<SavedSpaces>>,
}

impl SpaceStore {
    /// Loads the spaces saved at `path`, and saves every change there. With `None`, nothing
    /// is read or saved.
    pub(crate) fn load(path: Option<PathBuf>) -> Self {
        let saved = path
            .as_deref()
            .and_then(|path| projects::read_state::<SavedSpaces>(path).log_err())
            .flatten()
            .unwrap_or_default();
        let mut this = Self {
            next_id: saved.next_id.max(1),
            spaces: saved.spaces,
            revision: 0,
            saver: path.map(|path| Saver::new(path, "spaces-saver")),
        };
        for space in &mut this.spaces {
            space.git = None;
            space.current = None;
            // Ending a rename unchanged once saved the folder's own name as the user's, which
            // stopped the name from following the workspace. It reads the same either way.
            if space.name.as_deref().is_some_and(|name| {
                space
                    .folder
                    .file_name()
                    .is_some_and(|folder| folder == name)
            }) {
                space.name = None;
            }
            space.tabs.retain_mut(|tab| {
                for pane in &mut tab.panes {
                    pane.clear_runtime();
                }
                // A tree and pane list that disagree came from a bad write; keep what's
                // consistent.
                let ids = tab.root.pane_ids();
                tab.panes.retain(|pane| ids.contains(&pane.place()));
                tab.panes
                    .iter()
                    .filter(|pane| pane.shares.is_none())
                    .count()
                    == ids.len()
            });
        }
        this.spaces.retain(|space| !space.tabs.is_empty());
        let highest_id = this
            .spaces
            .iter()
            .flat_map(|space| {
                std::iter::once(space.id.0).chain(space.tabs.iter().flat_map(|tab| {
                    std::iter::once(tab.id.0).chain(tab.panes.iter().map(|pane| pane.id.0))
                }))
            })
            .max();
        if let Some(highest_id) = highest_id {
            this.next_id = this.next_id.max(highest_id + 1);
        }
        this
    }

    /// Goes up by at least one with every change.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn snapshot(&self) -> SpacesSnapshot {
        SpacesSnapshot {
            spaces: self.spaces.clone(),
        }
    }

    pub(crate) fn spaces(&self) -> &[Space] {
        &self.spaces
    }

    pub(crate) fn pane(&self, id: PaneId) -> Option<&Pane> {
        self.spaces
            .iter()
            .flat_map(|space| &space.tabs)
            .flat_map(|tab| &tab.panes)
            .find(|pane| pane.id == id)
    }

    /// Every pane, with its space's folder.
    pub(crate) fn panes(&self) -> impl Iterator<Item = (&Space, &Pane)> {
        self.spaces.iter().flat_map(|space| {
            space
                .tabs
                .iter()
                .flat_map(move |tab| tab.panes.iter().map(move |pane| (space, pane)))
        })
    }

    pub(crate) fn create_space(
        &mut self,
        folder: PathBuf,
        project_id: Option<ProjectId>,
        content: PaneContent,
    ) -> PaneLocation {
        let space = SpaceId(self.allocate_id());
        let (tab, pane) = self.new_tab(content);
        let location = PaneLocation {
            space,
            tab: tab.id,
            pane,
        };
        self.spaces.push(Space {
            id: space,
            name: None,
            folder,
            project_id,
            tabs: vec![tab],
            git: None,
            current: None,
        });
        self.changed();
        location
    }

    pub(crate) fn rename_space(&mut self, id: SpaceId, name: Option<String>) -> Result<()> {
        self.space_mut(id)?.name = clean_name(name);
        self.changed();
        Ok(())
    }

    /// Returns the panes it held.
    pub(crate) fn close_space(&mut self, id: SpaceId) -> Result<Vec<Pane>> {
        let index = self.space_index(id)?;
        let space = self.spaces.remove(index);
        self.changed();
        Ok(space.tabs.into_iter().flat_map(|tab| tab.panes).collect())
    }

    pub(crate) fn move_space(&mut self, id: SpaceId, index: usize) -> Result<()> {
        let from = self.space_index(id)?;
        let space = self.spaces.remove(from);
        self.spaces.insert(index.min(self.spaces.len()), space);
        self.changed();
        Ok(())
    }

    /// A tab after the space's others, split as `layout` is, each pane holding what `content`
    /// makes of its command. Returns where its top-left pane is, and all its panes.
    pub(crate) fn create_tab_from_layout(
        &mut self,
        space: SpaceId,
        layout: &LayoutNode,
        content: impl Fn(Option<String>) -> PaneContent,
    ) -> Result<(PaneLocation, Vec<PaneId>)> {
        self.space_index(space)?;
        let tab = TabId(self.allocate_id());
        let mut panes = Vec::new();
        let root = self.layout_node(layout, &content, &mut panes);
        let location = PaneLocation {
            space,
            tab,
            pane: root.first_pane(),
        };
        let pane_ids = panes.iter().map(|pane| pane.id).collect();
        self.space_mut(space)?.tabs.push(Tab {
            id: tab,
            name: None,
            root,
            panes,
        });
        self.changed();
        Ok((location, pane_ids))
    }

    fn layout_node(
        &mut self,
        layout: &LayoutNode,
        content: &impl Fn(Option<String>) -> PaneContent,
        panes: &mut Vec<Pane>,
    ) -> Node {
        match layout {
            LayoutNode::Pane { command } => {
                let pane = PaneId(self.allocate_id());
                panes.push(Pane::new(pane, content(command.clone())));
                Node::Pane(pane)
            }
            LayoutNode::Split {
                direction,
                ratio,
                first,
                second,
            } => Node::Split {
                direction: *direction,
                ratio: valid_split_ratio(*ratio),
                first: Box::new(self.layout_node(first, content, panes)),
                second: Box::new(self.layout_node(second, content, panes)),
            },
        }
    }

    pub(crate) fn rename_tab(&mut self, id: TabId, name: Option<String>) -> Result<()> {
        let (space, tab) = self.tab_index(id)?;
        self.spaces[space].tabs[tab].name = clean_name(name);
        self.changed();
        Ok(())
    }

    /// Returns the panes it held. A space's last tab leaves an empty one in its place, so the
    /// space stays, and closing that one closes the space.
    pub(crate) fn close_tab(&mut self, id: TabId) -> Result<Vec<Pane>> {
        let (space, tab) = self.tab_index(id)?;
        let tab = self.spaces[space].tabs.remove(tab);
        if self.spaces[space].tabs.is_empty() && is_empty_tab(&tab) {
            self.spaces.remove(space);
        } else {
            self.fill_space(space);
        }
        self.changed();
        Ok(tab.panes)
    }

    /// A space always has a tab.
    fn fill_space(&mut self, space: usize) {
        if self.spaces[space].tabs.is_empty() {
            let (tab, _) = self.new_tab(PaneContent::Empty);
            self.spaces[space].tabs.push(tab);
        }
    }

    pub(crate) fn move_tab(&mut self, id: TabId, index: usize) -> Result<()> {
        let (space, from) = self.tab_index(id)?;
        let tabs = &mut self.spaces[space].tabs;
        let tab = tabs.remove(from);
        tabs.insert(index.min(tabs.len()), tab);
        self.changed();
        Ok(())
    }

    /// Returns the pane. Closing a tab's last pane closes the tab, as [`Self::close_tab`] does.
    pub(crate) fn close_pane(&mut self, id: PaneId) -> Result<Pane> {
        let (space, tab, _) = self.pane_index(id)?;
        let tab = &self.spaces[space].tabs[tab];
        if tab.panes.len() == 1 {
            let mut panes = self.close_tab(tab.id)?;
            return panes.pop().context("the tab had no pane");
        }
        let pane = self.take_pane(id)?;
        self.changed();
        Ok(pane)
    }

    pub(crate) fn rename_pane(&mut self, id: PaneId, name: Option<String>) -> Result<()> {
        let (space, tab, pane) = self.pane_index(id)?;
        self.spaces[space].tabs[tab].panes[pane].name = clean_name(name);
        self.changed();
        Ok(())
    }

    pub(crate) fn set_split_ratio(&mut self, id: TabId, path: &[bool], ratio: f32) -> Result<()> {
        anyhow::ensure!(ratio.is_finite(), "the ratio isn't a number");
        let (space, tab) = self.tab_index(id)?;
        let tab = &mut self.spaces[space].tabs[tab];
        let mut layout = TileLayout::from_saved(tab.root.clone(), PaneId(0));
        anyhow::ensure!(layout.set_ratio_at(path, ratio), "there's no split there");
        let root = layout.into_root();
        if root != tab.root {
            tab.root = root;
            self.changed();
        }
        Ok(())
    }

    /// Returns what the pane held before.
    pub(crate) fn set_pane_content(
        &mut self,
        id: PaneId,
        content: PaneContent,
    ) -> Result<PaneContent> {
        let (space, tab, pane) = self.pane_index(id)?;
        let pane = &mut self.spaces[space].tabs[tab].panes[pane];
        pane.clear_runtime();
        let previous = std::mem::replace(&mut pane.content, content);
        self.changed();
        Ok(previous)
    }

    /// Closes the panes showing threads that no longer exist, or their changes or
    /// terminals, returning them.
    pub(crate) fn close_thread_panes(&mut self, exists: impl Fn(ThreadId) -> bool) -> Vec<Pane> {
        let gone: Vec<PaneId> = self
            .panes()
            .filter(|(_, pane)| match &pane.content {
                PaneContent::Thread(thread_id) => !exists(*thread_id),
                PaneContent::Changes(changes) => {
                    changes.machine.is_none() && !exists(changes.thread)
                }
                PaneContent::DrawerTerminal(terminal) => {
                    terminal.machine.is_none() && !exists(terminal.thread)
                }
                _ => false,
            })
            .map(|(_, pane)| pane.id)
            .collect();
        gone.into_iter()
            .filter_map(|pane| self.close_pane(pane).log_err())
            .collect()
    }

    /// Runtime state: not saved, but sent to clients.
    pub(crate) fn set_git(&mut self, id: SpaceId, git: Option<SpaceGit>) {
        let Some(space) = self.spaces.iter_mut().find(|space| space.id == id) else {
            return;
        };
        if space.git != git {
            space.git = git;
            self.revision += 1;
        }
    }

    /// Runtime state: not saved, but sent to clients.
    pub(crate) fn set_current(&mut self, id: SpaceId, current: Option<SpaceFolder>) {
        let Some(space) = self.spaces.iter_mut().find(|space| space.id == id) else {
            return;
        };
        if space.current != current {
            space.current = current;
            self.revision += 1;
        }
    }

    /// Runtime state: not saved, but sent to clients.
    pub(crate) fn set_pane_agent(&mut self, id: PaneId, agent: Option<PaneAgent>) {
        let Ok((space, tab, pane)) = self.pane_index(id) else {
            return;
        };
        let pane = &mut self.spaces[space].tabs[tab].panes[pane];
        if pane.agent != agent {
            pane.agent = agent;
            self.revision += 1;
        }
    }

    /// Runtime state: not saved, but sent to clients.
    pub(crate) fn set_pane_folder(&mut self, id: PaneId, folder: Option<SpaceFolder>) {
        let Ok((space, tab, pane)) = self.pane_index(id) else {
            return;
        };
        let pane = &mut self.spaces[space].tabs[tab].panes[pane];
        if pane.folder != folder {
            pane.folder = folder;
            self.revision += 1;
        }
    }

    /// Runtime state: not saved, but sent to clients.
    pub(crate) fn set_pane_program(
        &mut self,
        id: PaneId,
        program: Option<String>,
        command_line: Option<String>,
    ) {
        let Ok((space, tab, pane)) = self.pane_index(id) else {
            return;
        };
        let pane = &mut self.spaces[space].tabs[tab].panes[pane];
        if pane.program != program || pane.command_line != command_line {
            pane.program = program;
            pane.command_line = command_line;
            self.revision += 1;
        }
    }

    fn new_tab(&mut self, content: PaneContent) -> (Tab, PaneId) {
        let tab = TabId(self.allocate_id());
        let pane = PaneId(self.allocate_id());
        (
            Tab {
                id: tab,
                name: None,
                root: Node::Pane(pane),
                panes: vec![Pane::new(pane, content)],
            },
            pane,
        )
    }

    fn allocate_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn space_index(&self, id: SpaceId) -> Result<usize> {
        self.spaces
            .iter()
            .position(|space| space.id == id)
            .context("no such workspace")
    }

    fn space_mut(&mut self, id: SpaceId) -> Result<&mut Space> {
        let index = self.space_index(id)?;
        Ok(&mut self.spaces[index])
    }

    fn tab_index(&self, id: TabId) -> Result<(usize, usize)> {
        self.spaces
            .iter()
            .enumerate()
            .find_map(|(space_index, space)| {
                space
                    .tabs
                    .iter()
                    .position(|tab| tab.id == id)
                    .map(|tab_index| (space_index, tab_index))
            })
            .ok_or_else(|| anyhow!("no such tab"))
    }

    fn pane_index(&self, id: PaneId) -> Result<(usize, usize, usize)> {
        self.spaces
            .iter()
            .enumerate()
            .find_map(|(space_index, space)| {
                space.tabs.iter().enumerate().find_map(|(tab_index, tab)| {
                    tab.panes
                        .iter()
                        .position(|pane| pane.id == id)
                        .map(|pane_index| (space_index, tab_index, pane_index))
                })
            })
            .ok_or_else(|| anyhow!("no such pane"))
    }

    /// Writes the spaces now, and returns once they're written.
    #[cfg(unix)]
    pub(crate) fn flush_saves(&self) {
        if let Some(saver) = &self.saver {
            saver.flush();
        }
    }

    /// Stops writing the spaces: another process owns them now.
    #[cfg(unix)]
    pub(crate) fn stop_saving(&mut self) {
        if let Some(saver) = self.saver.take() {
            saver.discard();
        }
    }

    fn changed(&mut self) {
        self.revision += 1;
        let Some(saver) = &self.saver else {
            return;
        };
        let mut spaces = self.spaces.clone();
        for space in &mut spaces {
            space.git = None;
            space.current = None;
            for pane in space.tabs.iter_mut().flat_map(|tab| &mut tab.panes) {
                pane.clear_runtime();
            }
        }
        saver.save(SavedSpaces {
            next_id: self.next_id,
            spaces,
        });
    }
}

fn is_empty_tab(tab: &Tab) -> bool {
    tab.panes
        .iter()
        .all(|pane| pane.content == PaneContent::Empty)
}

fn clean_name(name: Option<String>) -> Option<String> {
    name.map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
}

/// The folder's branch and how far it is from its upstream, as herdr shows them.
pub(crate) async fn space_git(folder: &Path) -> Option<SpaceGit> {
    let checkouts = folder_git::checkouts(folder).await?;
    let branch = crate::git::checked_out_branch(folder).await;
    let (ahead, behind) = crate::git::git(
        folder,
        &["rev-list", "--left-right", "--count", "HEAD...@{upstream}"],
        &[],
    )
    .await
    .ok()
    .and_then(|counts| parse_ahead_behind(&counts))
    .unwrap_or_default();
    let upstream = crate::git::upstream(folder).await;
    let changed_files = crate::git::git(folder, &["status", "--porcelain"], &NO_LOCKS)
        .await
        .map(|status| status.lines().count() as u32)
        .unwrap_or_default();
    let (added, removed) = crate::git::git(folder, &["diff", "HEAD", "--numstat"], &NO_LOCKS)
        .await
        .map(|numstat| sum_numstat(&numstat))
        .unwrap_or_default();
    let last_commit = crate::git::git(folder, &["log", "-1", "--format=%ct%x00%s"], &[])
        .await
        .ok()
        .and_then(|log| {
            let (time, subject) = log.trim_end().split_once('\0')?;
            Some(SpaceCommit {
                subject: subject.to_string(),
                time: time.parse().ok()?,
            })
        });
    Some(SpaceGit {
        branch,
        ahead,
        behind,
        repository: checkouts.repository(),
        checkout: Some(checkouts.checkout),
        main_checkout: Some(checkouts.main_checkout),
        upstream,
        changes: SpaceChanges {
            files: changed_files,
            added,
            removed,
        },
        last_commit,
    })
}

/// Lines added and removed in `git diff --numstat`; binary files count none.
pub(crate) fn sum_numstat(numstat: &str) -> (u32, u32) {
    numstat.lines().fold((0, 0), |(added, removed), line| {
        let mut columns = line.split('\t');
        let count = |column: Option<&str>| column.and_then(|count| count.parse::<u32>().ok());
        (
            added + count(columns.next()).unwrap_or_default(),
            removed + count(columns.next()).unwrap_or_default(),
        )
    })
}

/// The folder most tabs are in. When tabs are split evenly, the earliest tab's wins.
pub(crate) fn majority_folder(tab_folders: &[PathBuf]) -> Option<&PathBuf> {
    let mut best: Option<(&PathBuf, usize)> = None;
    for folder in tab_folders {
        let count = tab_folders.iter().filter(|other| *other == folder).count();
        if best.is_none_or(|(_, best_count)| count > best_count) {
            best = Some((folder, count));
        }
    }
    best.map(|(folder, _)| folder)
}

pub(crate) fn parse_ahead_behind(output: &str) -> Option<(u32, u32)> {
    let mut counts = output.split_whitespace();
    let ahead = counts.next()?.parse().ok()?;
    let behind = counts.next()?.parse().ok()?;
    Some((ahead, behind))
}

#[cfg(test)]
mod tests;
