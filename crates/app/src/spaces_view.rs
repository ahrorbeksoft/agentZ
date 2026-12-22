//! The Workspaces view, herdr's: workspaces in a sidebar, each with tabs of split panes holding
//! terminals and threads. The server keeps the workspaces, their tabs and pane trees
//! (`agentz_protocol::spaces`); which tab shows, which pane has focus, and zoom are this
//! window's, as herdr keeps them per client. In code they're spaces, since a thread's
//! workspace is its checkout.

mod actions;
mod agents;
mod pane_drag;
pub(crate) use pane_drag::pane_drop_edge;
mod panes;
mod requests;
mod sidebar;
mod space_details;
mod space_drag;
mod space_row;
mod tab_drag;
mod tabs;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::time::Duration;

use agentz_protocol::agents::AgentId;
use agentz_protocol::layout::{NavDirection, Node, PaneId, TileLayout};
use agentz_protocol::spaces::{Pane, PaneContent, Space, SpaceId, SpaceRequest, TabId};
use collections::{HashMap, HashSet};
use gpui::{
    Action, App, Context, ElementId, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    MouseButton, ScrollHandle, Subscription, Task, Window, actions,
};
use text_input::{TextInput, TextInputEvent};
use ui::{PopoverMenu, PopoverMenuHandle, prelude::*};

use crate::agent_view::{AgentView, ComposerDraft};
use crate::app_settings::AppSettingsStore;
use crate::confirm_dialog::ConfirmRequest;
use crate::followed_tab::FollowedTab;
use crate::machines::{MachineId, Machines, ProjectKey, ThreadKey};
use crate::new_space_picker::NewSpacePicker;
use crate::save_layout_modal::LayoutPane;
use crate::terminal_entity;
use crate::terminal_view::TerminalView;
use crate::touch_pan::TouchPan;
use crate::worktree_modal::WorktreeModalMode;

use pane_drag::{DroppedPaneTree, PaneDrag, same_shape};
use panes::{DraggedSplit, SplitOverride};
use sidebar::{GroupKey, worktree_source};
use space_drag::{DraggedSpace, DroppedSpaceOrder, SpaceDrag};
use tab_drag::{DraggedTab, DroppedTabOrder, TabDrag};

pub(crate) use tabs::tab_label;

pub(crate) const KEY_CONTEXT: &str = "Workspaces";
const RENAME_KEY_CONTEXT: &str = "WorkspacesRename";
pub(crate) const SEARCH_KEY_CONTEXT: &str = "WorkspacesSearch";

actions!(
    workspaces,
    [
        /// Opens the picker for a new workspace.
        NewWorkspace,
        /// Opens a tab with a shell in the workspace.
        NewTab,
        /// Shows the workspace's next tab.
        NextTab,
        /// Shows the workspace's previous tab.
        PreviousTab,
        /// Splits the focused pane, with a shell to its right.
        SplitRight,
        /// Splits the focused pane, with a shell below it.
        SplitDown,
        /// Closes the focused pane.
        ClosePane,
        /// Shows the focused pane alone in its tab, or all of the tab's panes again.
        ToggleZoom,
        /// Focuses the pane to the left.
        ActivatePaneLeft,
        /// Focuses the pane to the right.
        ActivatePaneRight,
        /// Focuses the pane above.
        ActivatePaneUp,
        /// Focuses the pane below.
        ActivatePaneDown,
        /// Renames the tab on screen.
        RenameTab,
        /// Closes the tab on screen.
        CloseTab,
        /// Saves the tab on screen as a layout, to open as a tab in any workspace.
        SaveLayout,
        /// Renames the workspace on screen.
        RenameWorkspace,
        /// Closes the workspace on screen.
        CloseWorkspace,
        /// Makes a worktree of the repository the workspace on screen is in.
        NewWorktree,
        /// Opens another checkout of the repository the workspace on screen is in.
        OpenWorktree,
    ]
);

/// Shows the workspace's tab at this position, counting from 1.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = workspaces, no_json)]
pub struct ActivateTab(pub usize);

