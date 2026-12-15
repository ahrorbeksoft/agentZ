//! The Workspaces actions that keys and the command palette run, renaming a tab or workspace
//! in place, saved layouts, and the places Go To lists.

use agentz_protocol::layout::{Direction, NavDirection, Rect, TileLayout, find_in_direction};
use agentz_protocol::spaces::{LayoutNode, SpaceRequest};
use collections::HashSet;
use gpui::{AnyElement, App, Context, Focusable, Window};
use ui::prelude::*;

use super::requests::pane_command;
use super::sidebar::{SpaceEntry, row_label, space_entries, worktree_source};
use super::tabs::tab_label;
use super::{
    ActivateTab, ClosePane, CloseTab, CloseWorkspace, NewTab, NewWorkspace, NextTab, PaneKey,
    PreviousTab, RENAME_KEY_CONTEXT, RenameTab, RenameTarget, RenameWorkspace, SaveLayout,
    SpaceKey, SpacesView, SpacesViewEvent, SplitDown, SplitRight, TabKey, ToggleZoom,
};
use crate::app_settings::AppSettingsStore;
use crate::go_to_picker::{Place, PlaceEntry, PlaceIcon};
use crate::machines::{ProjectKey, project_at};
use crate::save_layout_modal::LayoutPane;
use crate::worktree_modal::WorktreeModalMode;

/// The area panes are laid out in to find their neighbors. Only the proportions matter.
const NAVIGATION_AREA: Rect = Rect::new(0, 0, 10_000, 10_000);

impl SpacesView {
    pub(super) fn start_renaming(
        &mut self,
        target: RenameTarget,
        name: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_renaming(true, cx);
        self.rename_original = name.clone();
        self.rename_input.update(cx, |input, cx| {
            input.set_text(name, cx);
            input.select_all_text(cx);
        });
        self.renaming = Some(target);
        let focus_handle = self.rename_input.focus_handle(cx);
        window.focus(&focus_handle, cx);
        // Clicking elsewhere keeps the name, as in the Threads sidebar.
        self._rename_blur = Some(cx.on_blur(&focus_handle, window, |this, _, cx| {
            this.finish_renaming(true, cx)
        }));
        cx.notify();
    }

    /// An empty name names the workspace after its folder again, and the tab after what runs
    /// in it.
    fn finish_renaming(&mut self, keep: bool, cx: &mut Context<Self>) {
        let Some(target) = self.renaming.take() else {
            return;
        };
        self._rename_blur = None;
        let text = self.rename_input.read(cx).text().clone();
        if keep && let Some(name) = renamed_to(&self.rename_original, &text) {
            let (machine, request) = match target {
                RenameTarget::Space(key) => (
                    key.machine,
                    SpaceRequest::RenameSpace {
                        space: key.space,
                        name,
                    },
                ),
                RenameTarget::Tab(key) => {
                    (key.machine, SpaceRequest::RenameTab { tab: key.tab, name })
                }
            };
            self.send(machine, request, cx);
        }
        cx.notify();
    }

    pub(super) fn render_rename_input(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .min_w_0()
            .key_context(RENAME_KEY_CONTEXT)
            .on_action(cx.listener(|this, _: &menu::Confirm, window, cx| {
                this.finish_renaming(true, cx);
                this.focus_active(window, cx);
            }))
            .on_action(cx.listener(|this, _: &menu::Cancel, window, cx| {
                this.finish_renaming(false, cx);
                this.focus_active(window, cx);
            }))
            .child(self.rename_input.clone())
            .into_any_element()
    }

    // Keyboard actions, on the focused pane.

    pub(super) fn new_workspace(
        &mut self,
        _: &NewWorkspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.new_space_handle.toggle(window, cx);
    }

    pub(super) fn new_tab(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        match self.active_space {
            Some(space) => self.new_tab_in(space, window, cx),
            None => self.new_space_handle.show(window, cx),
        }
    }

    fn cycle_tab(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((space_key, space, tab)) = self.visible_tab(cx) else {
            return;
        };
        let Some(index) = space
            .tabs
            .iter()
            .position(|candidate| candidate.id == tab.tab)
        else {
            return;
        };
        let count = space.tabs.len();
        let next = if forward {
            (index + 1) % count
        } else {
            (index + count - 1) % count
        };
        self.activate_tab(
            TabKey {
                machine: space_key.machine,
                tab: space.tabs[next].id,
            },
            window,
            cx,
        );
    }

