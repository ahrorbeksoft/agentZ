use std::cell::Cell;
use std::rc::Rc;

use crate::machines::{MachineId, Machines, MachinesEvent, ProjectKey, Scope, ThreadKey};
use crate::mcp_sign_in::McpSignInDialog;
use agentz_protocol::artifacts::ArtifactId;
use collections::HashMap;
use gpui::{
    AnyView, App, Context, Decorations, DragMoveEvent, Entity, FocusHandle, Focusable, MouseButton,
    Subscription, Task, Window,
};
use projects::Thread;
use ui::{PopoverMenuHandle, prelude::*};
use util::ResultExt as _;

use crate::add_project_modal::AddProjectModal;
use crate::agent_view::{AgentView, RESIZE_EDGE_SIZE};
use crate::app_settings::{AppSettingsStore, is_sidebar_hidden};
use crate::artifacts_list::ArtifactsList;
use crate::confirm_dialog::ConfirmDialog;
use crate::diagnostics;
use crate::diff_panel::{DiffPanel, UndoRevert};
use crate::go_to_picker::Place;
use crate::new_thread_modal::NewThreadModal;
use crate::project_switcher::ProjectSwitcher;
use crate::settings_page::{AccountDialog, ImportSkillsDialog, SettingsPage};
use crate::sidebar::{SIDEBAR_WIDTH, Sidebar, SidebarEvent, UndoThreadAction};
use crate::spaces_view::{PaneKey, SpacesView, SpacesViewEvent};
use crate::terminal_thread_view::TerminalThreadView;
use crate::text_size;
use crate::welcome::{Section, SectionButton, render_welcome};
use crate::window_decorations::{self, RoundedTopCorners as _};
use crate::worktree_modal::WorktreeModal;
use crate::{NewThread, OpenFolder, OpenSettings};

mod artifact_pages;
mod attention;
#[cfg(target_family = "wasm")]
mod browser;
mod changes_panel;
#[cfg(test)]
mod draft_tests;
mod drafts;
#[cfg(test)]
mod go_to_tests;
mod kept_threads;
#[cfg(test)]
mod kept_threads_tests;
mod mobile_header;
mod mobile_home;
#[cfg(test)]
mod mobile_route_tests;
#[cfg(test)]
mod mobile_tests;
#[cfg(test)]
mod modal_tests;
mod modals;
#[cfg(test)]
mod model_menu_tests;
mod navigation;
mod routes;
#[cfg(test)]
mod settings_sheet_tests;
mod sheets;
#[cfg(test)]
mod sheets_tests;
#[cfg(test)]
mod switching_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod thread_drop_tests;
mod title_bar;
mod updates;

use attention::thread_from_notification_tag;
use changes_panel::{DiffLayout, DraggedDiffEdge, MIN_DIFF_PANEL_WIDTH, MIN_THREAD_WIDTH};
use sheets::UsageSheet;

pub const KEY_CONTEXT: &str = "Shell";

/// The title bar's tabs: one thread full screen, or herdr's workspaces of panes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MainView {
    Agents,
    Workspaces,
}

/// The project a draft opens in when the Agents view has no thread to show.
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

    fn into_any_element(self) -> AnyElement {
        match self {
            Self::Agent(view) => view.into_any_element(),
            Self::Terminal(view) => view.into_any_element(),
        }
    }
}

/// The modals opened over whatever has focus, which give it back when they close.
#[derive(Clone, Copy, Debug, PartialEq)]
enum OverlayKind {
    ShortcutSheet,
    CommandPalette,
    GoTo,
    SaveLayout,
    /// A project's Choose icon, from its settings.
    ProjectIcon,
    /// A project's Choose file, from its settings.
    ProjectIconFile,
    /// Add Skill's Add from GitHub…, from Settings › Skills.
    GitHubSkills,
    /// Custom… in a snooze menu, which asks for how long.
    CustomSnooze,
    /// The title bar's Update, listing what it reaches.
    UpdateDialog,
    /// Sign In / Create Account / Change Password / first-sync Merge modal.
    UserAccount,
}

