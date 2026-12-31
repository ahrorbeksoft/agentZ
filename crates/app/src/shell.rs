use std::cell::Cell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use crate::machines::{MachineId, Machines, MachinesEvent, ProjectKey, Scope, ThreadKey};
use crate::mcp_sign_in::McpSignInDialog;
use agentz_protocol::artifacts::ArtifactId;
use collections::{HashMap, HashSet};
use gpui::{
    AnyView, App, Context, Decorations, Entity, FocusHandle, Focusable, Subscription, Task, Window,
};
use projects::Thread;
use ui::{ContextMenu, PopoverMenuHandle, prelude::*};
use util::ResultExt as _;

use crate::agent_login::LoginDialog;
use crate::agent_view::AgentView;
use crate::app_settings::{AppSettingsStore, is_sidebar_hidden};
use crate::artifacts_list::ArtifactsList;
use crate::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::diagnostics;
use crate::diff_panel::{DiffPanel, UndoRevert};
use crate::edge_swipe::EdgeSwipe;
use crate::go_to_picker::Place;
use crate::panel_layouts::PanelLayouts;
use crate::project_switcher::ProjectSwitcher;
use crate::settings_page::{AccountDialog, SettingsPage};
use crate::sidebar::{Sidebar, SidebarEvent, UndoThreadAction};
use crate::terminal_thread_view::TerminalThreadView;
use crate::text_size;
use crate::top_row::TopRow;
use crate::user_account::UserAccountStore;
use crate::view_part::{ViewPart, still};
use crate::welcome::{Section, SectionButton, render_welcome};
use crate::window_decorations::{self, RoundedTopCorners as _};
use crate::{AddProject, CloneRepository, NewThread, OpenSettings};

mod account_menu;
pub(crate) mod artifact_pages;
mod attention;
mod back_stack;
#[cfg(target_family = "wasm")]
mod browser;
#[cfg_attr(not(any(test, target_family = "wasm")), allow(dead_code))]
mod browser_tab;
mod changes_panel;
#[cfg(test)]
mod connect_app_tests;
#[cfg(test)]
mod dialog_fit_tests;
mod dictation;
#[cfg(test)]
pub(crate) mod draft_tests;
mod drafts;
#[cfg(test)]
mod file_tabs_tests;
#[cfg(test)]
mod frame_cost_tests;
mod full_place;
#[cfg(test)]
mod go_to_tests;
mod kept_threads;
#[cfg(test)]
mod kept_threads_tests;
#[cfg(test)]
mod keyboard_tests;
#[cfg(test)]
mod mobile_gesture_tests;
mod mobile_header;
mod mobile_home;
mod mobile_layers;
mod mobile_pages;
#[cfg(test)]
mod mobile_route_tests;
#[cfg(test)]
mod mobile_sheet_tests;
#[cfg(test)]
mod mobile_tests;
mod mobile_thread_header;
#[cfg(test)]
mod mobile_thread_header_tests;
mod modal_layer;
#[cfg(test)]
mod modal_tests;
mod modals;
#[cfg(test)]
mod model_menu_tests;
#[cfg(test)]
mod narrow_tests;
mod navigation;
#[cfg(test)]
mod panel_places_tests;
#[cfg(test)]
mod panel_resize_tests;
mod panel_sizes;
#[cfg(test)]
mod panel_tab_tests;
#[cfg(test)]
mod panel_tests;
mod routes;
#[cfg(test)]
mod settings_sheet_tests;
mod sheets;
#[cfg(test)]
mod sheets_tests;
#[cfg(test)]
mod side_layout_tests;
mod side_panel;
#[cfg(test)]
mod side_panel_tests;
#[cfg(test)]
mod still_parts_tests;
#[cfg(test)]
mod switching_tests;
mod tabbed_panel;
#[cfg(test)]
mod tabbed_panel_tests;
#[cfg(test)]
mod terminal_tests;
mod terminals;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod thread_drop_tests;
mod thread_moves;
mod thread_places;
mod title_bar;
mod unreadable_files;
mod updates;

use attention::thread_from_notification_tag;
use sheets::UsageSheet;
use tabbed_panel::{DraggedPanelTab, MIN_THREAD_WIDTH, PanelTabDrag};

pub const KEY_CONTEXT: &str = "Shell";
/// How old a time the window shows, as "5m ago", can get.
const CLOCK_INTERVAL: Duration = Duration::from_secs(30);
pub use full_place::KEY_CONTEXT as FULL_PLACE_KEY_CONTEXT;
pub use tabbed_panel::{KEY_CONTEXT as SIDE_PANEL_KEY_CONTEXT, init_keys as init_side_panel_keys};

/// The project a draft opens in when there's no thread to show.
#[derive(Clone, Copy, Debug, PartialEq)]
enum DraftLanding {
    /// That of the sidebar's first thread.
    Latest,
    /// This one while it's there, or else as `Latest`.
    In(ProjectKey),
}

/// The thread shown, or one whose view holds messages queued for its agent.
struct OpenThread {
    view: ThreadView,
    _subscriptions: Vec<Subscription>,
}

#[derive(Clone)]
enum ThreadView {
    Agent(Entity<AgentView>),
    Terminal(Entity<TerminalThreadView>),
}

