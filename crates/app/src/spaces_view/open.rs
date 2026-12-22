//! Opening something in a pane (`design/small-and-wide`, topic 22 C): a pane that holds it
//! already gets the focus, wherever it is; else the pane in focus takes it if it's empty, or
//! it gets a tab of its own after the one on screen, which leaves the panes there untouched.

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use agentz_protocol::diff::DiffScope;
use agentz_protocol::spaces::{PaneContent, PanePlace, SpaceRequest};
use collections::HashSet;
use gpui::{App, Context, Window};
use projects::{ProjectId, ThreadId};
use ui::prelude::*;

use super::items::PaneItem;
use super::pane_views::PaneView;
use super::requests::running_program;
use super::{PaneKey, SpaceKey, SpacesView};
use crate::agent_view::ComposerDraft;
use crate::app_settings::AppSettingsStore;
use crate::machines::{MachineId, ThreadKey, project_at};

/// What to do with something once its pane shows it.
#[derive(Clone)]
pub(crate) enum AfterOpen {
    /// Mentions a file's lines in the thread's composer.
    Mention {
        path: PathBuf,
        lines: RangeInclusive<usize>,
        text: String,
    },
    /// Finds a message of the thread's that a search matched.
    Find { entry: usize, query: SharedString },
    /// Puts what was typed elsewhere in the thread's composer.
    Draft(ComposerDraft),
    /// Shows a file's line, counted from 1.
    Line(u32),
    /// Which changes to show.
    Scope(DiffScope),
}

impl SpacesView {
    /// The setting that makes every pane a set of tabs (Settings › Appearance › Tabs in Panes).
    pub(super) fn has_tabs_in_panes(cx: &App) -> bool {
        AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .tabs_in_panes
    }

    /// Whether every pane is a set of tabs here: a phone has no room for them.
    pub(super) fn tabs_in_panes(&self, cx: &App) -> bool {
        !self.is_phone && Self::has_tabs_in_panes(cx)
    }

    /// Focuses the pane that holds `item`, or opens it.
    pub(crate) fn open_item(
        &mut self,
        item: PaneItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.pane_with(&item, cx) {
            self.focus_pane(pane, window, cx);
            return;
        }
        if let Some(space) = self.space_for(&item, cx) {
            self.open_in_space(space, &item, window, cx);
        } else {
            self.open_in_new_space(&item, window, cx);
        }
    }

    /// Opens `item`, then acts on it once it shows.
    pub(crate) fn open_item_then(
        &mut self,
        item: PaneItem,
        then: AfterOpen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.after_open = Some((item.clone(), then));
        self.open_item(item, window, cx);
    }

    pub(super) fn open_file(
        &mut self,
        machine: MachineId,
        thread: Option<ThreadId>,
        path: &Path,
        line: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let item = PaneItem::file(machine, thread, path);
        // Opened again, it shows the file as it is now.
        if let Some(pane) = self.pane_with(&item, cx)
            && let Some(open) = self.panes.get(&pane)
            && let PaneView::File(viewer) = &open.view
        {
            viewer.update(cx, |viewer, cx| viewer.reload(cx));
        }
        match line {
            Some(line) => self.open_item_then(item, AfterOpen::Line(line), window, cx),
            None => self.open_item(item, window, cx),
        }
    }

    /// Opens `item` in a pane of its own at `at`, on the workspace's machine.
    pub(super) fn open_at(
        &mut self,
        machine: MachineId,
        item: &PaneItem,
        at: PanePlace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(content) = self.machines.read(cx).pane_content(machine, item, cx) else {
            log::error!("the machine of what's opened never connected");
            return;
        };
        self.request(machine, SpaceRequest::OpenPane { content, at }, window, cx);
    }

    /// Shows `item` in a pane, in place of what it showed. A program still running there is
    /// asked about, as closing the pane does.
    pub(crate) fn show_item_in_pane(
        &mut self,
        pane: PaneKey,
        item: &PaneItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(content) = self.machines.read(cx).pane_content(pane.machine, item, cx) else {
            return;
        };
        let running = self
            .find_pane(pane, cx)
            .and_then(|(_, _, pane)| running_program(&pane));
        match running {
            None => self.set_content(pane, content, window, cx),
            Some(program) => self.confirm_close(
                format!("Close “{program}”?"),
                "It's still running, and opening something in its place ends it.".to_string(),
                move |this, window, cx| this.set_content(pane, content, window, cx),
                window,
                cx,
            ),
        }
    }