    pub(super) fn activate_tab_at(
        &mut self,
        action: &ActivateTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((space_key, space, _)) = self.visible_tab(cx) else {
            return;
        };
        let Some(tab) = action
            .0
            .checked_sub(1)
            .and_then(|index| space.tabs.get(index))
        else {
            return;
        };
        let tab = TabKey {
            machine: space_key.machine,
            tab: tab.id,
        };
        self.activate_tab(tab, window, cx);
    }

    pub(super) fn next_tab(&mut self, _: &NextTab, window: &mut Window, cx: &mut Context<Self>) {
        self.cycle_tab(true, window, cx);
    }

    pub(super) fn previous_tab(
        &mut self,
        _: &PreviousTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cycle_tab(false, window, cx);
    }

    pub(super) fn split_right(
        &mut self,
        _: &SplitRight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.focused_pane(cx) {
            self.split(pane, Direction::Horizontal, window, cx);
        }
    }

    pub(super) fn split_down(
        &mut self,
        _: &SplitDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.focused_pane(cx) {
            self.split(pane, Direction::Vertical, window, cx);
        }
    }

    pub(super) fn close_focused_pane(
        &mut self,
        _: &ClosePane,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.focused_pane(cx) {
            self.close_pane(pane, window, cx);
        }
    }

    pub(super) fn toggle_zoom(
        &mut self,
        _: &ToggleZoom,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.focused_pane(cx) {
            self.toggle_zoom_of(pane, window, cx);
        }
    }