impl ThreadView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Agent(view) => view.focus_handle(cx),
            Self::Terminal(view) => view.focus_handle(cx),
        }
    }

    fn set_title(&self, title: SharedString, cx: &mut App) {
        match self {
            Self::Agent(view) => view.update(cx, |view, cx| view.set_title(title, cx)),
            Self::Terminal(view) => view.update(cx, |view, cx| view.set_title(title, cx)),
        }
    }

    fn set_has_agent(&self, has_agent: bool, cx: &mut App) {
        if let Self::Terminal(view) = self {
            view.update(cx, |view, cx| view.set_has_agent(has_agent, cx));
        }
    }

    fn set_archived(&self, is_archived: bool, cx: &mut App) {
        if let Self::Agent(view) = self {
            view.update(cx, |view, cx| view.set_archived(is_archived, cx));
        }
    }

    fn set_diff_open(&self, is_diff_open: bool, cx: &mut App) {
        match self {
            Self::Agent(view) => view.update(cx, |view, cx| view.set_diff_open(is_diff_open, cx)),
            Self::Terminal(view) => {
                view.update(cx, |view, cx| view.set_diff_open(is_diff_open, cx))
            }
        }
    }

    /// What the thread's header has beside its title, for the end of the line of tabs its own
    /// is in.
    fn render_tab_tools(&self, cx: &mut App) -> AnyElement {
        match self {
            Self::Agent(view) => view.update(cx, |view, cx| view.render_tab_tools(cx)),
            Self::Terminal(view) => view.update(cx, |view, cx| view.render_tab_tools(cx)),
        }
    }

    /// Adds what the menu on the thread's title in its header has to its own tab's.
    fn add_title_items(&self, menu: ContextMenu, cx: &mut Context<ContextMenu>) -> ContextMenu {
        match self {
            Self::Agent(view) => AgentView::add_title_items(view, menu, cx),
            Self::Terminal(view) => TerminalThreadView::add_title_items(view, menu, cx),
        }
    }

    /// Whether the thread is a tab of its own panel, which has its name in place of a header.
    fn set_own_tab(&self, is_own_tab: bool, cx: &mut App) {
        match self {
            Self::Agent(view) => view.update(cx, |view, cx| view.set_own_tab(is_own_tab, cx)),
            Self::Terminal(view) => view.update(cx, |view, cx| view.set_own_tab(is_own_tab, cx)),
        }
    }

    fn into_any_element(self) -> AnyElement {
        match self {
            // Its still parts are kept each on its own, as its composer is typed in.
            Self::Agent(view) => view.into_any_element(),
            Self::Terminal(view) => still(&view),
        }
    }
}

/// The modals opened over whatever has focus, which give it back when they close.
#[derive(Clone, Copy, Debug, PartialEq)]
enum OverlayKind {
    NewThread,
    AddProject,
    CloneProject,
    /// Add or edit a machine: over SSH in the app, by pairing in a browser.
    Machine,
    /// Add Skill's Import from Agents…, from Settings › Skills.
    ImportSkills,
    /// A composer's Add a secret, over its thread.
    AddSecret,
    ShortcutSheet,
    CommandPalette,
    GoTo,
    /// A project's Choose Icon, from its settings.
    ProjectIcon,
    /// A project's Choose File, from its settings.
    ProjectIconFile,
    /// Add Skill's Add from GitHub…, from Settings › Skills.
    GitHubSkills,
    /// Custom… in a snooze menu, which asks for how long.
    CustomSnooze,
    MoveThread,
    /// The sidebar foot's Update, listing what it reaches.
    UpdateDialog,
    /// Sign In / Create Account / Change Password / first-sync Merge modal.
    UserAccount,
    /// Connect an App, from Settings › Account or the palette.
    ConnectApp,
}

struct Overlay {
    kind: OverlayKind,
    view: AnyView,
    focus_handle: FocusHandle,
    /// What had focus, which gets it back, as Zed's modal layer gives it back. None for what
    /// the main area shows.
    previous_focus: Option<FocusHandle>,
    /// Whether something typed in it would go with a stray press beside it.
    holds_draft: Option<Box<dyn Fn(&App) -> bool>>,
    _subscriptions: Vec<Subscription>,
}