    /// The pane that holds `item`: on screen, else in the workspace on screen, else anywhere.
    pub(crate) fn pane_with(&self, item: &PaneItem, cx: &App) -> Option<PaneKey> {
        let visible = self.visible_tab(cx);
        let shown_tab = visible.as_ref().map(|(_, _, tab)| *tab);
        let shown_space = visible.map(|(space, _, _)| space);
        let machines = self.machines.read(cx);
        let mut found: Option<(u8, PaneKey)> = None;
        for (machine, space) in self.all_spaces(cx) {
            let is_shown_space = shown_space
                == Some(SpaceKey {
                    machine,
                    space: space.id,
                });
            for tab in &space.tabs {
                let rank = match shown_tab {
                    Some(shown) if shown.machine == machine && shown.tab == tab.id => 2,
                    _ if is_shown_space => 1,
                    _ => 0,
                };
                for pane in &tab.panes {
                    if found.is_none_or(|(best, _)| rank > best)
                        && machines
                            .pane_item(machine, &pane.content, cx)
                            .is_some_and(|held| held.is_same(item))
                    {
                        found = Some((
                            rank,
                            PaneKey {
                                machine,
                                pane: pane.id,
                            },
                        ));
                    }
                }
            }
        }
        found.map(|(_, pane)| pane)
    }

    /// The workspace `item` opens in: the one on screen, or while its machine is offline one
    /// on the item's.
    fn space_for(&self, item: &PaneItem, cx: &App) -> Option<SpaceKey> {
        let machines = self.machines.read(cx);
        let takes = |machine: MachineId| {
            machines.is_online(machine, cx) && machines.pane_content(machine, item, cx).is_some()
        };
        self.active_space
            .filter(|key| takes(key.machine) && self.space(*key, cx).is_some())
            .or_else(|| {
                let own = item.machine()?;
                self.all_spaces(cx)
                    .into_iter()
                    .find(|(machine, _)| *machine == own && takes(own))
                    .map(|(machine, space)| SpaceKey {
                        machine,
                        space: space.id,
                    })
            })
    }

    fn open_in_space(
        &mut self,
        key: SpaceKey,
        item: &PaneItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(space) = self.space(key, cx) else {
            return;
        };
        let tab = self
            .active_tab_of(key, &space)
            .and_then(|id| space.tabs.iter().position(|tab| tab.id == id));
        let focused = tab.and_then(|index| {
            self.focused_in(key.machine, &space.tabs[index])
                .and_then(|pane| space.tabs[index].pane(pane))
        });
        match focused {
            Some(pane) if pane.content == PaneContent::Empty => {
                let pane = PaneKey {
                    machine: key.machine,
                    pane: pane.id,
                };
                self.show_item_in_pane(pane, item, window, cx);
            }
            Some(pane) if self.tabs_in_panes(cx) => {
                let at = self.place_after(key.machine, pane.id, cx);
                self.open_at(key.machine, item, at, window, cx);
            }
            _ => {
                let at = PanePlace::Tab {
                    space: key.space,
                    index: tab.map(|index| index + 1),
                };
                self.open_at(key.machine, item, at, window, cx);
            }
        }
    }

    /// Right after `pane` among the tabs where it is.
    pub(super) fn place_after(
        &self,
        machine: MachineId,
        pane: agentz_protocol::layout::PaneId,
        cx: &App,
    ) -> PanePlace {
        let index =
            self.find_pane(PaneKey { machine, pane }, cx)
                .and_then(|(space, tab, state)| {
                    let tab = space.tabs.iter().find(|candidate| candidate.id == tab)?;
                    tab.sharing(state.place())
                        .position(|sharing| sharing.id == pane)
                });
        PanePlace::With {
            target: pane,
            index: index.map(|index| index + 1),
        }
    }

    /// With no workspace to open it in, `item` makes one, in its thread's project or folder.
    fn open_in_new_space(&mut self, item: &PaneItem, window: &mut Window, cx: &mut Context<Self>) {
        let machine = item.machine().unwrap_or(MachineId::Local);
        let Some(content) = self.machines.read(cx).pane_content(machine, item, cx) else {
            return;
        };
        let (folder, project_id) = self.folder_for(machine, item, cx);
        self.request(
            machine,
            SpaceRequest::CreateSpace {
                folder,
                project_id,
                content,
            },
            window,
            cx,
        );
    }