/// Ghostty's keys for herdr's actions: its Mac keys, which all hold Cmd, and its Linux keys,
/// which hold Ctrl-Shift or Alt. A terminal pane needs none of them.
pub fn init(cx: &mut App) {
    let context = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(RENAME_KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(RENAME_KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(SEARCH_KEY_CONTEXT)),
    ]);
    // Static keystrokes, as `KeyBinding::new` takes.
    let tab_keystrokes = if cx.platform_info().is_mac() {
        cx.bind_keys([
            KeyBinding::new("cmd-shift-n", NewWorkspace, context),
            KeyBinding::new("cmd-t", NewTab, context),
            KeyBinding::new("cmd-}", NextTab, context),
            KeyBinding::new("cmd-{", PreviousTab, context),
            KeyBinding::new("cmd-d", SplitRight, context),
            KeyBinding::new("cmd-shift-d", SplitDown, context),
            KeyBinding::new("cmd-w", ClosePane, context),
            KeyBinding::new("cmd-shift-enter", ToggleZoom, context),
            KeyBinding::new("cmd-alt-left", ActivatePaneLeft, context),
            KeyBinding::new("cmd-alt-right", ActivatePaneRight, context),
            KeyBinding::new("cmd-alt-up", ActivatePaneUp, context),
            KeyBinding::new("cmd-alt-down", ActivatePaneDown, context),
        ]);
        [
            "cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6", "cmd-7", "cmd-8", "cmd-9",
        ]
    } else {
        cx.bind_keys([
            KeyBinding::new("ctrl-shift-n", NewWorkspace, context),
            KeyBinding::new("ctrl-shift-t", NewTab, context),
            KeyBinding::new("ctrl-pagedown", NextTab, context),
            KeyBinding::new("ctrl-pageup", PreviousTab, context),
            KeyBinding::new("ctrl-shift-o", SplitRight, context),
            KeyBinding::new("ctrl-shift-e", SplitDown, context),
            KeyBinding::new("ctrl-shift-w", ClosePane, context),
            KeyBinding::new("ctrl-shift-enter", ToggleZoom, context),
            KeyBinding::new("ctrl-alt-left", ActivatePaneLeft, context),
            KeyBinding::new("ctrl-alt-right", ActivatePaneRight, context),
            KeyBinding::new("ctrl-alt-up", ActivatePaneUp, context),
            KeyBinding::new("ctrl-alt-down", ActivatePaneDown, context),
        ]);
        [
            "alt-1", "alt-2", "alt-3", "alt-4", "alt-5", "alt-6", "alt-7", "alt-8", "alt-9",
        ]
    };
    cx.bind_keys(
        (1..)
            .zip(tab_keystrokes)
            .map(|(tab, keystrokes)| KeyBinding::new(keystrokes, ActivateTab(tab), context)),
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SpaceKey {
    pub machine: MachineId,
    pub space: SpaceId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TabKey {
    pub machine: MachineId,
    pub tab: TabId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PaneKey {
    pub machine: MachineId,
    pub pane: PaneId,
}

impl PaneKey {
    fn element_id(self, prefix: &str) -> ElementId {
        ElementId::Name(format!("{prefix}-{}-{}", self.machine.slug(), self.pane.0).into())
    }

    /// The tag of the macOS notification about the pane's agent, which a newer one replaces.
    pub fn notification_tag(self) -> SharedString {
        format!("pane-{}-{}", self.machine.slug(), self.pane.0).into()
    }

    pub fn from_notification_tag(tag: &str) -> Option<Self> {
        let (machine, pane) = tag.strip_prefix("pane-")?.rsplit_once('-')?;
        Some(Self {
            machine: MachineId::from_slug(machine)?,
            pane: PaneId(pane.parse().ok()?),
        })
    }
}

pub enum SpacesViewEvent {
    /// Show the thread in Threads.
    OpenThread(ThreadKey),
    /// New Thread Here: a draft in the project, in this checkout, shown in the Threads view.
    NewThread {
        project: ProjectKey,
        folder: PathBuf,
    },
    /// New Thread…: a Workspaces thread working in `folder`, to be shown in the pane once it's
    /// made.
    NewThreadInPane { pane: PaneKey, folder: PathBuf },
    /// New Worktree or Open Worktree… from a workspace in a git repository.
    Worktree {
        machine: MachineId,
        /// The workspace's folder.
        folder: PathBuf,
        /// The repository's name.
        name: SharedString,
        mode: WorktreeModalMode,
    },
    /// Ask before a destructive action, in the shell's modal layer.
    Confirm(ConfirmRequest),
    /// A server's sign-in, in the shell's modal layer (design/mcp-auth).
    OpenMcpSignIn(Entity<crate::mcp_sign_in::McpSignInDialog>),
    /// A composer's Add a secret, in the shell's modal layer.
    OpenAddSecret(Entity<crate::message_secret::AddSecretDialog>),
    /// Save Layout… for a tab: its tree, its panes, and its name if it was given one.
    SaveLayout {
        root: Node,
        panes: Vec<LayoutPane>,
        name: Option<String>,
    },
    /// Manage Models…, from a thread's model picker.
    OpenAgentModels {
        machine: MachineId,
        agent_id: AgentId,
    },
    /// A tool row's link to the setting an agent changed.
    OpenSettingsPlace {
        machine: MachineId,
        place: agentz_protocol::setup::SettingsPlace,
    },
}

#[derive(Clone)]
enum PaneView {
    Terminal(Entity<TerminalView>),
    Agent(Entity<AgentView>),
}

impl PaneView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Terminal(view) => view.focus_handle(cx),
            Self::Agent(view) => view.focus_handle(cx),
        }
    }
}