pub struct Shell {
    focus_handle: FocusHandle,
    machines: Entity<Machines>,
    /// Whether the window last drew as a phone, which has no side panel (`side_panel.rs`).
    is_phone: bool,
    /// Whether it had no room for the panel beside the thread: open, the panel fills it.
    lacks_panel_room: bool,
    /// Whether something else had the open thread's place as it was last drawn.
    was_thread_covered: bool,
    /// The threads on screen as it was last drawn, by themselves and as tabs.
    drawn_threads: Vec<ThreadKey>,
    sidebar: Entity<Sidebar>,
    update_button: Entity<crate::updates::UpdateButton>,
    /// A draft New Thread is making and its project, so another press doesn't make a second.
    starting_draft: Option<(ProjectKey, Task<()>)>,
    switcher_handle: PopoverMenuHandle<ProjectSwitcher>,
    artifacts_handle: PopoverMenuHandle<ArtifactsList>,
    /// What the Artifacts button's list opens at, once: a card's Show in List. Shared with the
    /// list's builder, which runs while the shell is being updated.
    artifact_to_select: Rc<Cell<Option<(MachineId, ArtifactId)>>>,
    /// A question, which shows in place of whatever else is open and gives it back.
    confirm_dialog: Option<(Entity<ConfirmDialog>, Subscription)>,
    /// Questions that opened by themselves while another was on screen.
    waiting_questions: VecDeque<ConfirmRequest>,
    /// What had focus in the dialog a question shows in place of.
    focus_under_confirm: Option<FocusHandle>,
    /// An agent's account dialog, over Settings.
    account_dialog: Option<(Entity<AccountDialog>, Subscription)>,
    /// A server's sign-in, over Settings or a thread's card (design/mcp-auth).
    mcp_sign_in: Option<(Entity<McpSignInDialog>, Subscription)>,
    /// A thread's login, over it while it's on screen (`Shell::shown_login`).
    login_dialog: Option<(ThreadKey, Entity<LoginDialog>, Subscription)>,
    overlay: Option<Overlay>,
    /// Shown as a sheet over the window while open.
    settings_page: Option<(Entity<SettingsPage>, Subscription)>,
    /// Usage or Stats, each a sheet of its own; one sheet shows at a time.
    usage_sheet: Option<(UsageSheet, Subscription)>,
    /// What had focus as a sheet opened, which gets it back as it closes.
    sheet_previous_focus: Option<FocusHandle>,
    open_threads: HashMap<ThreadKey, OpenThread>,
    /// The machines whose threads' panels have been checked against its list
    /// (`kept_threads.rs`).
    pruned_layouts: HashSet<MachineId>,
    /// The threads opened, most recent last, whose views are kept (`kept_threads.rs`).
    recent_threads: Vec<ThreadKey>,
    active_thread: Option<ThreadKey>,
    /// The active thread's project, kept for after the thread is deleted.
    active_project: Option<ProjectKey>,
    /// A draft to open once there's no thread to show and one can start, as
    /// t3code's index route drops into one: at launch, and after the open thread is deleted.
    pending_draft: Option<DraftLanding>,
    /// What has the active thread's place while the side panel is closed (`full_place.rs`).
    full_place: full_place::FullPlace,
    /// The active thread's changes while they're open.
    diff_panel: Option<Entity<DiffPanel>>,
    _diff_panel_events: Option<Vec<Subscription>>,
    /// The Changes of the other kept threads, and of a hidden panel, as they were left; they
    /// don't reload until shown (`changes_panel.rs`).
    hidden_diff_panels: HashMap<ThreadKey, (Entity<DiffPanel>, Vec<Subscription>)>,
    /// The views of the active thread's thread tabs (`tabbed_panel.rs`).
    panel_views: HashMap<ThreadKey, OpenThread>,
    /// A file Changes asked to view, opened as the panel next draws.
    pending_file_open: Option<(crate::machines::MachineId, std::path::PathBuf, Option<u32>)>,
    /// The viewers of the open threads' file tabs, by the thread whose panel has the tab
    /// (`tabbed_panel/file_tabs.rs`).
    panel_files: HashMap<
        (ThreadKey, crate::tabbed_panel::PanelTab),
        (Entity<crate::file_viewer::FileViewer>, Subscription),
    >,
    /// The threads' terminals: their views, and which each thread showed last (`terminals.rs`).
    terminals: terminals::Terminals,
    /// Each group's tab bar, where a dragged tab slides.
    panel_bars: HashMap<u64, tabbed_panel::PanelBar>,
    /// Each group's content's, which holds focus while anything in it has it.
    panel_group_focus: HashMap<u64, FocusHandle>,
    /// The groups whose shown tab just closed, or gave way to the tab here, which takes the
    /// focus if it was in the group.
    left_panel_tabs: Vec<(u64, Option<crate::tabbed_panel::PanelTab>)>,
    /// A tab of the tabbed panel being dragged.
    panel_tab_drag: Option<PanelTabDrag>,
    /// Where a thread held from the sidebar can go (`thread_places.rs`).
    thread_places: thread_places::ThreadPlaces,
    /// A tab just opened, which takes focus once its view is made.
    focus_panel_tab: Option<crate::tabbed_panel::PanelTab>,
    /// A tab's view closed, or the panel hid, and focus goes back to the thread if it was
    /// there.
    refocus_after_panel_close: bool,
    /// The focus was lost in the last frame (`Shell::focus_lost`).
    checks_focus: bool,
    /// The tabbed panel's, which holds focus while anything in it has it.
    panel_focus: FocusHandle,
    /// How wide what's at the window's top left is, over a header while the sidebar is closed,
    /// and the window's buttons at its top right, as last drawn ([`TopRow`]).
    top_left_width: Rc<Cell<Pixels>>,
    window_buttons_width: Rc<Cell<Pixels>>,
    /// The window's top left over the sidebar, which stays as it was drawn; its input is
    /// whether the window fills the screen.
    title_bar: Entity<ViewPart<Self, bool>>,
    /// Phone layout (`< 640px`): whether the active thread is pushed over the home list.
    mobile_showing_thread: bool,
    /// A file over a phone's thread.
    phone_file: Option<mobile_layers::PhoneFile>,
    /// Phone left-edge swipe back from a pushed thread (`design/mobile-view`, topic 14 A).
    edge_swipe: EdgeSwipe,
    /// A phone's dialog dragged down.
    modal_drag: crate::sheet_drag::SheetDrag,
    /// Files that couldn't be read, still to tell the user of (`unreadable_files.rs`).
    unreadable_files: unreadable_files::UnreadableFiles,
    /// Whether the overlay sidebar drawer is open where it can't sit inline: a touch tablet
    /// held upright, or a narrow desktop window.
    tablet_drawer_open: bool,
    _subscriptions: Vec<Subscription>,
    _clock: Task<()>,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let machines = Machines::global(cx);
        let sidebar = cx.new(Sidebar::new);
        let mut subscriptions = vec![
            cx.on_focus_lost(window, Self::focus_lost),
            cx.observe_in(
                &crate::dictation::session::DictationSession::global(cx),
                window,
                |this, session, _, cx| {
                    let session = session.read(cx);
                    // Once the microphone is off, a hidden target is only a kept view, as
                    // leaving the thread ordinarily leaves it: it may be closed with the
                    // others kept past their number.
                    if !session.is_active()
                        && let Some(target) = session.target_key()
                        && this.active_thread != Some(target)
                    {
                        this.trim_kept_threads(cx);
                    }
                    cx.notify();
                },
            ),
            cx.observe_in(&machines, window, |this, _, window, cx| {
                #[cfg(target_family = "wasm")]
                if !window.is_visible() {
                    this.sync_tab(window, cx);
                }
                this.forget_deleted_threads(cx);
                // Close views (and stop their agents) for threads that were deleted, removed
                // along with their project, or whose machine was removed. Archived threads stay
                // open, read-only.
                let threads: HashMap<ThreadKey, Option<Thread>> = this
                    .open_threads
                    .keys()
                    .chain(this.panel_views.keys())
                    .map(|key| (*key, this.thread(*key, cx)))
                    .collect();
                // A draft with text its machine doesn't have stays until it's made again there.
                let gone: Vec<_> = this
                    .open_threads
                    .iter()
                    .chain(&this.panel_views)
                    .filter(|(key, _)| this.is_deleted(**key, cx))
                    .filter_map(|(key, open_thread)| match &open_thread.view {
                        ThreadView::Agent(view) => Some((*key, view.clone())),
                        ThreadView::Terminal(_) => None,
                    })
                    .collect();
                let rescued: Vec<ThreadKey> = gone
                    .into_iter()
                    .filter(|(_, view)| view.update(cx, |view, cx| view.rescue_draft(cx)))
                    .map(|(key, _)| key)
                    .collect();
                let is_live = |key: ThreadKey| {
                    threads.get(&key).is_some_and(Option::is_some) || rescued.contains(&key)
                };
                for key in threads.keys().filter(|key| !is_live(**key)) {
                    if this.is_deleted(*key, cx) {
                        PanelLayouts::forget(*key, cx);
                    }
                }
                this.open_threads.retain(|key, _| is_live(*key));
                // One whose machine is off or removed keeps its tab, with a view of that machine
                // once it's back.
                let tab_views = this.panel_views.len();
                this.panel_views.retain(|key, _| is_live(*key));
                if this.panel_views.len() < tab_views {
                    this.refocus_after_panel_close = true;
                }
                let machines = this.machines.read(cx);
                let states: Vec<(ThreadView, SharedString, bool, bool)> = this
                    .open_threads
                    .iter()
                    .chain(&this.panel_views)
                    .filter_map(|(key, open_thread)| {
                        let thread = threads.get(key)?.as_ref()?;
                        let has_agent = machines.projects(key.machine, cx).is_some_and(|store| {
                            store.read(cx).terminal_agent(key.thread).is_some()
                        });
                        Some((
                            open_thread.view.clone(),
                            thread.title.clone().into(),
                            thread.archived_at.is_some(),
                            has_agent,
                        ))
                    })
                    .collect();
                let closed_active_thread = this
                    .active_thread
                    .is_some_and(|thread_id| !is_live(thread_id));
                if closed_active_thread {
                    this.active_thread = None;
                    this.mobile_showing_thread = false;
                    // Deferred: the change may have come from the sidebar itself.
                    let sidebar = this.sidebar.clone();
                    cx.defer(move |cx| {
                        sidebar.update(cx, |sidebar, cx| sidebar.set_active_thread(None, cx))
                    });
                }
                for (view, title, is_archived, has_agent) in states {
                    view.set_title(title, cx);
                    view.set_archived(is_archived, cx);
                    view.set_has_agent(has_agent, cx);
                }
                // Focus was in the closed thread's view. Without moving it here, actions such as
                // New Thread would be dispatched from the window's root, above the shell's
                // handlers, and do nothing.
                if closed_active_thread {
                    // A sheet or a dialog keeps it, and gives it to the shell as it closes.
                    if this.has_sheet() {
                        this.sheet_previous_focus = None;
                    } else if this.shown_modal(cx).is_none() {
                        window.focus(&this.focus_handle, cx);
                    }
                    // As t3code after deleting the open thread: the project's next thread, or
                    // else a draft there. After the sidebar is told above.
                    let project = this.active_project.take();
                    let next = project.and_then(|project| this.latest_thread_in(project, cx));
                    cx.defer_in(window, move |this, window, cx| {
                        if this.active_thread.is_some() {
                            return;
                        }
                        // On the phone the list is the landing: nothing else opens over it.
                        if crate::responsive::has_phone_chrome(window) {
                            return;
                        }
                        match next.filter(|_| !this.has_sheet()) {
                            Some(next) => this.open_thread(next, window, cx),
                            None => {
                                this.pending_draft =
                                    Some(project.map_or(DraftLanding::Latest, DraftLanding::In));
                                this.open_pending_draft(window, cx);
                            }
                        }
                    });
                } else if let Some(thread) = this.active_thread {
                    // A terminal thread belongs to where its shell is now.
                    this.active_project = this.project_of(thread, cx);
                }
                // Tabs of deleted threads and ended terminals leave the panel.
                this.follow_terminals(cx);
                this.sync_panel(cx);
                this.open_pending_draft(window, cx);
                this.mark_shown_threads_viewed(window, cx);
                this.tell_of_own_unreadable_files(window, cx);
                cx.notify();
            }),
            cx.subscribe_in(
                &machines,
                window,
                |this, _, event, window, cx| match event {
                    MachinesEvent::NeedsAttention(thread, status) => {
                        this.notify_attention(*thread, *status, window, cx)
                    }
                    MachinesEvent::Archiving(thread) => {
                        this.open_draft_after_archiving(*thread, window, cx)
                    }
                    // The sidebar offers to undo it, or says it was refused.
                    MachinesEvent::Undoable(..)
                    | MachinesEvent::Refused(_)
                    | MachinesEvent::TitleFailed(_) => {}
                    MachinesEvent::MovesNow(thread) => this.save_unsent_text_of(*thread, cx),
                    MachinesEvent::ThreadMoved { from, to } => {
                        this.follow_moved_thread(*from, *to, window, cx)
                    }
                    // A page asked for its thread, as clicking a notification does.
                    MachinesEvent::ShowThread(thread) => {
                        window.activate_window();
                        cx.activate(true);
                        this.clear_way(window, cx);
                        this.go_to(Place::Thread(*thread), window, cx);
                        if this.thread(*thread, cx).is_some() {
                            this.show_own_thread(cx);
                        }
                    }
                    MachinesEvent::ArtifactPublished(machine, artifact) => {
                        this.open_published_artifact(*machine, artifact, window, cx)
                    }
                    MachinesEvent::UnreadableFiles(machine, files) => {
                        let label = this.machine_label_elsewhere(*machine, cx);
                        this.tell_of_unreadable_files(label, files.clone(), window, cx)
                    }
                },
            ),
            cx.observe_window_bounds(window, |_, window, cx| {
                crate::main_window::remember_place(window, cx)
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    crate::dictation::window_activated(cx);
                    crate::telemetry::window_activated(cx);
                    #[cfg(target_os = "macos")]
                    crate::dictation::fn_key::window_activated(cx);
                }
                // Its modifiers aren't followed once another window or app is typed in.
                if !window.is_window_active() {
                    this.sidebar
                        .update(cx, |sidebar, cx| sidebar.hide_jump_hints(cx));
                }
                this.mark_shown_threads_viewed(window, cx)
            }),
            // t3code's notice takes Cmd-Z even in a text field until another key is pressed.
            cx.observe_keystrokes(|this, event, _, cx| {
                let keystroke = &event.keystroke;
                if keystroke.key != "z" || keystroke.modifiers != gpui::Modifiers::secondary_key(cx)
                {
                    this.sidebar
                        .update(cx, |sidebar, _| sidebar.release_undo_shortcut());
                    if let Some(panel) = &this.diff_panel {
                        panel.update(cx, |panel, _| panel.release_undo_shortcut());
                    }
                }
            }),
            cx.subscribe_in(&sidebar, window, |this, _, event, window, cx| match event {
                SidebarEvent::OpenThread(thread_id) => this.open_thread(*thread_id, window, cx),
                SidebarEvent::OpenProjectSettings(project_id) => {
                    this.open_project_settings(*project_id, window, cx)
                }
                SidebarEvent::CustomSnooze(threads) => {
                    this.open_custom_snooze(threads.clone(), window, cx)
                }
                SidebarEvent::MoveToMachine(thread) => {
                    this.open_move_dialog(*thread, None, window, cx)
                }
                SidebarEvent::FocusMain => this.focus_main(window, cx),
                SidebarEvent::Refresh => this.mobile_refresh_all(cx),
                SidebarEvent::LetGoOutside(carried) => {
                    this.drop_carried_thread(*carried, window, cx)
                }
            }),
            // With the theme mode set to System, the theme follows macOS's appearance.
            cx.observe_window_appearance(window, |_, _, cx| {
                AppSettingsStore::global(cx).update(cx, |store, cx| store.reapply_theme(cx));
            }),
            // Pages an artifact publishes take the app's theme, live (`design/artifacts`).
            cx.observe_global::<theme::GlobalTheme>(|this, cx| this.push_page_theme(cx)),
            cx.observe_global::<crate::thread_markdown::CopiedThread>(|this, cx| {
                if this.is_phone {
                    this.sidebar
                        .update(cx, |sidebar, cx| sidebar.show_note("Copied the thread", cx));
                    cx.notify();
                }
            }),
            // Turning chats off or on changes what the pages list.
            cx.observe(&AppSettingsStore::global(cx), |this, _, cx| {
                this.push_page_theme(cx);
                // The panels' widths may follow another setting now.
                cx.notify();
            }),
            // A panel's width was dragged or put back.
            cx.observe(&PanelLayouts::global(cx), |_, _, cx| cx.notify()),
        ];
        if let Some(account) = crate::user_account::UserAccountStore::try_global(cx) {
            subscriptions.push(cx.observe(&account, |_, _, cx| cx.notify()));
        }
        // Clicking a notification is the user asking for that thread, so it may come forward.
        let shell = cx.entity().downgrade();
        let window_handle = window.window_handle();
        cx.on_system_notification_response(move |response, cx| {
            let Some(thread) = thread_from_notification_tag(&response.tag) else {
                return;
            };
            let shell = shell.clone();
            window_handle
                .update(cx, |_, window, cx| {
                    window.activate_window();
                    shell
                        .update(cx, |shell, cx| {
                            shell.clear_way(window, cx);
                            shell.open_thread(thread, window, cx);
                            if shell.thread(thread, cx).is_some() {
                                shell.show_own_thread(cx);
                            }
                        })
                        .ok();
                })
                .log_err();
            cx.activate(true);
        });
        subscriptions.push(Self::take_escape_first(window, cx));
        let update_button = cx.new(crate::updates::UpdateButton::new);
        subscriptions.extend(Self::follow_updates(&update_button, window, cx));
        // Machines give it to each server as it connects, and the observers above as it
        // changes.
        artifact_pages::push_page_theme(&machines, cx);
        cx.defer_in(window, Self::tell_of_own_unreadable_files);
        Self {
            focus_handle: cx.focus_handle(),
            machines,
            is_phone: crate::responsive::has_phone_chrome(window),
            lacks_panel_room: false,
            was_thread_covered: false,
            drawn_threads: Vec::new(),
            sidebar,
            update_button,
            starting_draft: None,
            switcher_handle: PopoverMenuHandle::default(),
            artifacts_handle: PopoverMenuHandle::default(),
            artifact_to_select: Rc::default(),
            confirm_dialog: None,
            waiting_questions: VecDeque::new(),
            focus_under_confirm: None,
            account_dialog: None,
            mcp_sign_in: None,
            login_dialog: None,
            overlay: None,
            settings_page: None,
            usage_sheet: None,
            sheet_previous_focus: None,
            open_threads: HashMap::default(),
            pruned_layouts: HashSet::default(),
            recent_threads: Vec::new(),
            active_thread: None,
            active_project: None,
            pending_draft: Some(DraftLanding::Latest),
            full_place: full_place::FullPlace::default(),
            diff_panel: None,
            _diff_panel_events: None,
            hidden_diff_panels: HashMap::default(),
            panel_files: HashMap::default(),
            pending_file_open: None,
            terminals: terminals::Terminals::default(),
            panel_views: HashMap::default(),
            panel_bars: HashMap::default(),
            panel_group_focus: HashMap::default(),
            left_panel_tabs: Vec::new(),
            panel_tab_drag: None,
            thread_places: Default::default(),
            focus_panel_tab: None,
            refocus_after_panel_close: false,
            checks_focus: false,
            panel_focus: cx.focus_handle(),
            top_left_width: Rc::default(),
            window_buttons_width: Rc::default(),
            title_bar: ViewPart::new(
                |shell, _, window, cx| shell.render_title_bar(true, window, cx),
                cx,
            ),
            mobile_showing_thread: false,
            phone_file: None,
            edge_swipe: EdgeSwipe::default(),
            modal_drag: Default::default(),
            unreadable_files: Default::default(),
            tablet_drawer_open: false,
            _subscriptions: subscriptions,
            // "5m ago", and when a limit resets, are true again wherever they show, which
            // nothing else may draw again meanwhile.
            _clock: cx.spawn_in(window, async move |_, cx| {
                loop {
                    cx.background_executor().timer(CLOCK_INTERVAL).await;
                    if cx.update(|window, _| window.refresh()).is_err() {
                        break;
                    }
                }
            }),
        }
    }

    /// The app's copy of a thread on any machine.
    fn thread(&self, key: ThreadKey, cx: &App) -> Option<Thread> {
        self.machines
            .read(cx)
            .projects(key.machine, cx)?
            .read(cx)
            .thread(key.thread)
            .cloned()
    }

    /// Whether the thread is gone from its machine, as the machine says once it has loaded.
    fn is_deleted(&self, key: ThreadKey, cx: &App) -> bool {
        let Some(store) = self.machines.read(cx).projects(key.machine, cx) else {
            return false;
        };
        let store = store.read(cx);
        store.has_snapshot() && store.thread(key.thread).is_none()
    }

    /// With no thread open. Before the first project, Zed's Welcome page.
    /// Otherwise a draft is opening, as t3code's index route opens one, so nothing shows
    /// meanwhile. With no agent on any machine Welcome stays, to install one; with none where
    /// the draft would start, what to do.
    fn render_no_thread(&self, cx: &mut Context<Self>) -> AnyElement {
        // A browser paired with no machine yet has nothing to wait for: it's welcomed, to add
        // one.
        if cfg!(target_family = "wasm") && self.machines.read(cx).clients().is_empty() {
            return self.render_welcome(cx).into_any_element();
        }
        let has_session = Machines::local(cx)
            .read(cx)
            .projects()
            .read(cx)
            .has_snapshot();
        #[cfg(target_family = "wasm")]
        if self.has_pending_browser_route() {
            return div().into_any_element();
        }
        if !has_session || self.starting_draft.is_some() {
            return div().into_any_element();
        }
        if self.machines.read(cx).project_groups(cx).is_empty() || !self.has_agent(cx) {
            return self.render_welcome(cx).into_any_element();
        }
        render_no_thread_selected().into_any_element()
    }

    /// The thread's area with no thread in it, whose top still moves the window.
    fn render_empty_area(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .relative()
            .size_full()
            .child(self.render_no_thread(cx))
            .child(
                crate::top_row::moves_window(div().id("empty-top-row"))
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(title_bar::TITLE_BAR_HEIGHT),
            )
            .into_any_element()
    }

    /// Whether an agent is installed on any machine.
    fn has_agent(&self, cx: &App) -> bool {
        self.machines
            .read(cx)
            .clients()
            .iter()
            .any(|client| self.default_agent(client.read(cx).machine(), cx).is_some())
    }

    fn render_welcome(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = &self.focus_handle;
        let has_agent = self.has_agent(cx);
        // Folders are a machine's, so a browser with none adds one first.
        let has_machine = !self.machines.read(cx).clients().is_empty();
        let is_signed_in = crate::user_account::UserAccountStore::try_global(cx)
            .is_some_and(|account| account.read(cx).is_signed_in());
        let get_started = Section::new("Get started")
            .when(has_machine, |section| {
                section
                    .button(SectionButton::for_action(
                        "Add Project…",
                        IconName::FolderOpen,
                        &AddProject,
                        focus,
                        cx,
                    ))
                    .button(SectionButton::for_action(
                        "Clone Repository…",
                        IconName::GitBranch,
                        &CloneRepository,
                        focus,
                        cx,
                    ))
            })
            .when(!has_agent && has_machine, |section| {
                section.button(SectionButton::new(
                    "Install an Agent…",
                    IconName::Sparkle,
                    cx.listener(|this, _, window, cx| {
                        let machine = Machines::local(cx).read(cx).machine();
                        this.open_machine_registry(machine, window, cx)
                    }),
                ))
            })
            // After what gets a thread going; with no machine it's still the first.
            .when(!is_signed_in, |section| {
                section.button(SectionButton::new(
                    "Sign In…",
                    IconName::Person,
                    cx.listener(|this, _, window, cx| {
                        this.open_user_account_modal(
                            crate::user_account_modal::UserAccountModalMode::SignIn,
                            window,
                            cx,
                        )
                    }),
                ))
            })
            .button(SectionButton::new(
                "Add Machine…",
                IconName::Server,
                cx.listener(|this, _, window, cx| this.open_machine_modal(None, window, cx)),
            ))
            .button(SectionButton::for_action(
                "Settings",
                IconName::Settings,
                &OpenSettings,
                focus,
                cx,
            ));
        render_welcome("agents-welcome", "Welcome to agentZ", [get_started])
    }
}

