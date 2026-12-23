//! Workspace mode's view (`design/small-and-wide`, topics 2 to 4 and 18 to 23): herdr's
//! workspaces, each with tabs of split panes holding terminals, threads, files and changes.
//! The server keeps the workspaces, their tabs and pane trees (`agentz_protocol::spaces`);
//! which tab shows, which pane has focus, and zoom are this window's, as herdr keeps them per
//! client. In code they're spaces, since a thread's workspace is its checkout.
//!
//! The shell draws the sidebar and the status line around it (`shell/workspace.rs`).

mod actions;
mod agents;
mod empty_pane;
mod groups;
mod items;
mod open;
mod pane_tabs;
mod pane_views;
mod panes;
mod places;
mod requests;
mod tab_drag;
mod tabs;
#[cfg(test)]
mod tests;
mod thread_terminals;
mod workspace_menu;

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use agentz_protocol::agents::AgentId;
use agentz_protocol::layout::{NavDirection, Node, PaneId, TileLayout};
use agentz_protocol::spaces::{Pane, Space, SpaceId, Tab, TabId};
use collections::{HashMap, HashSet};
use gpui::{
    Action, App, Bounds, Context, ElementId, Entity, EventEmitter, FocusHandle, Focusable,
    KeyBinding, MouseButton, ScrollHandle, Subscription, Window, actions,
};
use text_input::{TextInput, secondary};
use ui::{ContextMenu, PopoverMenuHandle, prelude::*};

use crate::agent_view::ComposerDraft;
use crate::app_settings::AppSettingsStore;
use crate::confirm_dialog::ConfirmRequest;
use crate::followed_tab::FollowedTab;
use crate::machines::{MachineId, Machines, ProjectKey, ThreadKey};
use crate::new_space_picker::NewSpacePicker;
use crate::save_layout_modal::LayoutPane;
use crate::thread_terminals::ListedTerminals;
use crate::touch_pan::TouchPan;
use crate::worktree_modal::WorktreeModalMode;
use crate::{BrowseFiles, ToggleDiff};

use groups::worktree_source;
use pane_views::OpenPane;
use panes::{DraggedSplit, SplitOverride};
use places::{DraggedPane, HeldPane};
use tab_drag::{DraggedTab, DroppedTabOrder, TabDrag};

pub(crate) use agents::count_waiting;
pub(crate) use items::PaneItem;
pub(crate) use open::AfterOpen;
pub(crate) use places::{PaneTarget, pane_drop_edge};

pub(crate) const KEY_CONTEXT: &str = "Workspaces";
/// An empty pane's, whose keys are its links'.
const EMPTY_PANE_KEY_CONTEXT: &str = "EmptyPane";
const RENAME_KEY_CONTEXT: &str = "WorkspacesRename";