/// The view showing a pane's content, made when the pane is first shown.
struct OpenPane {
    content: PaneContent,
    view: PaneView,
    _subscriptions: Vec<Subscription>,
}

#[derive(Clone, Copy, PartialEq)]
enum RenameTarget {
    Space(SpaceKey),
    Tab(TabKey),
}

/// How long a dropped tab's order, or a dropped pane's tree, shows while the server doesn't
/// make it.
const DROPPED_TIMEOUT: Duration = Duration::from_secs(2);

pub struct SpacesView {
    focus_handle: FocusHandle,
    machines: Entity<Machines>,
    search: Entity<TextInput>,
    sidebar_scroll: ScrollHandle,
    agents_scroll: ScrollHandle,
    new_space_handle: PopoverMenuHandle<NewSpacePicker>,
    active_space: Option<SpaceKey>,
    active_tabs: HashMap<SpaceKey, TabId>,
    /// Each tab's tree, as the server last sent it, with this window's focus in it.
    layouts: HashMap<TabKey, TileLayout>,
    zoomed: HashSet<TabKey>,
    panes: HashMap<PaneKey, OpenPane>,
    /// What was typed in a new thread that another replaced in its pane, for the
    /// replacement's composer once the pane shows it.
    replaced_composer_drafts: HashMap<ThreadKey, ComposerDraft>,
    /// A pane the server is making, focused once it arrives.
    pending_focus: Option<PaneKey>,
    split_override: Option<SplitOverride>,
    pane_drag: Option<PaneDrag>,
    dropped_pane_tree: Option<DroppedPaneTree>,
    space_drag: Option<SpaceDrag>,
    dropped_space_order: Option<DroppedSpaceOrder>,
    /// The visible tab bar's tabs, which a dragged tab is measured against and scrolls.
    tab_scroll: ScrollHandle,
    /// The shown tab, kept in view in its bar.
    followed_tab: FollowedTab<TabKey>,
    tab_drag: Option<TabDrag>,
    dropped_tab_order: Option<DroppedTabOrder>,
    renaming: Option<RenameTarget>,
    /// The name the rename started from, so ending it unchanged keeps an automatic name.
    rename_original: SharedString,
    rename_input: Entity<TextInput>,
    _rename_blur: Option<Subscription>,
    /// The workspace whose details popover shows, and the one waiting to show it.
    details_space: Option<SpaceKey>,
    details_delay: Option<(SpaceKey, Task<()>)>,
    hovered_space: Option<SpaceKey>,
    /// Worktree groups folded to their parent (client-only, as in herdr).
    collapsed_groups: HashSet<GroupKey>,
    /// Workspaces by when they were last used here, most recent first, for New Workspace.
    recent_spaces: Vec<SpaceKey>,
    /// Whether the sidebar is open as a drawer in a narrow desktop window.
    sidebar_drawer_open: bool,
    /// A horizontal finger pan across the phone's one-pane workspace page.
    pane_pan: TouchPan,
    /// The row whose counts are under the mouse, which show a tooltip instead of the details.
    hovered_contents: Option<SpaceKey>,
    is_visible: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SpacesViewEvent> for SpacesView {}

impl Focusable for SpacesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SpacesView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let machines = Machines::global(cx);
        let search = cx.new(|cx| TextInput::new("Search…", cx));
        let rename_input = cx.new(|cx| TextInput::new("Name", cx));
        let subscriptions = vec![
            cx.observe_in(&machines, window, |this, _, window, cx| {
                this.sync(window, cx)
            }),
            cx.subscribe(&search, |_, _, _: &TextInputEvent, cx| cx.notify()),
            // The tab bar's + lists the saved layouts.
            cx.observe(&AppSettingsStore::global(cx), |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |this, window, cx| {
                this.mark_visible_seen(window, cx)
            }),
        ];
        let mut this = Self {
            focus_handle: cx.focus_handle(),
            machines,
            search,
            sidebar_scroll: ScrollHandle::new(),
            agents_scroll: ScrollHandle::new(),
            new_space_handle: PopoverMenuHandle::default(),
            active_space: None,
            active_tabs: HashMap::default(),
            layouts: HashMap::default(),
            zoomed: HashSet::default(),
            panes: HashMap::default(),
            replaced_composer_drafts: HashMap::default(),
            pending_focus: None,
            split_override: None,
            pane_drag: None,
            dropped_pane_tree: None,
            space_drag: None,
            dropped_space_order: None,
            tab_scroll: ScrollHandle::new(),
            followed_tab: FollowedTab::default(),
            tab_drag: None,
            dropped_tab_order: None,
            renaming: None,
            rename_original: SharedString::default(),
            rename_input,
            _rename_blur: None,
            details_space: None,
            details_delay: None,
            hovered_space: None,
            collapsed_groups: HashSet::default(),
            recent_spaces: Vec::new(),
            sidebar_drawer_open: false,
            pane_pan: TouchPan::default(),
            hovered_contents: None,
            is_visible: false,
            _subscriptions: subscriptions,
        };
        this.sync(window, cx);
        this
    }

    /// Every machine's spaces, in the sidebar's order.
    fn all_spaces(&self, cx: &App) -> Vec<(MachineId, Space)> {
        let mut spaces = Vec::new();
        for client in self.machines.read(cx).clients() {
            // An older server without spaces sends none.
            let client = client.read(cx);
            for space in &client.spaces().spaces {
                spaces.push((client.machine(), space.clone()));
            }
        }
        spaces
    }

    fn space(&self, key: SpaceKey, cx: &App) -> Option<Space> {
        let client = self.machines.read(cx).client(key.machine, cx)?;
        client.read(cx).spaces().space(key.space).cloned()
    }

    /// The space and tab a pane is in, and the pane.
    fn find_pane(&self, key: PaneKey, cx: &App) -> Option<(Space, TabId, Pane)> {
        let client = self.machines.read(cx).client(key.machine, cx)?;
        let (space, tab, pane) = client.read(cx).spaces().pane(key.pane)?;
        Some((space.clone(), tab.id, pane.clone()))
    }

    fn active_tab_of(&self, key: SpaceKey, space: &Space) -> Option<TabId> {
        self.active_tabs
            .get(&key)
            .copied()
            .filter(|tab| space.tabs.iter().any(|candidate| candidate.id == *tab))
            .or_else(|| space.tabs.first().map(|tab| tab.id))
    }

    /// The tab on screen.
    fn visible_tab(&self, cx: &App) -> Option<(SpaceKey, Space, TabKey)> {
        let key = self.active_space?;
        let space = self.space(key, cx)?;
        let tab = self.active_tab_of(key, &space)?;
        Some((
            key,
            space,
            TabKey {
                machine: key.machine,
                tab,
            },
        ))
    }

    pub(crate) fn focused_pane(&self, cx: &App) -> Option<PaneKey> {
        let (_, _, tab) = self.visible_tab(cx)?;
        Some(PaneKey {
            machine: tab.machine,
            pane: self.layouts.get(&tab)?.focused(),
        })
    }

    /// Follows the servers' spaces: drops what's gone, and notices agents finishing.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let spaces = self.all_spaces(cx);
        let mut live_spaces = HashSet::default();
        let mut live_tabs = HashSet::default();
        let mut live_panes: HashMap<PaneKey, Pane> = HashMap::default();
        for (machine, space) in &spaces {
            live_spaces.insert(SpaceKey {
                machine: *machine,
                space: space.id,
            });
            for tab in &space.tabs {
                let key = TabKey {
                    machine: *machine,
                    tab: tab.id,
                };
                live_tabs.insert(key);
                match self.layouts.get_mut(&key) {
                    Some(layout) => layout.set_root(tab.root.clone()),
                    None => {
                        let first = tab.root.first_pane();
                        self.layouts
                            .insert(key, TileLayout::from_saved(tab.root.clone(), first));
                    }
                }
                for pane in &tab.panes {
                    let pane_key = PaneKey {
                        machine: *machine,
                        pane: pane.id,
                    };
                    live_panes.insert(pane_key, pane.clone());
                }
            }
        }
        self.layouts.retain(|key, _| live_tabs.contains(key));
        self.zoomed.retain(|key| live_tabs.contains(key));
        self.active_tabs.retain(|key, tab| {
            live_tabs.contains(&TabKey {
                machine: key.machine,
                tab: *tab,
            })
        });
        // A closed pane's view goes with it, and focus with it if it had it: the window would
        // be left with nothing focused, where no shortcut works until something is clicked.
        let mut dropped_focus = false;
        self.panes.retain(|key, open| {
            let is_live = live_panes
                .get(key)
                .is_some_and(|pane| pane.content == open.content);
            if !is_live && open.view.focus_handle(cx).contains_focused(window, cx) {
                dropped_focus = true;
            }
            is_live
        });

        if !self
            .active_space
            .is_some_and(|key| live_spaces.contains(&key))
        {
            let previous_machine = self.active_space.map(|key| key.machine);
            self.active_space = spaces
                .iter()
                .find(|(machine, _)| Some(*machine) == previous_machine)
                .or_else(|| spaces.first())
                .map(|(machine, space)| SpaceKey {
                    machine: *machine,
                    space: space.id,
                });
        }
        if !cx.has_active_drag() {
            self.split_override = None;
        }
        // A dropped pane's tree gives way once the server has moved the pane.
        if let Some(dropped) = &self.dropped_pane_tree
            && self
                .layouts
                .get(&dropped.tab)
                .is_none_or(|layout| same_shape(layout.root(), &dropped.root))
        {
            self.dropped_pane_tree = None;
        }
        // A dropped tab's order gives way once the server has moved the tab.
        if let Some(dropped) = &self.dropped_tab_order {
            let order = spaces
                .iter()
                .find(|(machine, space)| {
                    SpaceKey {
                        machine: *machine,
                        space: space.id,
                    } == dropped.space
                })
                .map(|(_, space)| space.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>());
            if order.is_none_or(|order| order == dropped.order) {
                self.dropped_tab_order = None;
            }
        }
        // A dropped row's order gives way once the server has moved its workspaces.
        if let Some(dropped) = &self.dropped_space_order {
            let order: Vec<SpaceId> = spaces
                .iter()
                .filter(|(machine, _)| *machine == dropped.machine)
                .map(|(_, space)| space.id)
                .collect();
            if order == dropped.spaces {
                self.dropped_space_order = None;
            }
        }

        // Threads shown in panes follow renames and archiving.
        let machines = self.machines.read(cx);
        let mut thread_updates = Vec::new();
        for (key, open) in &self.panes {
            let (PaneContent::Thread(thread_id), PaneView::Agent(view)) =
                (&open.content, &open.view)
            else {
                continue;
            };
            if let Some(thread) = machines
                .projects(key.machine, cx)
                .and_then(|store| store.read(cx).thread(*thread_id).cloned())
            {
                thread_updates.push((view.clone(), thread));
            }
        }
        for (view, thread) in thread_updates {
            view.update(cx, |view, cx| {
                view.set_title(thread.title.clone().into(), cx);
                view.set_archived(thread.archived_at.is_some(), cx);
            });
        }

        self.apply_pending_focus(window, cx);
        // Focus goes to the pane that takes the closed one's place, as Zed's does.
        if dropped_focus && self.pending_focus.is_none() {
            self.focus_active(window, cx);
        }
        self.mark_visible_seen(window, cx);
        cx.notify();
    }

    /// Agents on screen have been seen, as have threads.
    fn mark_visible_seen(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.is_visible || !window.is_window_active() {
            return;
        }
        let Some((_, space, tab_key)) = self.visible_tab(cx) else {
            return;
        };
        let Some(tab) = space.tabs.iter().find(|tab| tab.id == tab_key.tab) else {
            return;
        };
        let Some(client) = self.machines.read(cx).client(tab_key.machine, cx) else {
            return;
        };
        let store = client.read(cx).projects().clone();
        for pane in &tab.panes {
            client.update(cx, |client, cx| client.mark_pane_seen(pane.id, cx));
            match &pane.content {
                PaneContent::Thread(thread_id) => {
                    store.update(cx, |store, cx| store.mark_viewed(*thread_id, cx))
                }
                PaneContent::Terminal(_) if pane.agent.is_some() => {
                    let key = PaneKey {
                        machine: tab_key.machine,
                        pane: pane.id,
                    };
                    cx.dismiss_system_notification(&key.notification_tag())
                        .detach();
                }
                PaneContent::Terminal(_) | PaneContent::Unknown(_) => {}
            }
        }
    }

    pub fn set_visible(&mut self, is_visible: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.is_visible = is_visible;
        self.mark_visible_seen(window, cx);
        self.sync_hidden_terminals(cx);
        cx.notify();
    }

    /// Whether a pane on screen shows the thread.
    pub fn shows_thread(&self, thread: ThreadKey, cx: &App) -> bool {
        self.shows_pane_where(
            thread.machine,
            |pane| pane.content == PaneContent::Thread(thread.thread),
            cx,
        )
    }

    /// Whether the pane's tab is on screen.
    pub fn shows_pane(&self, key: PaneKey, cx: &App) -> bool {
        self.shows_pane_where(key.machine, |pane| pane.id == key.pane, cx)
    }

    fn shows_pane_where(
        &self,
        machine: MachineId,
        predicate: impl Fn(&Pane) -> bool,
        cx: &App,
    ) -> bool {
        self.is_visible
            && self.visible_tab(cx).is_some_and(|(_, space, tab)| {
                tab.machine == machine
                    && space
                        .tabs
                        .iter()
                        .find(|candidate| candidate.id == tab.tab)
                        .is_some_and(|tab| tab.panes.iter().any(&predicate))
            })
    }

    /// Gives focus to the pane on screen.
    pub fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.focused_pane(cx) {
            Some(pane) => self.focus_pane(pane, window, cx),
            None => window.focus(&self.focus_handle, cx),
        }
    }

    fn apply_pending_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = self.pending_focus
            && self.find_pane(pane, cx).is_some()
        {
            self.pending_focus = None;
            self.focus_pane(pane, window, cx);
        }
    }

    /// Shows the pane's workspace and tab, and focuses it.
    pub fn focus_pane(&mut self, key: PaneKey, window: &mut Window, cx: &mut Context<Self>) {
        let Some((space, tab, pane)) = self.find_pane(key, cx) else {
            return;
        };
        let space_key = SpaceKey {
            machine: key.machine,
            space: space.id,
        };
        let tab_key = TabKey {
            machine: key.machine,
            tab,
        };
        self.active_space = Some(space_key);
        self.recent_spaces.retain(|recent| *recent != space_key);
        self.recent_spaces.insert(0, space_key);
        self.active_tabs.insert(space_key, tab);
        if let Some(layout) = self.layouts.get_mut(&tab_key)
            && layout.focused() != key.pane
        {
            layout.focus_pane(key.pane);
            self.zoomed.remove(&tab_key);
        }
        match self.ensure_view(key, &pane.content, cx) {
            Some(view) => {
                let focus_handle = view.focus_handle(cx);
                if !focus_handle.contains_focused(window, cx) {
                    window.focus(&focus_handle, cx);
                }
            }
            None => window.focus(&self.focus_handle, cx),
        }
        self.mark_visible_seen(window, cx);
        cx.notify();
    }

    pub(crate) fn toggle_sidebar_drawer(&mut self, cx: &mut Context<Self>) {
        self.sidebar_drawer_open = !self.sidebar_drawer_open;
        cx.notify();
    }

    pub(crate) fn is_sidebar_drawer_open(&self) -> bool {
        self.sidebar_drawer_open
    }

    pub(crate) fn activate_space(
        &mut self,
        key: SpaceKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sidebar_drawer_open = false;
        let Some(space) = self.space(key, cx) else {
            return;
        };
        let Some(tab) = self.active_tab_of(key, &space) else {
            return;
        };
        self.activate_tab(
            TabKey {
                machine: key.machine,
                tab,
            },
            window,
            cx,
        );
    }

    pub(crate) fn activate_tab(
        &mut self,
        key: TabKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(layout) = self.layouts.get(&key) {
            let pane = PaneKey {
                machine: key.machine,
                pane: layout.focused(),
            };
            self.focus_pane(pane, window, cx);
        }
    }
}