    /// Where a workspace made for `item` is: its thread's project, else the folder it works in,
    /// else the home folder. A chat's own folder is never shown.
    fn folder_for(
        &self,
        machine: MachineId,
        item: &PaneItem,
        cx: &App,
    ) -> (PathBuf, Option<ProjectId>) {
        let home = PathBuf::from("~");
        let Some(store) = self.machines.read(cx).projects(machine, cx) else {
            return (home, None);
        };
        let store = store.read(cx);
        let folder = match item {
            PaneItem::File { path, .. } => project_at(store.projects(), path)
                .map(|project| project.path.clone())
                .or_else(|| path.parent().map(Path::to_path_buf)),
            _ => item
                .thread()
                .filter(|key| {
                    store
                        .thread(key.thread)
                        .is_some_and(|thread| !thread.is_chat())
                })
                .and_then(|key| store.thread_folder(key.thread)),
        };
        let Some(folder) = folder else {
            return (home, None);
        };
        match project_at(store.projects(), &folder) {
            // In the project's own folder: the thread's may be a copy that goes with it.
            Some(project) => (project.path.clone(), Some(project.id)),
            None => (folder, None),
        }
    }

    /// Puts `content` in a pane and focuses it there.
    pub(super) fn set_content(
        &mut self,
        pane: PaneKey,
        content: PaneContent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.request(
            pane.machine,
            SpaceRequest::SetPaneContent {
                pane: pane.pane,
                content,
            },
            window,
            cx,
        );
        // Its view takes the focus from the one there once the server has changed it.
        self.focus_pane(pane, window, cx);
    }

    /// Acts on what was just opened, once its pane has its view.
    pub(super) fn finish_opening(
        &mut self,
        pane: PaneKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.panes.get(&pane) else {
            return;
        };
        let Some((_, then)) = self
            .after_open
            .take_if(|(item, _)| item.is_same(&open.item))
        else {
            return;
        };
        match (&open.view, then) {
            (PaneView::Agent(view), AfterOpen::Mention { path, lines, text }) => {
                view.update(cx, |view, cx| {
                    view.mention_lines(&path, lines, &text, window, cx)
                });
            }
            (PaneView::Agent(view), AfterOpen::Find { entry, query }) => {
                view.update(cx, |view, cx| {
                    view.find_at_message(query, entry, window, cx)
                });
            }
            (PaneView::Agent(view), AfterOpen::Draft(draft)) => {
                view.update(cx, |view, cx| view.take_draft(draft, cx));
            }
            (PaneView::File(view), AfterOpen::Line(line)) => {
                view.update(cx, |view, cx| view.go_to_line(line as usize, cx));
            }
            (PaneView::Changes(view), AfterOpen::Scope(scope)) => {
                view.update(cx, |view, cx| view.set_scope(scope, cx));
            }
            _ => {}
        }
    }

    /// The threads with a pane, in any workspace.
    pub(crate) fn threads_in_panes(&self, cx: &App) -> HashSet<ThreadKey> {
        let machines = self.machines.read(cx);
        self.all_spaces(cx)
            .iter()
            .flat_map(|(machine, space)| {
                space
                    .tabs
                    .iter()
                    .flat_map(|tab| &tab.panes)
                    .map(|pane| (*machine, &pane.content))
            })
            .filter_map(
                |(machine, content)| match machines.pane_item(machine, content, cx) {
                    Some(PaneItem::Thread(thread)) => Some(thread),
                    _ => None,
                },
            )
            .collect()
    }

    /// What the pane in focus holds.
    pub(crate) fn focused_item(&self, cx: &App) -> Option<PaneItem> {
        let key = self.focused_pane(cx)?;
        let (_, _, pane) = self.find_pane(key, cx)?;
        self.item_of(key.machine, &pane, cx)
    }

    /// The thread of the pane in focus: its own, or the one its file or changes are of.
    pub(crate) fn focused_thread(&self, cx: &App) -> Option<ThreadKey> {
        self.focused_item(cx)?.thread()
    }
}