actions!(
    workspaces,
    [
        /// Opens the picker for a new workspace.
        NewWorkspace,
        /// Opens a tab with links to what it could show.
        NewTab,
        /// Shows the workspace's next tab.
        NextTab,
        /// Shows the workspace's previous tab.
        PreviousTab,
        /// Splits the focused pane, with an empty one to its right.
        SplitRight,
        /// Splits the focused pane, with an empty one below it.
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
        // An empty pane has nothing to split or type in, so its links have their keys from
        // the other modes there.
        KeyBinding::new(secondary!("d"), ToggleDiff, Some(EMPTY_PANE_KEY_CONTEXT)),
        KeyBinding::new(
            secondary!("shift-e"),
            BrowseFiles,
            Some(EMPTY_PANE_KEY_CONTEXT),
        ),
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
    /// Go to the last of Full Screen and Side with the thread open.
    ShowInThreadsMode(ThreadKey),
    /// A draft in the project, in `folder` (a checkout of it) or its own, opened here.
    NewThread {
        project: ProjectKey,
        folder: Option<PathBuf>,
    },
    /// New Thread… for a pane: a draft working in `folder`, shown in the pane once it's made.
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

#[derive(Clone, Copy, PartialEq)]
enum RenameTarget {
    Space(SpaceKey),
    Tab(TabKey),
    /// A tab in a pane.
    Pane(PaneKey),
}

/// How long a dropped tab's order or a dropped border's place shows while the server doesn't
/// make it.
const DROPPED_TIMEOUT: Duration = Duration::from_secs(2);

pub struct SpacesView {
    focus_handle: FocusHandle,
    machines: Entity<Machines>,
    new_space_handle: PopoverMenuHandle<NewSpacePicker>,
    /// The menu of workspaces and saved layouts at the left of the tab bar.
    workspace_menu_handle: PopoverMenuHandle<ContextMenu>,
    active_space: Option<SpaceKey>,
    active_tabs: HashMap<SpaceKey, TabId>,
    /// Each tab's tree, as the server last sent it, with this window's focus in it.
    layouts: HashMap<TabKey, TileLayout>,
    /// Which of the panes sharing a place shows there: these, and elsewhere the one the tree
    /// names.
    shown_panes: HashSet<PaneKey>,
    /// Each tab's panes with the place each was in, as the server last sent them.
    places: HashMap<TabKey, Vec<(PaneId, PaneId)>>,
    zoomed: HashSet<TabKey>,
    panes: HashMap<PaneKey, OpenPane>,
    /// What was typed in a new thread that another replaced in its pane, for the
    /// replacement's composer once the pane shows it.
    replaced_composer_drafts: HashMap<ThreadKey, ComposerDraft>,
    /// The threads' terminals each machine listed last, for the panes that show them.
    listed_terminals: HashMap<MachineId, ListedTerminals<(projects::ThreadId, u32)>>,
    /// A pane the server is making, focused once it arrives.
    pending_focus: Option<PaneKey>,
    /// What to do with something being opened, once its pane shows it.
    after_open: Option<(PaneItem, AfterOpen)>,
    /// The workspace whose tabs the server was asked to gather in a pane.
    gathering: Option<SpaceKey>,
    /// Whether tabs were in panes as the settings last changed.
    had_tabs_in_panes: bool,
    split_override: Option<SplitOverride>,
    /// Where the tab bar and the panes were last drawn, for what's dropped on them.
    bar_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pane_bounds: Rc<RefCell<HashMap<PaneId, places::PaneBounds>>>,
    held_pane: Option<HeldPane>,
    /// Where what's held would go: a pane or tab of this view's, or the sidebar's thread.
    target: Option<PaneTarget>,
    /// The visible tab bar's tabs, which a dragged tab is measured against and scrolls.
    tab_scroll: ScrollHandle,
    /// The shown tab, kept in view in its bar.
    followed_tab: FollowedTab<TabKey>,
    /// The same of each pane's own tabs.
    pane_tab_bars: HashMap<PaneKey, pane_tabs::PaneTabBar>,
    tab_drag: Option<TabDrag>,
    dropped_tab_order: Option<DroppedTabOrder>,
    renaming: Option<RenameTarget>,
    /// The name the rename started from, so ending it unchanged keeps an automatic name.
    rename_original: SharedString,
    rename_input: Entity<TextInput>,
    _rename_blur: Option<Subscription>,
    /// Workspaces by when they were last used here, most recent first, for New Workspace.
    recent_spaces: Vec<SpaceKey>,
    /// The page shown with no workspace.
    no_space_focus: FocusHandle,
    /// A horizontal finger pan across the phone's one-pane workspace page.
    pane_pan: TouchPan,
    /// Whether the window last drew as narrow as a phone, one pane at a time.
    is_phone: bool,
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
        let rename_input = cx.new(|cx| TextInput::new("Name", cx));
        let subscriptions = vec![
            cx.observe_in(&machines, window, |this, _, window, cx| {
                this.sync(window, cx)
            }),
            // The menu lists the saved layouts, and tabs go into panes or out of them.
            cx.observe(&AppSettingsStore::global(cx), |this, _, cx| {
                this.settings_changed(cx)
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                this.mark_visible_seen(window, cx)
            }),
        ];
        let mut this = Self {
            focus_handle: cx.focus_handle(),
            machines,
            new_space_handle: PopoverMenuHandle::default(),
            workspace_menu_handle: PopoverMenuHandle::default(),
            active_space: None,
            active_tabs: HashMap::default(),
            layouts: HashMap::default(),
            shown_panes: HashSet::default(),
            places: HashMap::default(),
            zoomed: HashSet::default(),
            panes: HashMap::default(),
            replaced_composer_drafts: HashMap::default(),
            listed_terminals: HashMap::default(),
            pending_focus: None,
            after_open: None,
            gathering: None,
            had_tabs_in_panes: Self::has_tabs_in_panes(cx),
            split_override: None,
            bar_bounds: Rc::default(),
            pane_bounds: Rc::default(),
            held_pane: None,
            target: None,
            tab_scroll: ScrollHandle::new(),
            followed_tab: FollowedTab::default(),
            pane_tab_bars: HashMap::default(),
            tab_drag: None,
            dropped_tab_order: None,
            renaming: None,
            rename_original: SharedString::default(),
            rename_input,
            _rename_blur: None,
            recent_spaces: Vec::new(),
            no_space_focus: cx.focus_handle(),
            pane_pan: TouchPan::default(),
            is_phone: false,
            is_visible: false,
            _subscriptions: subscriptions,
        };
        this.sync(window, cx);
        this
    }

    /// Every machine's spaces, in the menu's order.
    fn all_spaces(&self, cx: &App) -> Vec<(MachineId, Space)> {
        let mut spaces = Vec::new();
        for client in self.machines.read(cx).clients() {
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

    /// The workspace on screen, and its machine.
    pub(crate) fn space_on_screen(&self, cx: &App) -> Option<(MachineId, Space)> {
        let key = self.active_space?;
        Some((key.machine, self.space(key, cx)?))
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

    /// Which of the panes sharing `place` shows there.
    fn shown_in(&self, machine: MachineId, tab: &Tab, place: PaneId) -> PaneId {
        tab.sharing(place)
            .map(|pane| pane.id)
            .find(|pane| {
                self.shown_panes.contains(&PaneKey {
                    machine,
                    pane: *pane,
                })
            })
            .unwrap_or(place)
    }

    /// The pane in focus in a tab, on screen or not.
    fn focused_in(&self, machine: MachineId, tab: &Tab) -> Option<PaneId> {
        let place = self
            .layouts
            .get(&TabKey {
                machine,
                tab: tab.id,
            })?
            .focused();
        Some(self.shown_in(machine, tab, place))
    }

    pub(crate) fn focused_pane(&self, cx: &App) -> Option<PaneKey> {
        let (_, space, key) = self.visible_tab(cx)?;
        let tab = space.tabs.iter().find(|tab| tab.id == key.tab)?;
        Some(PaneKey {
            machine: key.machine,
            pane: self.focused_in(key.machine, tab)?,
        })
    }

    /// The panes on screen: of the visible tab, one in each place, or the zoomed one alone.
    fn drawn_panes(&self, cx: &App) -> Vec<PaneKey> {
        let Some((_, space, key)) = self.visible_tab(cx) else {
            return Vec::new();
        };
        let Some(tab) = space.tabs.iter().find(|tab| tab.id == key.tab) else {
            return Vec::new();
        };
        let machine = key.machine;
        if self.zoomed.contains(&key)
            && let Some(pane) = self.focused_in(machine, tab)
        {
            return vec![PaneKey { machine, pane }];
        }
        tab.root
            .pane_ids()
            .into_iter()
            .map(|place| PaneKey {
                machine,
                pane: self.shown_in(machine, tab, place),
            })
            .collect()
    }

    /// Takes a tab's new tree, and keeps showing what showed where panes share a place: when
    /// the pane shown there closes, the next one there shows, and when the tree now names
    /// another pane of the place in focus, the focus stays there.
    fn follow_layout(&mut self, key: TabKey, tab: &Tab) {
        let machine = key.machine;
        let now: Vec<(PaneId, PaneId)> = tab
            .panes
            .iter()
            .map(|pane| (pane.id, pane.place()))
            .collect();
        let before = self.places.insert(key, now).unwrap_or_default();
        let old_focus = self.layouts.get(&key).map(TileLayout::focused);
        let mut new_focus = None;
        let old_places: HashSet<PaneId> = before.iter().map(|(_, place)| *place).collect();
        for place in old_places {
            let members: Vec<PaneId> = before
                .iter()
                .filter(|(_, of)| *of == place)
                .map(|(pane, _)| *pane)
                .collect();
            let shown = members
                .iter()
                .position(|pane| {
                    self.shown_panes.contains(&PaneKey {
                        machine,
                        pane: *pane,
                    })
                })
                .or_else(|| members.iter().position(|pane| *pane == place))
                .unwrap_or_default();
            // The one that showed, else the next after it, else the one before.
            let next = members[shown..]
                .iter()
                .chain(members[..shown].iter().rev())
                .find_map(|pane| Some((*pane, tab.place(*pane)?)));
            let Some((pane, new_place)) = next else {
                continue;
            };
            if members.get(shown) != Some(&pane) {
                self.show_in_place(machine, tab, pane);
            }
            if old_focus == Some(place) {
                new_focus = Some(new_place);
            }
        }
        match self.layouts.get_mut(&key) {
            Some(layout) => {
                layout.set_root(tab.root.clone());
                if let Some(place) = new_focus {
                    layout.focus_pane(place);
                }
            }
            None => {
                let first = tab.root.first_pane();
                self.layouts
                    .insert(key, TileLayout::from_saved(tab.root.clone(), first));
            }
        }
    }

    /// Shows a pane rather than the others sharing its place.
    fn show_in_place(&mut self, machine: MachineId, tab: &Tab, pane: PaneId) {
        let Some(place) = tab.place(pane) else {
            return;
        };
        for sharing in tab.sharing(place) {
            self.shown_panes.remove(&PaneKey {
                machine,
                pane: sharing.id,
            });
        }
        self.shown_panes.insert(PaneKey { machine, pane });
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
                self.follow_layout(key, tab);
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
        self.places.retain(|key, _| live_tabs.contains(key));
        self.zoomed.retain(|key| live_tabs.contains(key));
        self.shown_panes.retain(|key| live_panes.contains_key(key));
        self.pane_tab_bars
            .retain(|key, _| live_panes.contains_key(key));
        self.active_tabs.retain(|key, tab| {
            live_tabs.contains(&TabKey {
                machine: key.machine,
                tab: *tab,
            })
        });
        // A closed pane's view goes with it, and focus with it if it had it: the window would
        // be left with nothing focused, where no shortcut works until something is clicked.
        // The view of a thread that was deleted goes too.
        let machines = self.machines.read(cx);
        let is_gone = |item: &PaneItem| {
            let thread = match item {
                PaneItem::Thread(thread) | PaneItem::Changes(thread) => thread,
                PaneItem::ThreadTerminal(terminal) => &terminal.thread,
                _ => return false,
            };
            machines.projects(thread.machine, cx).is_some_and(|store| {
                let store = store.read(cx);
                store.has_snapshot() && store.thread(thread.thread).is_none()
            })
        };
        let closed: HashSet<PaneKey> = self
            .panes
            .iter()
            .filter(|(key, open)| {
                live_panes
                    .get(key)
                    .is_none_or(|pane| pane.content != open.content)
                    || is_gone(&open.item)
            })
            .map(|(key, _)| *key)
            .collect();
        let mut dropped_focus = false;
        self.panes.retain(|key, open| {
            let is_live = !closed.contains(key);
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
        self.release_split(cx);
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

        // Threads shown in panes follow renames and archiving.
        let thread_updates: Vec<_> = self
            .agent_views()
            .filter_map(|(_, thread, view)| {
                let store = self.machines.read(cx).projects(thread.machine, cx)?;
                let thread = store.read(cx).thread(thread.thread)?;
                Some((
                    view.clone(),
                    SharedString::from(thread.title.clone()),
                    thread.archived_at.is_some(),
                ))
            })
            .collect();
        for (view, title, is_archived) in thread_updates {
            view.update(cx, |view, cx| {
                view.set_title(title, cx);
                view.set_archived(is_archived, cx);
            });
        }

        self.close_ended_terminals(cx);
        self.gather_tabs(cx);
        self.apply_pending_focus(window, cx);
        // Focus goes to the pane that takes the closed one's place, as Zed's does, and to the
        // first to come, as the app starts or a workspace is made: the page before it is gone.
        // A pane whose thread isn't known yet has its view's place kept by the workspace's own
        // focus.
        let first_came = self.is_visible
            && (self.no_space_focus.contains_focused(window, cx)
                || self.focus_handle.is_focused(window))
            && self.focused_pane(cx).is_some();
        if (dropped_focus || first_came) && self.pending_focus.is_none() {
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
        for key in self.drawn_panes(cx) {
            let Some((_, _, pane)) = self.find_pane(key, cx) else {
                continue;
            };
            let machines = self.machines.read(cx);
            let item = machines.pane_item(key.machine, &pane.content, cx);
            if let Some(client) = machines.client(key.machine, cx) {
                client.update(cx, |client, cx| client.mark_pane_seen(pane.id, cx));
            }
            match item {
                Some(PaneItem::Thread(thread)) => {
                    if let Some(store) = self.machines.read(cx).projects(thread.machine, cx) {
                        store.update(cx, |store, cx| store.mark_viewed(thread.thread, cx));
                    }
                }
                Some(PaneItem::Terminal) if pane.agent.is_some() => {
                    cx.dismiss_system_notification(&key.notification_tag())
                        .detach();
                }
                _ => {}
            }
        }
    }

    pub fn set_visible(&mut self, is_visible: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.is_visible = is_visible;
        self.gather_tabs(cx);
        self.mark_visible_seen(window, cx);
        self.sync_hidden_panes(cx);
        cx.notify();
    }

    /// The threads of the panes on screen.
    pub(crate) fn drawn_threads(&self, cx: &App) -> Vec<ThreadKey> {
        self.drawn_panes(cx)
            .into_iter()
            .filter_map(|key| {
                let (_, _, pane) = self.find_pane(key, cx)?;
                match self.item_of(key.machine, &pane, cx)? {
                    PaneItem::Thread(thread) => Some(thread),
                    _ => None,
                }
            })
            .collect()
    }

    /// Whether a pane on screen shows the thread.
    pub fn shows_thread(&self, thread: ThreadKey, cx: &App) -> bool {
        self.is_visible && self.drawn_threads(cx).contains(&thread)
    }

    /// Whether the pane is on screen.
    pub fn shows_pane(&self, key: PaneKey, cx: &App) -> bool {
        self.is_visible && self.drawn_panes(cx).contains(&key)
    }

    /// Gives focus to the pane on screen.
    pub fn focus_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.focused_pane(cx) {
            Some(pane) => self.focus_pane(pane, window, cx),
            None => window.focus(&self.no_space_focus, cx),
        }
    }

    fn apply_pending_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = self.pending_focus
            && self.find_pane(pane, cx).is_some()
        {
            self.pending_focus = None;
            // Opened from elsewhere, it doesn't take the keys from what's on screen.
            if self.is_visible {
                self.focus_pane(pane, window, cx);
            } else {
                self.select_pane(pane, cx);
            }
        }
    }

    /// Makes the pane the one in focus, in the workspace and tab it's in, which show.
    fn select_pane(&mut self, key: PaneKey, cx: &mut Context<Self>) -> Option<Pane> {
        let (space, tab, pane) = self.find_pane(key, cx)?;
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
        if let Some(tab) = space.tabs.iter().find(|candidate| candidate.id == tab)
            && self.shown_in(key.machine, tab, pane.place()) != key.pane
        {
            self.show_in_place(key.machine, tab, key.pane);
        }
        if let Some(layout) = self.layouts.get_mut(&tab_key)
            && layout.focused() != pane.place()
        {
            layout.focus_pane(pane.place());
            self.zoomed.remove(&tab_key);
        }
        cx.notify();
        Some(pane)
    }

    /// Shows the pane's workspace and tab, and focuses it.
    pub fn focus_pane(&mut self, key: PaneKey, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.select_pane(key, cx) else {
            return;
        };
        match self.ensure_view(key, &pane.content, window, cx) {
            Some(view) => {
                let focus_handle = view.focus_handle(cx);
                if !focus_handle.contains_focused(window, cx) {
                    window.focus(&focus_handle, cx);
                }
            }
            None => window.focus(&self.focus_handle, cx),
        }
        self.finish_opening(key, window, cx);
        self.gather_tabs(cx);
        self.mark_visible_seen(window, cx);
    }

    pub(crate) fn activate_space(
        &mut self,
        key: SpaceKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        let Some(pane) = self
            .machines
            .read(cx)
            .client(key.machine, cx)
            .and_then(|client| {
                let (_, tab) = client.read(cx).spaces().tab(key.tab)?;
                self.focused_in(key.machine, tab)
            })
        else {
            return;
        };
        self.focus_pane(
            PaneKey {
                machine: key.machine,
                pane,
            },
            window,
            cx,
        );
    }
}

impl Render for SpacesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The window redraws when a drag ends, wherever it was dropped.
        if !cx.has_active_drag() {
            self.tab_drag = None;
            self.held_pane = None;
            self.target = None;
        }
        self.is_phone = crate::responsive::is_phone(window);
        let main = self.render_main(window, cx);
        // Drawn with what it draws, as switching tabs and workspaces happens in many places.
        self.sync_hidden_panes(cx);
        // Only what applies is handled, so the command palette lists only that.
        let has_tab = self.visible_tab(cx).is_some();
        let active_space = self.active_space.and_then(|key| self.space(key, cx));
        let has_space = active_space.is_some();
        let is_in_git = active_space.as_ref().and_then(worktree_source).is_some();
        v_flex()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .when(has_tab, |view| {
                view.on_action(cx.listener(Self::rename_visible_tab))
                    .on_action(cx.listener(Self::close_visible_tab))
                    .on_action(cx.listener(Self::save_visible_tab_layout))
            })
            .when(has_space, |view| {
                view.on_action(cx.listener(Self::close_active_space))
                    .on_action(cx.listener(Self::rename_active_space))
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
            .min_w_0()
            .bg(cx.theme().colors().editor_background)
            .on_drop(cx.listener(|this, _: &DraggedSplit, _, cx| this.drop_split(cx)))
            // A dragged tab is dropped wherever the pointer is, even past the window's edge,
            // where it's held to scroll.
            .on_drop(cx.listener(|this, dragged: &DraggedTab, window, cx| {
                this.drop_tab(*dragged, window, cx)
            }))
            .on_drag_move(cx.listener(Self::held_pane_moved))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    if let Some(drag) = &this.tab_drag {
                        let dragged = DraggedTab {
                            space: drag.space,
                            tab: drag.slide.item,
                        };
                        this.drop_tab(dragged, window, cx);
                    }
                    // A border stays where it was dragged, too: held level with the title bar
                    // or past the window's edge, it still follows the pointer along its axis.
                    this.drop_split(cx);
                }),
            )
            .child(main)
            // Over the panes, it takes the drop, so a terminal under the pointer doesn't take
            // the mouse's release as its own. The sidebar hears of its thread's by itself.
            .when(
                self.held_pane.is_some() || self.tab_drag.is_some() || self.target.is_some(),
                |view| {
                    view.child(
                        div()
                            .absolute()
                            .inset_0()
                            .on_drop(cx.listener(|this, _: &DraggedPane, window, cx| {
                                this.drop_held_pane(window, cx)
                            }))
                            .on_drop(cx.listener(|this, dragged: &DraggedTab, window, cx| {
                                this.drop_tab(*dragged, window, cx)
                            }))
                            .on_drop(|_: &crate::sidebar::DraggedThread, _, _| {}),
                    )
                },
            )
            .children(self.render_held_label(window, cx))
    }
}