impl Render for SpacesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The window redraws when a drag ends, wherever it was dropped.
        if !cx.has_active_drag() {
            self.space_drag = None;
            self.tab_drag = None;
            self.pane_drag = None;
            // Dropped or not, the terminals take the sizes this frame draws them at.
            terminal_entity::hold_sizes(false, cx);
        }
        if let Some(drag) = self.pane_drag.as_mut() {
            drag.is_settling = false;
        }
        let main_background = cx.theme().colors().editor_background;
        let main = self.render_main(window, cx);
        // Drawn with what it draws, as switching tabs and workspaces happens in many places.
        self.sync_hidden_terminals(cx);
        let is_sidebar_hidden = crate::app_settings::is_sidebar_hidden(cx);
        if !crate::responsive::is_narrow_desktop(window) && self.sidebar_drawer_open {
            self.sidebar_drawer_open = false;
        }
        // Only what applies is handled, so the command palette lists only that.
        let has_tab = self.visible_tab(cx).is_some();
        let active_space = self.active_space.and_then(|key| self.space(key, cx));
        let has_space = active_space.is_some();
        let is_in_git = active_space.as_ref().and_then(worktree_source).is_some();
        let phone_new_workspace = crate::responsive::has_phone_chrome(window).then(|| {
            PopoverMenu::new("phone-new-workspace")
                .with_handle(self.new_space_handle.clone())
                .menu(self.new_workspace_menu(cx))
                .anchor(gpui::Anchor::TopRight)
                .offset(gpui::point(px(0.), px(4.)))
        });
        h_flex()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .when(has_tab, |view| {
                view.on_action(cx.listener(Self::rename_visible_tab))
                    .on_action(cx.listener(Self::close_visible_tab))
                    .on_action(cx.listener(Self::save_visible_tab_layout))
            })
            .when(has_space, |view| {
                view.on_action(cx.listener(Self::close_active_space))
            })
            // The workspace is renamed in its row.
            .when(has_space && !is_sidebar_hidden, |view| {
                view.on_action(cx.listener(Self::rename_active_space))
            })
            .when(is_in_git, |view| {
                view.on_action(cx.listener(|this, _: &NewWorktree, _, cx| {
                    this.worktree_of_active_space(WorktreeModalMode::New, cx)
                }))
                .on_action(cx.listener(|this, _: &OpenWorktree, _, cx| {
                    this.worktree_of_active_space(WorktreeModalMode::Open, cx)
                }))
            })
            .on_action(cx.listener(Self::new_workspace))
            .on_action(cx.listener(Self::new_tab))
            .on_action(cx.listener(Self::next_tab))
            .on_action(cx.listener(Self::activate_tab_at))
            .on_action(cx.listener(Self::previous_tab))
            .on_action(cx.listener(Self::split_right))
            .on_action(cx.listener(Self::split_down))
            .on_action(cx.listener(Self::close_focused_pane))
            .on_action(cx.listener(Self::toggle_zoom))
            .on_action(cx.listener(|this, _: &ActivatePaneLeft, window, cx| {
                this.activate_pane_in(NavDirection::Left, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ActivatePaneRight, window, cx| {
                this.activate_pane_in(NavDirection::Right, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ActivatePaneUp, window, cx| {
                this.activate_pane_in(NavDirection::Up, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ActivatePaneDown, window, cx| {
                this.activate_pane_in(NavDirection::Down, window, cx)
            }))
            .id("workspaces")
            .relative()
            .size_full()
            .on_drop(cx.listener(|this, dragged: &DraggedSplit, _, cx| {
                if let Some(split) = this
                    .split_override
                    .clone()
                    .filter(|split| split.tab == dragged.tab && split.path == dragged.path)
                {
                    this.send(
                        split.tab.machine,
                        SpaceRequest::SetSplitRatio {
                            tab: split.tab.tab,
                            path: split.path,
                            ratio: split.ratio,
                        },
                        cx,
                    );
                }
            }))
            // A dragged tab stays in its bar, and a dragged row in its list, so they're dropped
            // wherever the pointer is, even past the window's edge, where they're held to
            // scroll.
            .on_drop(cx.listener(|this, dragged: &DraggedTab, _, cx| this.drop_tab(*dragged, cx)))
            .on_drop(cx.listener(|this, _: &DraggedSpace, _, cx| this.drop_space(cx)))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if let Some(drag) = &this.tab_drag {
                        let dragged = DraggedTab {
                            space: drag.space,
                            tab: drag.slide.item,
                        };
                        this.drop_tab(dragged, cx);
                    }
                    this.drop_space(cx);
                }),
            )
            .when(
                !is_sidebar_hidden && !crate::responsive::is_phone(window),
                |view| view.child(self.render_sidebar(window, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .bg(main_background)
                    .child(main),
            )
            .children(phone_new_workspace.map(|menu| {
                div()
                    .absolute()
                    .top(px(8.))
                    .right(px(8.))
                    .size(px(0.))
                    .child(menu)
                    .into_any_element()
            }))
            .when(
                crate::responsive::is_narrow_desktop(window) && self.sidebar_drawer_open,
                |view| {
                    view.child(crate::sidebar_drawer::render_sidebar_drawer(
                        "workspaces-sidebar-drawer",
                        self.render_sidebar(window, cx).into_any_element(),
                        cx.listener(|this, _, _, cx| {
                            this.sidebar_drawer_open = false;
                            cx.notify();
                        }),
                    ))
                },
            )
    }
}