    pub(super) fn rename_visible_tab(
        &mut self,
        _: &RenameTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, space, tab)) = self.visible_tab(cx) else {
            return;
        };
        if let Some(index) = space.tabs.iter().position(|other| other.id == tab.tab) {
            let name = tab_label(&space.tabs[index], index).into();
            self.start_renaming(RenameTarget::Tab(tab), name, window, cx);
        }
    }

    pub(super) fn close_visible_tab(
        &mut self,
        _: &CloseTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((_, _, tab)) = self.visible_tab(cx) {
            self.close_tab(tab, window, cx);
        }
    }

    pub(super) fn save_visible_tab_layout(
        &mut self,
        _: &SaveLayout,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((_, _, tab)) = self.visible_tab(cx) {
            self.save_layout_of(tab, cx);
        }
    }

    /// Asks for a name and which panes run their command again, then keeps the tab's layout.
    pub(super) fn save_layout_of(&mut self, key: TabKey, cx: &mut Context<Self>) {
        let Some(client) = self.machines.read(cx).client(key.machine, cx) else {
            return;
        };
        let Some(tab) = client
            .read(cx)
            .spaces()
            .tab(key.tab)
            .map(|(_, tab)| tab.clone())
        else {
            return;
        };
        let panes = TileLayout::from_saved(tab.root.clone(), tab.root.first_pane())
            .pane_ids()
            .into_iter()
            .filter_map(|id| {
                let pane = tab.pane(id)?;
                let (icon, title, _) = self.pane_title(
                    PaneKey {
                        machine: key.machine,
                        pane: id,
                    },
                    pane,
                    Color::Muted,
                    cx,
                );
                Some(LayoutPane {
                    id,
                    icon,
                    title,
                    command: pane_command(pane),
                })
            })
            .collect();
        cx.emit(SpacesViewEvent::SaveLayout {
            root: tab.root,
            panes,
            name: tab.name,
        });
    }

    /// A tab split as the layout is, in the workspace's folder, running its commands.
    pub(super) fn open_layout(
        &mut self,
        space: SpaceKey,
        layout: LayoutNode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.request(
            space.machine,
            SpaceRequest::CreateTabFromLayout {
                space: space.space,
                layout,
            },
            window,
            cx,
        );
    }

    pub(super) fn delete_layout(name: &str, cx: &mut App) {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| settings.saved_layouts.retain(|layout| layout.name != name),
                cx,
            )
        });
    }

    pub(super) fn rename_active_space(
        &mut self,
        _: &RenameWorkspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.active_space else {
            return;
        };
        // Named as its row is, in a worktree group or not.
        let entry = self
            .listed_spaces(cx)
            .into_iter()
            .find(|entry| entry.machine == key.machine && entry.space.id == key.space);
        if let Some(entry) = entry {
            let name = row_label(&entry).into();
            self.start_renaming(RenameTarget::Space(key), name, window, cx);
        }
    }

    pub(super) fn close_active_space(
        &mut self,
        _: &CloseWorkspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(key) = self.active_space {
            self.close_space(key, window, cx);
        }
    }

    pub(super) fn worktree_of_active_space(&self, mode: WorktreeModalMode, cx: &mut Context<Self>) {
        let Some(key) = self.active_space else {
            return;
        };
        if let Some((folder, name)) = self.space(key, cx).as_ref().and_then(worktree_source) {
            cx.emit(SpacesViewEvent::Worktree {
                machine: key.machine,
                folder,
                name,
                mode,
            });
        }
    }

    /// Every workspace, with its worktrees under their group's parent and none folded, as the
    /// sidebar lists them.
    fn listed_spaces(&self, cx: &App) -> Vec<SpaceEntry> {
        space_entries(
            self.all_spaces(cx),
            |machine, space| self.group_membership(machine, space, cx),
            &HashSet::default(),
            None,
        )
    }

    /// The workspaces, their tabs and their panes, for Go To.
    pub(crate) fn places(&self, cx: &App) -> Vec<PlaceEntry> {
        let machines = self.machines.read(cx);
        let has_remotes = machines.has_remotes();
        let mut spaces = Vec::new();
        let mut tabs = Vec::new();
        let mut panes = Vec::new();
        for entry in self.listed_spaces(cx) {
            let (machine, space) = (entry.machine, &entry.space);
            let name = row_label(&entry);
            let mut detail = space
                .git
                .as_ref()
                .and_then(|git| git.branch.clone())
                .or_else(|| {
                    space
                        .current
                        .as_ref()
                        .map(|current| current.display_path.clone())
                })
                .unwrap_or_else(|| space.folder.to_string_lossy().into_owned());
            if has_remotes {
                detail = format!("{} · {detail}", machines.label(machine, cx));
            }
            let project = machines.projects(machine, cx).and_then(|store| {
                project_at(store.read(cx).projects(), space.current_folder())
                    .map(|project| project.id)
            });
            spaces.push(PlaceEntry {
                place: Place::Space(SpaceKey {
                    machine,
                    space: space.id,
                }),
                icon: match project {
                    Some(project) => PlaceIcon::Project(ProjectKey { machine, project }),
                    None => PlaceIcon::Icon(Icon::new(IconName::Folder).color(Color::Muted).into()),
                },
                label: name.clone().into(),
                detail: detail.into(),
                section: "Workspaces".into(),
            });
            for (index, tab) in space.tabs.iter().enumerate() {
                let tab_name = tab_label(tab, index);
                tabs.push(PlaceEntry {
                    place: Place::Tab(TabKey {
                        machine,
                        tab: tab.id,
                    }),
                    icon: PlaceIcon::Icon(Icon::new(IconName::Tab).color(Color::Muted).into()),
                    label: tab_name.clone().into(),
                    detail: name.clone().into(),
                    section: "Tabs".into(),
                });
                for pane in &tab.panes {
                    let key = PaneKey {
                        machine,
                        pane: pane.id,
                    };
                    let (icon, title, _) = self.pane_title(key, pane, Color::Muted, cx);
                    panes.push(PlaceEntry {
                        place: Place::Pane(key),
                        icon: PlaceIcon::Icon(icon),
                        label: title,
                        detail: format!("{name} › {tab_name}").into(),
                        section: "Panes".into(),
                    });
                }
            }
        }
        spaces.extend(tabs);
        spaces.extend(panes);
        spaces
    }

    pub(super) fn activate_pane_in(
        &mut self,
        nav: NavDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, _, tab)) = self.visible_tab(cx) else {
            return;
        };
        if self.zoomed.contains(&tab) {
            return;
        }
        let Some(layout) = self.layouts.get(&tab) else {
            return;
        };
        let panes = layout.panes(NAVIGATION_AREA);
        let target = panes
            .iter()
            .find(|pane| pane.is_focused)
            .and_then(|focused| find_in_direction(focused, nav, &panes));
        if let Some(pane) = target {
            self.focus_pane(
                PaneKey {
                    machine: tab.machine,
                    pane,
                },
                window,
                cx,
            );
        }
    }
}

/// The name a rename sets, `None` inside for the automatic one again. A name left as it
/// started changes nothing, so an automatic name keeps following its folder.
pub(super) fn renamed_to(original: &str, text: &str) -> Option<Option<String>> {
    let name = text.trim();
    if name == original.trim() {
        return None;
    }
    Some((!name.is_empty()).then(|| name.to_string()))
}