struct Overlay {
    kind: OverlayKind,
    view: AnyView,
    /// What had focus, which gets it back, as Zed's modal layer gives it back.
    previous_focus: Option<FocusHandle>,
    _subscription: Subscription,
}

pub struct Shell {
    focus_handle: FocusHandle,
    machines: Entity<Machines>,
    view: MainView,
    sidebar: Entity<Sidebar>,
    spaces_view: Entity<SpacesView>,
    update_button: Entity<crate::updates::UpdateButton>,
    /// A draft New Thread is making, so another press doesn't make a second, and whether it
    /// belongs to a Workspaces pane (so opening a thread in Agents view cancels only Agents drafts).
    _starting_draft: Option<(bool, Task<()>)>,
    switcher_handle: PopoverMenuHandle<ProjectSwitcher>,
    artifacts_handle: PopoverMenuHandle<ArtifactsList>,
    /// What the Artifacts button's list opens at, once: a card's Show in List. Shared with the
    /// list's builder, which runs while the shell is being updated.
    artifact_to_select: Rc<Cell<Option<(MachineId, ArtifactId)>>>,
    new_thread_modal: Option<(Entity<NewThreadModal>, Vec<Subscription>)>,
    add_project_modal: Option<(Entity<AddProjectModal>, Vec<Subscription>)>,
    worktree_modal: Option<(Entity<WorktreeModal>, Vec<Subscription>)>,
    /// Add or edit a machine: over SSH in the app, by pairing in a browser.
    machine_modal: Option<(AnyView, Subscription)>,
    confirm_dialog: Option<(Entity<ConfirmDialog>, Subscription)>,
    /// An agent's account dialog, over Settings. A confirmation it asks for shows in its place.
    account_dialog: Option<(Entity<AccountDialog>, Subscription)>,
    /// Add Skill's Import from Agents… dialog, over Settings.
    import_skills_dialog: Option<(Entity<ImportSkillsDialog>, Subscription)>,
    /// A server's sign-in, over Settings or a thread's card (design/mcp-auth).
    mcp_sign_in: Option<(Entity<McpSignInDialog>, Subscription)>,
    overlay: Option<Overlay>,
    /// Shown as a sheet over the window while open.
    settings_page: Option<(Entity<SettingsPage>, Subscription)>,
    /// Usage or Stats, each a sheet of its own; one sheet shows at a time.
    usage_sheet: Option<(UsageSheet, Subscription)>,
    /// What had focus as a sheet opened, which gets it back as it closes.
    sheet_previous_focus: Option<FocusHandle>,
    open_threads: HashMap<ThreadKey, OpenThread>,
    /// The threads opened, most recent last, whose views are kept (`kept_threads.rs`).
    recent_threads: Vec<ThreadKey>,
    active_thread: Option<ThreadKey>,
    /// The active thread's project, kept for after the thread is deleted.
    active_project: Option<ProjectKey>,
    /// A draft to open once the Agents view has no thread to show and one can start, as
    /// t3code's index route drops into one: at launch, and after the open thread is deleted.
    pending_draft: Option<DraftLanding>,
    /// How each thread's changes were left: shown beside it or not, and how wide, so opening
    /// them in one thread leaves the others as they were.
    diff_layouts: HashMap<ThreadKey, DiffLayout>,
    /// The active thread's changes while shown. Only one, so hidden threads don't reload theirs.
    diff_panel: Option<Entity<DiffPanel>>,
    _diff_panel_events: Option<Vec<Subscription>>,
    should_move_window: bool,
    /// Phone layout (`< 640px`): whether the active thread is pushed over the home list.
    mobile_showing_thread: bool,
    /// Phone left-edge swipe-back gesture origin (`design/mobile-view`, topic 14 A).
    mobile_edge_swipe_start: Option<gpui::Point<Pixels>>,
    /// Tablet portrait (`640..1024px`, `w < h`): whether the overlay sidebar drawer is open.
    tablet_drawer_open: bool,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let machines = Machines::global(cx);
        let sidebar = cx.new(Sidebar::new);
        let spaces_view = cx.new(|cx| SpacesView::new(window, cx));
        let mut subscriptions = vec![
            cx.subscribe_in(
                &spaces_view,
                window,
                |this, _, event, window, cx| match event {
                    SpacesViewEvent::OpenThread(thread) => this.open_thread(*thread, window, cx),
                    SpacesViewEvent::OpenDiffFile { thread, path } => {
                        this.open_diff_file(*thread, path.clone(), window, cx)
                    }
                    SpacesViewEvent::NewThreadInPane { pane, folder } => {
                        this.start_pane_draft(*pane, folder.clone(), window, cx)
                    }
                    SpacesViewEvent::NewThread { project, folder } => {
                        this.start_draft(*project, Some(folder.clone()), window, cx)
                    }
                    SpacesViewEvent::Worktree {
                        machine,
                        folder,
                        name,
                        mode,
                    } => this.open_worktree_modal(
                        *machine,
                        folder.clone(),
                        name.clone(),
                        *mode,
                        window,
                        cx,
                    ),
                    SpacesViewEvent::Confirm(request) => {
                        this.open_confirm_dialog(request.clone(), window, cx)
                    }
                    SpacesViewEvent::OpenMcpSignIn(dialog) => {
                        this.open_mcp_sign_in(dialog.clone(), window, cx)
                    }
                    SpacesViewEvent::SaveLayout { root, panes, name } => {
                        this.open_save_layout(root.clone(), panes.clone(), name.clone(), window, cx)
                    }
                    SpacesViewEvent::OpenAgentModels { machine, agent_id } => {
                        this.open_agent_models(*machine, agent_id, window, cx)
                    }
                    SpacesViewEvent::OpenSettingsPlace { machine, place } => {
                        this.open_settings_place(*machine, place, window, cx)
                    }
                },
            ),
            cx.observe_in(&machines, window, |this, _, window, cx| {
                // Close views (and stop their agents) for threads that were deleted, removed
                // along with their project, or whose machine was removed. Archived threads stay
                // open, read-only.
                let threads: HashMap<ThreadKey, Option<Thread>> = this
                    .open_threads
                    .keys()
                    .map(|key| (*key, this.thread(*key, cx)))
                    .collect();
                let is_live = |key: ThreadKey| threads.get(&key).is_some_and(Option::is_some);
                this.open_threads.retain(|key, _| is_live(*key));
                let machines = this.machines.read(cx);
                let states: Vec<(ThreadView, SharedString, bool, bool)> = this
                    .open_threads
                    .iter()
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
                    // A sheet keeps it, and gives it to the shell as it closes.
                    if this.has_sheet() {
                        this.sheet_previous_focus = None;
                    } else {
                        window.focus(&this.focus_handle, cx);
                    }
                    this.sync_diff_panel(cx);
                    // As t3code after deleting the open thread: the project's next thread, or
                    // else a draft there. After the sidebar is told above.
                    let project = this.active_project.take();
                    let next = project.and_then(|project| this.latest_thread_in(project, cx));
                    cx.defer_in(window, move |this, window, cx| {
                        if this.active_thread.is_some() {
                            return;
                        }
                        // On the phone the list is the landing: nothing else opens over it.
                        if crate::responsive::is_phone(window) {
                            return;
                        }
                        match next.filter(|_| this.shows_agents()) {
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
                this.open_pending_draft(window, cx);
                this.mark_active_thread_viewed(window, cx);
                cx.notify();
            }),
            cx.subscribe_in(
                &machines,
                window,
                |this, _, event, window, cx| match event {
                    MachinesEvent::NeedsAttention(thread, status) => {
                        this.notify_attention(*thread, *status, window, cx)
                    }
                    MachinesEvent::PaneNeedsAttention(pane, status) => {
                        this.notify_pane_attention(*pane, *status, window, cx)
                    }
                    MachinesEvent::Archiving(thread) => {
                        this.open_draft_after_archiving(*thread, window, cx)
                    }
                    // The sidebar offers to undo it.
                    MachinesEvent::Undoable(..) => {}
                    // A page asked for its thread, as clicking a notification does.
                    MachinesEvent::ShowThread(thread) => {
                        window.activate_window();
                        cx.activate(true);
                        this.go_to(Place::Thread(*thread), window, cx);
                    }
                    MachinesEvent::ArtifactPublished(machine, artifact) => {
                        this.open_published_artifact(*machine, artifact, window, cx)
                    }
                },
            ),
            cx.observe_window_activation(window, |this, window, cx| {
                // Its modifiers aren't followed once another window or app is typed in.
                if !window.is_window_active() {
                    this.sidebar
                        .update(cx, |sidebar, cx| sidebar.hide_jump_hints(cx));
                }
                this.mark_active_thread_viewed(window, cx)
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
                SidebarEvent::FocusMain => this.focus_main(window, cx),
            }),
            // With the theme mode set to System, the theme follows macOS's appearance.
            cx.observe_window_appearance(window, |_, _, cx| {
                AppSettingsStore::global(cx).update(cx, |store, cx| store.reapply_theme(cx));
            }),
            // Pages an artifact publishes take the app's theme, live (`design/artifacts`).
            cx.observe_global::<theme::GlobalTheme>(|this, cx| this.push_page_theme(cx)),
            // A new picture with the same theme and opacity keeps the theme as it was, and
            // turning chats off or on changes what the pages list.
            cx.observe(&AppSettingsStore::global(cx), |this, _, cx| {
                this.push_page_theme(cx)
            }),
        ];
        if let Some(account) = crate::user_account::UserAccountStore::try_global(cx) {
            subscriptions.push(cx.observe(&account, |_, _, cx| cx.notify()));
        }
        // Clicking a notification is the user asking for that thread, so it may come forward.
        let shell = cx.entity().downgrade();
        let window_handle = window.window_handle();
        cx.on_system_notification_response(move |response, cx| {
            let place = match thread_from_notification_tag(&response.tag) {
                Some(thread_id) => Place::Thread(thread_id),
                None => match PaneKey::from_notification_tag(&response.tag) {
                    Some(pane) => Place::Pane(pane),
                    None => return,
                },
            };
            let shell = shell.clone();
            window_handle
                .update(cx, |_, window, cx| {
                    window.activate_window();
                    shell
                        .update(cx, |shell, cx| shell.go_to(place, window, cx))
                        .ok();
                })
                .log_err();
            cx.activate(true);
        });
        subscriptions.push(Self::clear_card_selection_on_escape(window, cx));
        let update_button = cx.new(crate::updates::UpdateButton::new);
        subscriptions.extend(Self::follow_updates(&update_button, window, cx));
        // Machines give it to each server as it connects, and the observers above as it
        // changes.
        artifact_pages::push_page_theme(&machines, cx);
        Self {
            focus_handle: cx.focus_handle(),
            machines,
            view: MainView::Agents,
            sidebar,
            spaces_view,
            update_button,
            _starting_draft: None,
            switcher_handle: PopoverMenuHandle::default(),
            artifacts_handle: PopoverMenuHandle::default(),
            artifact_to_select: Rc::default(),
            new_thread_modal: None,
            add_project_modal: None,
            worktree_modal: None,
            machine_modal: None,
            confirm_dialog: None,
            account_dialog: None,
            import_skills_dialog: None,
            mcp_sign_in: None,
            overlay: None,
            settings_page: None,
            usage_sheet: None,
            sheet_previous_focus: None,
            open_threads: HashMap::default(),
            recent_threads: Vec::new(),
            active_thread: None,
            active_project: None,
            pending_draft: Some(DraftLanding::Latest),
            diff_layouts: HashMap::default(),
            diff_panel: None,
            _diff_panel_events: None,
            should_move_window: false,
            mobile_showing_thread: false,
            mobile_edge_swipe_start: None,
            tablet_drawer_open: false,
            _subscriptions: subscriptions,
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

    /// Whether the Agents view's thread area is on screen, rather than Workspaces or a sheet.
    fn shows_agents(&self) -> bool {
        self.view == MainView::Agents && !self.has_sheet()
    }

    /// The Agents view with no thread open. Before the first project, Zed's Welcome page.
    /// Otherwise a draft is opening, as t3code's index route opens one, so nothing shows
    /// meanwhile; with no agent to start it in, what to do.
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
        if !has_session || self._starting_draft.is_some() {
            return div().into_any_element();
        }
        if self.machines.read(cx).project_groups(cx).is_empty() {
            return self.render_welcome(cx).into_any_element();
        }
        render_no_thread_selected().into_any_element()
    }

    fn render_welcome(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = &self.focus_handle;
        let has_agent = self
            .machines
            .read(cx)
            .clients()
            .iter()
            .any(|client| self.default_agent(client.read(cx).machine(), cx).is_some());
        // Folders are a machine's, so a browser with none adds one first.
        let has_machine = !self.machines.read(cx).clients().is_empty();
        let is_signed_in = crate::user_account::UserAccountStore::try_global(cx)
            .is_some_and(|account| account.read(cx).is_signed_in());
        let get_started = Section::new("Get Started")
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
            .when(has_machine, |section| {
                section.button(SectionButton::for_action(
                    "Open Folder…",
                    IconName::FolderOpen,
                    &OpenFolder,
                    focus,
                    cx,
                ))
            })
            .when(!has_agent && has_machine, |section| {
                section.button(SectionButton::new(
                    "Install an Agent…",
                    IconName::Sparkle,
                    cx.listener(|this, _, window, cx| this.open_agent_settings(window, cx)),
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
            self.sync_badge(cx);
        }
        let background = cx.theme().colors().background;
        let text_color = cx.theme().colors().text;
        let main_background = cx.theme().colors().editor_background;
        let sheet = self.shown_sheet();
        let is_dialog = self.machine_modal.is_some()
            || self.confirm_dialog.is_some()
            || self.account_dialog.is_some()
            || self.import_skills_dialog.is_some()
            || self.mcp_sign_in.is_some()
            || matches!(
                self.overlay_kind(),
                Some(
                    OverlayKind::SaveLayout
                        | OverlayKind::ProjectIcon
                        | OverlayKind::CustomSnooze
                        | OverlayKind::UpdateDialog
                )
            );
        // Beside the thread, or filling its area when full screen.
        let diff_panel = self.diff_panel.clone();
        let undo_revert_available = self
            .diff_panel
            .as_ref()
            .is_some_and(|panel| panel.read(cx).can_undo_revert());
        let undo_revert_notice = self
            .diff_panel
            .as_ref()
            .is_some_and(|panel| panel.read(cx).has_undo_notice());
        let diff_layout = self.diff_layout();
        let is_diff_full_screen = diff_layout.is_full_screen && diff_panel.is_some();
        let border = cx.theme().colors().border;
        let is_phone_shell = crate::responsive::is_phone(window);
        let active_view = self
            .active_thread
            .and_then(|thread_id| self.open_threads.get(&thread_id))
            .map(|open_thread| open_thread.view.clone());
        if let Some(ThreadView::Agent(view)) = &active_view {
            view.update(cx, |view, _| view.set_in_mobile_shell(is_phone_shell));
        }
        let shows_workspaces = self.view == MainView::Workspaces;
        self.sync_hidden_terminal_threads(shows_workspaces || is_diff_full_screen, cx);
        let no_thread =
            (!shows_workspaces && active_view.is_none()).then(|| self.render_no_thread(cx));
        let decorations = window_decorations::frame(window);
        text_size::apply(window, cx);

        let shell = v_flex()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::open_folder))
            .on_action(cx.listener(Self::new_thread))
            .when(Machines::chats_enabled(cx), |shell| {
                shell.on_action(cx.listener(Self::new_chat))
            })
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::open_usage))
            .on_action(cx.listener(Self::open_stats))
            .on_action(cx.listener(Self::toggle_sidebar))
            // The Agents view's title bar and thread, which Workspaces doesn't show, so the
            // command palette leaves them out there.
            .when(self.view == MainView::Agents, |shell| {
                shell
                    .on_action(cx.listener(Self::toggle_project_switcher))
                    .on_action(cx.listener(Self::toggle_diff))
                    .on_action(cx.listener(Self::toggle_terminal_drawer))
                    .on_action(cx.listener(Self::open_in_editor))
                    // The sidebar's cards; in Workspaces the same keys go to its tabs.
                    .on_action(cx.listener(Self::open_card))
                    .on_action(cx.listener(Self::open_previous_card))
                    .on_action(cx.listener(Self::open_next_card))
            })
            .on_modifiers_changed(cx.listener(Self::modifiers_changed))
            // While the sidebar's undo notice shows, where it can be seen.
            .when(
                self.view == MainView::Agents
                    && self.settings_page.is_none()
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
            // A revert's Undo Revert lasts until the thread's next turn; its toast's Cmd-Z
            // reaches into text fields until another key is pressed, as the sidebar undo's does.
            .when(
                self.view == MainView::Agents && undo_revert_available,
                |shell| {
                    shell.on_action(cx.listener(|this, _: &UndoRevert, window, cx| {
                        let undone = this.diff_panel.as_ref().is_some_and(|panel| {
                            panel.update(cx, |panel, cx| panel.undo_revert(window, cx))
                        });
                        if undone {
                            cx.stop_propagation();
                        }
                    }))
                },
            )
            .when(
                self.view == MainView::Agents && undo_revert_notice,
                |shell| {
                    shell.capture_action(cx.listener(|this, _: &text_input::Undo, window, cx| {
                        let claims = this
                            .diff_panel
                            .as_ref()
                            .is_some_and(|panel| panel.read(cx).undo_claims_shortcut());
                        if claims && let Some(panel) = &this.diff_panel {
                            let undone =
                                panel.update(cx, |panel, cx| panel.undo_revert(window, cx));
                            if undone {
                                cx.stop_propagation();
                            }
                        }
                    }))
                },
            )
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
            .on_action(cx.listener(Self::show_artifact_in_list))
            .on_action(|_: &diagnostics::ToggleFpsOverlay, window, _| {
                window.cycle_debug_frame_overlay_mode()
            })
            .on_action(|_: &diagnostics::ResetFrameOverlayStats, window, _| {
                window.reset_debug_frame_overlay_stats()
            })
            .on_action(|_: &diagnostics::DumpInputLatencyHistogram, window, cx| {
                diagnostics::dump_input_latency_histogram(window, cx)
            })
            .on_drag_move(
                cx.listener(|this, event: &DragMoveEvent<DraggedDiffEdge>, _, cx| {
                    let available = event.bounds.size.width - SIDEBAR_WIDTH - MIN_THREAD_WIDTH;
                    let width = (event.bounds.right() - event.event.position.x)
                        .min(available)
                        .max(MIN_DIFF_PANEL_WIDTH);
                    if this.diff_layout().width != width {
                        this.update_diff_layout(|layout| layout.width = width);
                        cx.notify();
                    }
                }),
            )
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
            .when(!is_phone_shell, |shell| {
                shell.child(self.render_title_bar(window, cx))
            })
            .when(shows_workspaces, |shell| {
                if is_phone_shell {
                    // Workspaces' page is its header and the spaces view; no attention banner
                    // (its threads' waiting state counts in the header's switcher instead).
                    shell.child(
                        v_flex()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .child(self.render_mobile_two_row_header(cx))
                            .child(div().flex_1().min_h_0().child(self.spaces_view.clone())),
                    )
                } else {
                    shell.child(div().flex_1().min_h_0().child(self.spaces_view.clone()))
                }
            })
            .when(!shows_workspaces, |shell| {
                let is_phone = crate::responsive::is_phone(window);
                let is_tablet_portrait = crate::responsive::is_tablet_portrait(window);
                let is_touch = crate::responsive::is_touch_layout(window);

                if is_phone {
                    // Phone (< 640px): one page at a time (`design/mobile-view`, topics 2 A,
                    // 3 B & 4 C), with left-edge swipe back from a pushed thread (topic 14 A).
                    let showing_thread = self.mobile_showing_thread && self.active_thread.is_some();
                    if !showing_thread {
                        let body = self.render_mobile_home_body(cx);
                        let page = self.render_mobile_page(
                            self.render_mobile_two_row_header(cx),
                            body,
                            cx,
                        );
                        return shell.child(div().flex_1().min_h_0().w_full().child(page));
                    }
                    let content = if let Some(panel) = diff_panel {
                        div()
                            .debug_selector(|| "diff-panel".into())
                            .size_full()
                            .child(panel)
                            .into_any_element()
                    } else {
                        div()
                            .id("mobile-thread-pane")
                            .size_full()
                            .bg(main_background)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &gpui::MouseDownEvent, _, _| {
                                    if event.position.x <= px(28.) {
                                        this.mobile_edge_swipe_start = Some(event.position);
                                    } else {
                                        this.mobile_edge_swipe_start = None;
                                    }
                                }),
                            )
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
                                    if let Some(start) = this.mobile_edge_swipe_start.take() {
                                        let dx = event.position.x - start.x;
                                        let dy = (event.position.y - start.y).abs();
                                        if dx >= px(56.) && dx > dy * 1.5 {
                                            this.mobile_go_back(window, cx);
                                        }
                                    }
                                }),
                            )
                            .map(|main| match active_view {
                                Some(view) => main.child(view.into_any_element()),
                                None => main.children(no_thread),
                            })
                            .into_any_element()
                    };
                    let page =
                        self.render_mobile_page(self.render_mobile_thread_header(cx), content, cx);
                    return shell.child(div().flex_1().min_h_0().w_full().child(page));
                }

                let show_inline_sidebar = !is_sidebar_hidden(cx) && !is_tablet_portrait;
                let show_tablet_drawer = is_tablet_portrait && self.tablet_drawer_open;

                shell.child(
                    h_flex()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .when(show_inline_sidebar, |row| row.child(self.sidebar.clone()))
                        .when(!is_diff_full_screen, |row| {
                            row.child(
                                div()
                                    .flex_1()
                                    .min_w(if is_tablet_portrait {
                                        px(0.)
                                    } else {
                                        SIDEBAR_WIDTH
                                    })
                                    .h_full()
                                    .bg(main_background)
                                    .map(|main| match active_view {
                                        Some(view) => main.child(view.into_any_element()),
                                        None => main.children(no_thread),
                                    }),
                            )
                        })
                        .when_some(diff_panel, |row, panel| {
                            row.child(
                                div()
                                    .debug_selector(|| "diff-panel".into())
                                    .relative()
                                    .map(|this| {
                                        if is_diff_full_screen {
                                            this.flex_1().min_w_0()
                                        } else {
                                            // Narrower when the window can't fit it beside
                                            // the conversation.
                                            this.w(diff_layout.width)
                                                .min_w(MIN_DIFF_PANEL_WIDTH)
                                                .flex_shrink(1.)
                                        }
                                    })
                                    .h_full()
                                    .border_l_1()
                                    .border_color(border)
                                    .child(panel)
                                    // The left edge drags to resize, as Zed's docks do (hidden on touch, topic 16 C).
                                    .when(!is_diff_full_screen && !is_touch, |this| {
                                        this.child(
                                            div()
                                                .id("diff-resize-edge")
                                                .debug_selector(|| "diff-resize-edge".into())
                                                .absolute()
                                                .left(-RESIZE_EDGE_SIZE / 2.)
                                                .top_0()
                                                .h_full()
                                                .w(RESIZE_EDGE_SIZE)
                                                .cursor_col_resize()
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                    cx.stop_propagation()
                                                })
                                                .on_drag(DraggedDiffEdge, |_, _, _, cx| {
                                                    cx.new(|_| gpui::Empty)
                                                }),
                                        )
                                    }),
                            )
                        })
                        .when(show_tablet_drawer, |row| {
                            row.child(
                                div()
                                    .id("tablet-sidebar-backdrop")
                                    .absolute()
                                    .inset_0()
                                    .bg(gpui::black().opacity(0.32))
                                    .occlude()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.tablet_drawer_open = false;
                                            cx.notify();
                                        }),
                                    )
                                    .child(
                                        div()
                                            .h_full()
                                            .w(SIDEBAR_WIDTH)
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation()
                                            })
                                            .child(self.sidebar.clone()),
                                    ),
                            )
                        }),
                )
            })
            .when_some(sheet, |shell, (name, sheet)| {
                shell.child(self.render_sheet(name, sheet, window, cx))
            })
            .when_some(
                self.new_thread_modal
                    .as_ref()
                    .map(|(modal, _)| AnyView::from(modal.clone()))
                    .or_else(|| {
                        self.add_project_modal
                            .as_ref()
                            .map(|(modal, _)| AnyView::from(modal.clone()))
                    })
                    .or_else(|| {
                        self.worktree_modal
                            .as_ref()
                            .map(|(modal, _)| AnyView::from(modal.clone()))
                    })
                    .or_else(|| self.machine_modal.as_ref().map(|(modal, _)| modal.clone()))
                    .or_else(|| {
                        self.confirm_dialog
                            .as_ref()
                            .map(|(dialog, _)| AnyView::from(dialog.clone()))
                    })
                    .or_else(|| {
                        self.account_dialog
                            .as_ref()
                            .map(|(dialog, _)| AnyView::from(dialog.clone()))
                    })
                    .or_else(|| {
                        self.import_skills_dialog
                            .as_ref()
                            .map(|(dialog, _)| AnyView::from(dialog.clone()))
                    })
                    .or_else(|| {
                        self.mcp_sign_in
                            .as_ref()
                            .map(|(dialog, _)| AnyView::from(dialog.clone()))
                    })
                    .or_else(|| self.overlay.as_ref().map(|overlay| overlay.view.clone())),
                |shell, modal| {
                    let is_phone = crate::responsive::is_phone(window);
                    let insets = crate::responsive::SafeAreaInsets::current();
                    shell.child(
                        div()
                            .id("modal-backdrop")
                            .absolute()
                            .inset_0()
                            .flex()
                            .justify_center()
                            // On phones, dialogs dock as bottom sheets (`design/mobile-view`, topic 13 A);
                            // on desktop, pickers sit near the top as Zed's and dialogs are centered.
                            .map(|backdrop| {
                                if is_phone {
                                    backdrop.items_end().pt(px(24.) + insets.top)
                                } else if is_dialog {
                                    backdrop.items_center()
                                } else {
                                    backdrop.pt(px(96.))
                                }
                            })
                            .bg(gpui::black().opacity(if is_phone { 0.4 } else { 0.25 }))
                            // As Zed's modal layer: nothing under the backdrop gets the mouse
                            // (the title bar would start a window drag and swallow the click),
                            // and pressing on it dismisses at once.
                            .occlude()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| this.dismiss_modal(window, cx)),
                            )
                            .child(
                                // Presses inside the modal must not reach the backdrop.
                                div()
                                    .id("modal-container")
                                    .when(is_phone, |el| {
                                        el.w_full()
                                            .max_h_full()
                                            .rounded_t_xl()
                                            .overflow_hidden()
                                            .pb(insets.bottom)
                                            .bg(cx.theme().colors().elevated_surface_background)
                                    })
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .child(modal),
                            ),
                    )
                },
            )
            // After restarting into an update, for a while (`design/updates/` topic 6 C).
            .children(crate::updates::render_updated_notice(cx))
            // Over everything, just under the title bar, for a moment after a change.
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