impl Focusable for Shell {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

gpui::actions!(
    artifacts,
    [
        /// Opens the artifacts page in the browser, at All artifacts.
        ShowAll,
    ]
);

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(target_family = "wasm")]
        {
            self.sync_route(window, cx);
            self.sync_phone_history(window, cx);
            self.sync_tab(window, cx);
        }
        self.sync_window(window, cx);
        ui::utils::set_touch_sizes(crate::responsive::has_phone_chrome(window), cx);
        let background = cx.theme().colors().background;
        let text_color = cx.theme().colors().text;
        let main_background = cx.theme().colors().editor_background;
        let sheet = self.shown_sheet();
        let sidebar_is_drawer = crate::responsive::sidebar_is_drawer(window);
        if !sidebar_is_drawer && self.tablet_drawer_open {
            self.tablet_drawer_open = false;
        }
        let show_inline_sidebar = self.shows_inline_sidebar(window, cx);
        self.sync_login_dialog(cx);
        self.check_lost_focus(window, cx);
        self.prepare_panel(window, cx);
        self.prepare_full_place(window, cx);
        let panel = self.side_panel(cx);
        let active_view = self
            .active_thread
            .and_then(|thread_id| self.open_threads.get(&thread_id))
            .map(|open_thread| open_thread.view.clone());
        // The panels shrink toward their minimums before anything hides (`design/panels`,
        // topic 4 B).
        let widths = self.set_widths(window, cx);
        let fitted = self.prepare_thread_places(widths, window, cx);
        let sidebar_width = fitted.sidebar;
        let content_width = widths.window - sidebar_width;
        let panel_fits_beside = widths.panel_fits_beside();
        let changes = self.changes_in_sight(cx);
        let undo_revert_available = changes.is_some_and(|panel| panel.read(cx).can_undo_revert());
        let undo_revert_notice = changes.is_some_and(|panel| panel.read(cx).has_undo_notice());
        // Beside the thread, or filling its area when full screen or when there's no room.
        let is_panel_full = panel.is_some() && self.is_panel_full(cx);
        let is_phone_shell = crate::responsive::has_phone_chrome(window);
        self.set_top_row(show_inline_sidebar, is_phone_shell, window, cx);
        let is_agent_panel_undocked =
            widths.undocks_agent_panel() || self.side_room_undocks_agent_panel(window, cx);
        if let Some(ThreadView::Agent(view)) = &active_view {
            view.update(cx, |view, _| {
                view.set_in_mobile_shell(is_phone_shell);
                view.set_undocked(is_agent_panel_undocked);
            });
        }
        self.sync_hidden_terminal_threads(self.is_thread_covered(cx), cx);
        let decorations = window_decorations::frame(window);
        text_size::apply(window, cx);

        let shell = v_flex()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::under_dialogs(Self::open_folder)))
            .on_action(cx.listener(Self::under_dialogs(Self::clone_repository)))
            .on_action(cx.listener(Self::under_dialogs(Self::new_thread)))
            .when(Machines::chats_enabled(cx), |shell| {
                shell.on_action(cx.listener(Self::under_dialogs(Self::new_chat)))
            })
            .on_action(cx.listener(Self::under_dialogs(Self::open_settings)))
            .on_action(cx.listener(Self::under_dialogs(Self::open_dictation_settings)))
            .on_action(cx.listener(Self::under_dialogs(Self::open_usage)))
            .on_action(cx.listener(Self::under_dialogs(Self::open_stats)))
            // Once the account's server lets apps in.
            .when(
                UserAccountStore::try_global(cx)
                    .is_some_and(|account| account.read(cx).may_offer_apps()),
                |shell| shell.on_action(cx.listener(Self::under_dialogs(Self::connect_app))),
            )
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(|_: &crate::ResetLayout, _, cx| PanelLayouts::reset_sizes(cx))
            // A phone has no side panel.
            .when(!is_phone_shell, |shell| {
                shell.on_action(cx.listener(Self::under_dialogs(Self::toggle_side_panel)))
            })
            .on_action(cx.listener(Self::under_dialogs(Self::toggle_project_switcher)))
            // The open thread's.
            .on_action(cx.listener(Self::under_dialogs(Self::toggle_diff)))
            .on_action(cx.listener(Self::under_dialogs(Self::toggle_terminal)))
            .on_action(cx.listener(Self::under_dialogs(Self::browse_files)))
            .on_action(cx.listener(Self::under_dialogs(Self::open_in_editor)))
            // The sidebar's cards.
            .on_action(cx.listener(Self::under_dialogs(Self::open_card)))
            .on_action(cx.listener(Self::under_dialogs(Self::open_previous_card)))
            .on_action(cx.listener(Self::under_dialogs(Self::open_next_card)))
            .on_modifiers_changed(cx.listener(Self::modifiers_changed))
            // While the sidebar's undo notice shows, where it can be seen.
            .when(
                self.settings_page.is_none()
                    && !is_sidebar_hidden(cx)
                    && self.sidebar.read(cx).has_undo_notice(),
                |shell| {
                    shell
                        .on_action(cx.listener(|this, _: &UndoThreadAction, _, cx| {
                            this.sidebar
                                .update(cx, |sidebar, cx| sidebar.undo_thread_actions(cx))
                        }))
                        .capture_action(cx.listener(|this, _: &text_input::Undo, _, cx| {
                            if this.sidebar.read(cx).undo_claims_shortcut() {
                                cx.stop_propagation();
                                this.sidebar
                                    .update(cx, |sidebar, cx| sidebar.undo_thread_actions(cx));
                            }
                        }))
                },
            )
            // While Changes shows Undo Revert; its toast's Cmd-Z reaches into text fields until
            // another key is pressed, as the sidebar undo's does.
            .when(undo_revert_available, |shell| {
                shell.on_action(cx.listener(|this, _: &UndoRevert, window, cx| {
                    let undone = this.diff_panel.as_ref().is_some_and(|panel| {
                        panel.update(cx, |panel, cx| panel.undo_revert(window, cx))
                    });
                    if undone {
                        cx.stop_propagation();
                    }
                }))
            })
            .when(undo_revert_notice, |shell| {
                shell.capture_action(cx.listener(|this, _: &text_input::Undo, window, cx| {
                    let claims = this
                        .diff_panel
                        .as_ref()
                        .is_some_and(|panel| panel.read(cx).undo_claims_shortcut());
                    if claims && let Some(panel) = &this.diff_panel {
                        let undone = panel.update(cx, |panel, cx| panel.undo_revert(window, cx));
                        if undone {
                            cx.stop_propagation();
                        }
                    }
                }))
            })
            .on_action(cx.listener(Self::toggle_shortcuts))
            .on_action(text_size::increase)
            .on_action(text_size::decrease)
            .on_action(text_size::reset)
            .on_action(cx.listener(Self::toggle_command_palette))
            .on_action(cx.listener(Self::toggle_go_to))
            .on_action(cx.listener(|this, _: &ShowAll, _, cx| {
                if let Some(home) = this.machines.read(cx).artifacts_home_link(None, cx) {
                    cx.open_url(&home);
                }
            }))
            .on_action(cx.listener(Self::under_dialogs(Self::show_artifact_in_list)))
            .on_action(|_: &diagnostics::ToggleFpsOverlay, window, _| {
                window.cycle_debug_frame_overlay_mode()
            })
            .on_action(|_: &diagnostics::ResetFrameOverlayStats, window, _| {
                window.reset_debug_frame_overlay_stats()
            })
            .on_action(|_: &diagnostics::DumpInputLatencyHistogram, window, cx| {
                diagnostics::dump_input_latency_histogram(window, cx)
            })
            .on_drag_move(cx.listener(Self::drag_tabbed_panel_edge))
            // A tab let go of anywhere: where it was aimed, or back in its place.
            .on_drop(cx.listener(|this, _: &DraggedPanelTab, _, cx| this.drop_panel_tab(cx)))
            .on_drag_move(cx.listener(Self::drag_sidebar_edge))
            .on_drag_move(cx.listener(Self::held_thread_moved))
            .relative()
            .size_full()
            .bg(background)
            .map(|shell| match decorations {
                Decorations::Client { tiling } => shell.rounded_top_corners(tiling),
                Decorations::Server => shell,
            })
            .text_color(text_color)
            .font_ui(cx)
            .text_ui(cx)
            .map(|shell| {
                let is_touch = crate::responsive::is_touch_layout(window);

                if is_phone_shell {
                    return shell.child(self.render_mobile_agents_page(
                        main_background,
                        window,
                        cx,
                    ));
                }

                let show_sidebar_drawer = sidebar_is_drawer && self.tablet_drawer_open;

                shell.child(
                    h_flex()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .child(self.measure_thread_area())
                        .when(show_inline_sidebar, |row| {
                            row.child(self.render_inline_sidebar(sidebar_width, window, cx))
                        })
                        // Full, the panel has the thread as one of its tabs.
                        .when(!is_panel_full, |row| {
                            row.child(
                                div()
                                    .flex_1()
                                    .min_w(if sidebar_is_drawer {
                                        px(0.)
                                    } else {
                                        MIN_THREAD_WIDTH.min(content_width)
                                    })
                                    .h_full()
                                    .bg(main_background)
                                    .map(|area| TopRow::get(cx).round_thread(area))
                                    .child(self.render_thread_area(content_width, window, cx)),
                            )
                        })
                        .when(panel.is_none(), |row| {
                            row.children(self.render_closed_side(fitted.changes, cx))
                        })
                        .when_some(panel, |row, (_, tabs)| {
                            row.child(self.render_tabbed_panel(
                                &tabs,
                                tabbed_panel::PanelPlacement {
                                    is_full_screen: is_panel_full,
                                    fits_beside: panel_fits_beside,
                                    width: fitted.changes,
                                    is_touch,
                                },
                                window,
                                cx,
                            ))
                        })
                        .when(show_sidebar_drawer, |row| {
                            row.child(self.render_sidebar_drawer(cx))
                        })
                        // Over the header that starts there, or the drawer's dim.
                        .when(!show_inline_sidebar, |row| {
                            row.child(self.render_top_left(window, cx))
                        })
                        .children(self.render_top_right(window, cx)),
                )
            })
            .children(self.render_dictation_pill(cx))
            .children(self.render_refusal_notice(window, cx))
            .when_some(sheet, |shell, (name, sheet)| {
                shell
                    .children(self.render_title_bar_dim(window))
                    .child(self.render_sheet(name, sheet, window, cx))
            })
            .children(self.render_modal_layer(window, cx))
            // After restarting into an update, for a while (`design/updates/` topic 6 C).
            .children(crate::updates::render_updated_notice(cx))
            // Over everything, just under the top row, for a moment after a change.
            .children(text_size::render_pill(
                title_bar::TITLE_BAR_HEIGHT + px(14.),
                cx,
            ));
        window_decorations::client_side_decorations(shell, window, cx)
    }
}

fn render_no_thread_selected() -> impl IntoElement {
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap_2()
        .child(Label::new("Select a thread, or start a new one").color(Color::Muted))
        .child(
            Button::new("start-thread", "New Thread")
                .style(ButtonStyle::Outlined)
                .on_click(|_, window, cx| window.dispatch_action(Box::new(NewThread), cx)),
        )
}

/// In "All projects" a new project simply appears; otherwise this switches to it so it isn't
/// added out of sight.
fn reveal_project(machines: &Entity<Machines>, project: ProjectKey, cx: &mut App) {
    let machines = machines.read(cx);
    if machines.scope(cx) != Scope::All
        && let Some(group) = machines.group_of(project.machine, project.project, cx)
    {
        Machines::set_scope(Scope::Group(group.key), cx);
    }
}
