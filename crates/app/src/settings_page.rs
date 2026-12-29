//! The settings page, laid out like t3code's: a list of pages on the left under small headings
//! (agentZ: General, Appearance, Notifications; Threads: Threads, Subthreads, Thread titles,
//! Artifacts; Agents: Agents, Skills, MCP Servers; Machines: Machines, Sharing, Storage; then one
//! entry per project) under Zed's search, and the chosen page's rows on the right, under
//! t3code's header bar with the page's breadcrumb, actions and ×. The shell shows it as a sheet
//! over the window.

mod account_card;
mod account_dialog;
mod account_entries;
mod account_limits;
mod account_pause;
mod account_sync;
mod accounts_menu;
mod accounts_tab;
mod activity;
mod agent_defaults;
mod agent_env;
mod agent_models;
mod agent_page;
mod agent_panel;
mod agent_threads;
mod agents_list;
mod appearance;
mod artifacts;
mod cli_rows;
mod custom_agent;
mod defaults;
mod dictation;
mod general;
mod header;
mod instructions;
mod keep_running;
mod kept_forms;
mod machine_routes;
mod machines_page;
mod mcp_servers;
mod mistakes;
mod nav;
mod network_access;
mod network_exit;
mod notifications;
mod panels;
mod permissions;
mod phone;
mod project_page;
mod project_skills;
mod restart_updates;
mod rows;
mod search;
mod setting_values;
mod sharing;
mod skills;
mod snooze_options;
mod storage;
mod terminal_shell;
mod thread_titles;
mod updates;
mod user_account;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use agentz_protocol::agents::AgentId;
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    ListAlignment, ListOffset, ListState, ScrollHandle, Subscription, Task,
    UniformListScrollHandle, Window, actions, list,
};
use text_input::{TextInput, TextInputEvent};
use ui::{ScrollableHandle as _, WithScrollbar as _, prelude::*};

use crate::app_settings::{AppSettingsStore, MachineProfile, SavedRoute};
use crate::confirm_dialog::ConfirmRequest;
use crate::edge_swipe::EdgeSwipe;
use crate::form_fields::keyboard_scope;
use crate::machines::{MachineId, Machines, ProjectKey, ThreadKey};
use crate::project_icon_picker::{ProjectIconPicker, ProjectImagePicker};
use crate::project_store::ProjectStore;
use crate::registry_store::AgentRegistryStore;
use crate::server_client::ServerClient;

pub(crate) use account_card::read_ago;
pub use account_dialog::AccountDialog;
pub(crate) use account_entries::{
    AccountEntry, account_entries, account_entry, account_selector, render_entry_avatar,
};
use account_entries::{account_tag, render_account_entry};
pub(crate) use accounts_tab::logged_in_title;
use agent_defaults::with_offers;
use agent_env::{EnvRow, new_text_input, new_variable_row};
use agent_panel::{AccountView, AgentPanel, AgentTab};
pub(crate) use agents_list::counts_as_installed;
use custom_agent::CustomAgentForm;
use header::PageHeader;
pub(crate) use header::{render_crumb_separator, render_first_crumb, render_header_bar};
#[cfg(not(target_family = "wasm"))]
pub(crate) use keep_running::{TURN_OFF_LABEL, TURN_OFF_MESSAGE, TURN_OFF_TITLE};
pub(crate) use machines_page::handoff_failed_message;
use project_page::next_copy;
#[cfg(test)]
pub(crate) use restart_updates::BACK_TIMEOUT;
#[cfg(not(target_family = "wasm"))]
pub(crate) use restart_updates::restart_stops_message;
pub(crate) use restart_updates::{
    RestartStops, restart_update_message, stops_phrase, wait_until_back,
};
use rows::{
    ContentRow, RowHeight, content_list_items, on_page, render_row, render_row_with_note,
    render_section, render_section_with_actions, render_section_with_note,
};
pub(crate) use rows::{render_row_description, render_row_title, render_section_title};
pub(crate) use skills::AddFromGitHubDialog;
#[cfg(test)]
pub(crate) use skills::ImportSkillsDialog;
pub(crate) use user_account::sync_status_short;

const KEY_CONTEXT: &str = "SettingsPage";
/// Around a field of several lines, where Enter is a new line.
const MULTILINE_BODY_KEY_CONTEXT: &str = "MultilineBody";
/// The sections list with its search, where the arrows go through the pages.
const NAV_KEY_CONTEXT: &str = "SettingsNav";
/// A form's page, where Enter in a field saves it.
const FORM_KEY_CONTEXT: &str = "SettingsForm";
const ACCOUNT_RENAME_KEY_CONTEXT: &str = "AccountRename";
const ACCOUNT_DIALOG_KEY_CONTEXT: &str = "AccountDialog";
/// Import from Agents and Add from GitHub, where Enter is the main button.
const SKILLS_DIALOG_KEY_CONTEXT: &str = "SkillsDialog";
/// An account card's avatar, which its limits line up after.
const AVATAR_SIZE: Pixels = px(32.);
/// A window's column in an agent's table of account lines, and the gap between columns.
/// Narrower than the design's 128 and 18, so three windows leave room for an email.
const USAGE_COLUMN_WIDTH: Pixels = px(112.);
/// How narrow it gets in a narrow window, so an account's name keeps room to be read.
const USAGE_COLUMN_MIN_WIDTH: Pixels = px(72.);
/// What an account's avatar, name and tags keep while the windows' columns still have room to
/// give.
const ACCOUNT_COLUMN_WIDTH: Pixels = px(200.);
const USAGE_COLUMN_GAP: Pixels = px(16.);
/// An account's avatar in a menu and on its trigger.
const MENU_AVATAR_SIZE: Pixels = px(16.);
const CONTENT_WIDTH: Pixels = px(720.);
/// The sections list, as wide as Zed's settings window's.
const NAV_WIDTH: Pixels = px(226.);
/// The sheet's corners, which the page rounds itself: an element's content isn't clipped to
/// its rounded corners.
pub const SETTINGS_CORNER_RADIUS: Pixels = px(12.);
/// How far past the view a page's rows are drawn for Tab, more than any row without a control.
const KEYBOARD_OVERDRAW: Pixels = px(600.);
/// The space above each of a page's sections.
const SECTION_SPACING: Rems = rems(1.5);
/// The space between an agent's account cards.
const ACCOUNT_SPACING: Rems = rems(0.625);
/// An account's avatar on its line, with several accounts.
const LINE_AVATAR_SIZE: Pixels = px(26.);
/// An account's card in its dialog.
const ACCOUNT_DIALOG_WIDTH: Pixels = px(600.);
/// An agent can keep hundreds of sessions in a project, so the Threads tab shows them a page at
/// a time, as the sidebar shows archived threads.
const SESSIONS_INITIAL_COUNT: usize = 10;
const SESSIONS_PAGE_COUNT: usize = 25;
/// The range of Subthreads at once.
const MIN_SUBTHREAD_LIMIT: u32 = 1;
const MAX_SUBTHREAD_LIMIT: u32 = 16;

actions!(
    settings,
    [
        /// Closes the settings page.
        CloseSettings,
    ]
);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", CloseSettings, Some(KEY_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some(ACCOUNT_RENAME_KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(ACCOUNT_RENAME_KEY_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some(ACCOUNT_DIALOG_KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(ACCOUNT_DIALOG_KEY_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some(SKILLS_DIALOG_KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(SKILLS_DIALOG_KEY_CONTEXT)),
        KeyBinding::new("pageup", menu::SelectFirst, Some(KEY_CONTEXT)),
        KeyBinding::new("pagedown", menu::SelectLast, Some(KEY_CONTEXT)),
        KeyBinding::new("up", menu::SelectPrevious, Some(NAV_KEY_CONTEXT)),
        KeyBinding::new("down", menu::SelectNext, Some(NAV_KEY_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some(NAV_KEY_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some("SettingsForm > TextInput")),
        // Last, so that it wins inside a form.
        KeyBinding::new(
            "enter",
            text_input::Newline,
            Some("MultilineBody > TextInput"),
        ),
    ]);
    crate::form_fields::bind_arrows(ACCOUNT_DIALOG_KEY_CONTEXT, cx);
}

pub enum SettingsPageEvent {
    Close,
    /// Open the Add Machine dialog, or Edit… for the machine given.
    EditMachine(Option<MachineProfile>),
    /// Add a server found on the network, pairing with its code.
    PairMachine(crate::discovery::FoundMachine),
    /// Ask before a destructive action, in the shell's modal layer.
    Confirm(ConfirmRequest),
    /// Leave settings for the thread, as an agent's Threads tab opens one.
    OpenThread(ThreadKey),
    /// Show an account's dialog, in the shell's modal layer.
    OpenDialog(Entity<AccountDialog>),
    /// Show Add Skill's Import from Agents… dialog, in the shell's modal layer.
    ImportDialog(Entity<skills::ImportSkillsDialog>),
    /// Show Add Skill's Add from GitHub… dialog, in the shell's overlay layer.
    GitHubDialog(Entity<skills::AddFromGitHubDialog>),
    /// A server's sign-in, in the shell's modal layer (design/mcp-auth).
    OpenMcpSignIn(Entity<crate::mcp_sign_in::McpSignInDialog>),
    /// Show a project's Choose Icon dialog, in the shell's modal layer.
    ChooseIcon(Entity<ProjectIconPicker>),
    /// Show a project's Choose File picker, in the shell's modal layer.
    ChooseIconFile(Entity<ProjectImagePicker>),
    /// Open the agentZ user account modal (Sign In / Create Account / Change Password).
    OpenUserAccount(crate::user_account_modal::UserAccountModalMode),
    /// Connect an App….
    ConnectApp,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Section {
    General,
    Account,
    Appearance,
    Notifications,
    /// macOS's Screen Recording and Accessibility, listed only on macOS.
    Permissions,
    Dictation,
    Threads,
    Subthreads,
    ThreadTitles,
    Artifacts,
    Agents,
    Skills,
    /// Every agent and account's own instructions (design/skills-sharing topic 5 C).
    Instructions,
    McpServers,
    /// What agents changed through agentZ's tools, on every machine.
    Activity,
    Machines,
    /// A machine's network access (design/network-access topic 4 B).
    Sharing,
    Storage,
    /// A project's page, showing the copy given: the project combines its checkouts on every
    /// machine, and its page's machine picker moves between them.
    Project(ProjectKey),
}

/// What Settings › Agents shows, as Zed's settings window opens sub-pages.
enum AgentsPage {
    Installed,
    /// Zed's ACP Registry page, to install more agents.
    Registry,
    /// One agent's settings, with the connection made to log in or out.
    Agent(AgentPanel),
    /// Zed's Add Custom Agent form, which also changes one.
    CustomAgent(CustomAgentForm),
}

/// Zed's filter on the ACP Registry page.
#[derive(Clone, Copy, PartialEq)]
enum RegistryFilter {
    All,
    Installed,
    NotInstalled,
}

pub struct SettingsPage {
    focus_handle: FocusHandle,
    machines: Entity<Machines>,
    app_settings: Entity<AppSettingsStore>,
    section: Section,
    /// The open project's copies as last seen, so removing the one shown shows the next.
    project_copies: Vec<ProjectKey>,
    name_input: Entity<TextInput>,
    /// The machine last picked, whose agents Settings › Agents shows.
    agents_machine: MachineId,
    /// The pages with settings machines can share show Shared's rather than `agents_machine`'s
    /// (`settings_page/sharing.rs`).
    shows_shared: bool,
    /// Settings › Instructions' editor, its text saved a moment after the last change.
    instructions_input: Entity<TextInput>,
    /// Saves waiting out their debounce, the scope and text captured as typed.
    instructions_pending: Vec<instructions::PendingInstructions>,
    /// Variables typed on an agent's Environment tab, waiting out the pause they save after.
    pending_env: Option<agent_env::PendingEnv>,
    /// The open form's values, on their way (`settings_page/setting_values.rs`).
    reading_values: Option<Task<()>>,
    /// Which change scheduled the newest save, so an older keystroke's doesn't fire over it.
    instructions_rev: usize,
    /// What the editor was filled from, which tells a change made elsewhere from this page's.
    instructions_known: Option<instructions::KnownInstructions>,
    /// The open project copy's skills, as its Skills section lists them.
    project_skills: agentz_protocol::skills::ProjectSkills,
    /// Which copy `project_skills` is for, `None` while they're being asked for.
    project_skills_for: Option<ProjectKey>,
    /// Why they couldn't be read.
    project_skills_error: Option<project_skills::SkillsError>,
    /// Storage shows Shared's cleanup rules rather than `agents_machine`.
    storage_shared: bool,
    /// Dictation's All languages is open, while Settings is.
    shows_all_languages: bool,
    /// The next keystroke becomes Dictation's custom push-to-talk key.
    dictation_key_capture: bool,
    /// Clean-up's custom instructions (`settings_page/dictation/cleanup.rs`).
    cleanup_instructions_input: Entity<TextInput>,
    cleanup_try: dictation::CleanupTry,
    /// Dictation's Vocabulary, a row per term (`settings_page/dictation/vocabulary.rs`).
    vocabulary_rows: Vec<dictation::TermRow>,
    /// Threads' snooze options, a row each (`settings_page/snooze_options.rs`).
    snooze_rows: Vec<snooze_options::OptionRow>,
    agent_search: Entity<TextInput>,
    /// Zed's "Search settings…" atop the sections list.
    search_input: Entity<TextInput>,
    search: search::SearchState,
    /// Machines whose server is being updated, so a second click doesn't restart it midway.
    updating: HashSet<MachineId>,
    /// Machines whose routes are open under their row in Settings › Machines.
    open_routes: HashSet<MachineId>,
    /// Machines whose route changes show under their routes.
    open_route_logs: HashSet<MachineId>,
    /// Pair on a machine's route, while it runs and where it failed.
    route_pairings: HashMap<(u64, SavedRoute), machine_routes::RoutePairing>,
    /// This Mac's boot service, General's Keep running.
    keep_running: crate::boot_service::KeepRunning,
    /// This computer's terminals' shell, General's Shell (on Windows).
    shell: terminal_shell::ShellSetting,
    agents_page: AgentsPage,
    registry_filter: RegistryFilter,
    skills_page: skills::SkillsPage,
    /// Why adding or deleting a skill failed.
    skill_error: Option<SharedString>,
    /// Add from Folder…, from picking the folder until the server has the skill.
    adding_skill: Option<Task<()>>,
    /// The machines' skills whose Update is running, so a second click doesn't ask for it again.
    updating_skills: HashSet<(MachineId, String)>,
    mcp_servers_page: mcp_servers::McpServersPage,
    /// Why deleting or switching an MCP server failed.
    mcp_server_error: Option<SharedString>,
    storage_page: storage::StoragePage,
    sharing_page: network_access::SharingPage,
    permissions: permissions::PermissionsState,
    activity: activity::ActivityPage,
    nav_scroll: ScrollHandle,
    /// Scrolls the sections list to the open page's row, which a link from elsewhere opened.
    reveals_nav_row: bool,
    /// The sections list's, one stop of Tab: the arrows go through the pages.
    nav_focus: FocusHandle,
    /// The open page's beside it.
    content_focus: FocusHandle,
    /// The open section's rows, a list as Zed's settings pages are: laying out a page whole
    /// made each frame of a scroll slow (taffy measures every row again at each level of
    /// nesting), so a frame lays out the rows in view, each on its own.
    content_list: ListState,
    /// The rows' heights that don't change with what's in them, and the text size they were
    /// measured at.
    content_heights: (Vec<Option<RowHeight>>, Pixels),
    /// How far the content was scrolled when it was last drawn, which tells a scroll's frames
    /// from changes to its rows.
    content_scroll_top: ListOffset,
    /// The text size the list was last laid out at.
    content_rem_size: Pixels,
    registry_scroll: UniformListScrollHandle,
    /// Phone layout (`< 640px`): whether a settings section is pushed over the root nav list
    /// (`design/mobile-view`, topic 12 A).
    mobile_detail_open: bool,
    edge_swipe: EdgeSwipe,
    mobile_page_back: Option<header::CrumbClick>,
    /// The pages under the open one that its header goes back to, as last drawn.
    mobile_linked_pages: usize,
    /// The open project's skills request, kept so it isn't dropped.
    _project_skills_load: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SettingsPageEvent> for SettingsPage {}

impl Focusable for SettingsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SettingsPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let machines = Machines::global(cx);
        let app_settings = AppSettingsStore::global(cx);
        let name_input = cx.new(|cx| TextInput::new("", cx));
        let search_input = cx.new(|cx| TextInput::new("Search settings…", cx));
        let mut subscriptions = vec![
            cx.subscribe(&search_input, |_, _, _: &TextInputEvent, cx| cx.notify()),
            cx.observe(&machines, |this, _, cx| {
                this.search.pages_changed();
                if let Section::Project(key) = this.section {
                    if this.project(key, cx).is_some() {
                        this.project_copies = this.copy_keys(key, cx);
                    } else {
                        // A removed copy's page shows the project's next copy, and a removed
                        // project's page has nothing left to show.
                        let next = next_copy(&this.project_copies, key, |copy| {
                            this.project(copy, cx).is_some()
                        });
                        match next {
                            Some(copy) => this.show_copy(copy, cx),
                            None => this.section = Section::General,
                        }
                    }
                }
                if this
                    .machines
                    .read(cx)
                    .client(this.agents_machine, cx)
                    .is_none()
                {
                    this.agents_machine = Machines::local(cx).read(cx).machine();
                    this.shows_shared = true;
                }
                this.sync_storage_watch(cx);
                this.sync_network_watch(cx);
                this.follow_activity(cx);
                this.follow_instructions(cx);
                this.retry_project_skills(cx);
                cx.notify();
            }),
            cx.observe(&app_settings, |this, _, cx| {
                this.search.pages_changed();
                this.follow_instructions(cx);
                cx.notify();
            }),
            cx.observe(&crate::updates::Updates::global(cx), |_, _, cx| cx.notify()),
            cx.subscribe(&name_input, |this, input, _: &TextInputEvent, cx| {
                let Section::Project(key) = this.section else {
                    return;
                };
                let name = input.read(cx).text().to_string();
                for (member, project) in this.group_members(key, cx) {
                    // Opening the page writes the name back unchanged; that's no edit.
                    if project.custom_name.as_deref().unwrap_or_default() == name {
                        continue;
                    }
                    if let Some(store) = this.machines.read(cx).projects(member.machine, cx) {
                        store.update(cx, |store, cx| {
                            store.set_project_name(member.project, &name, cx)
                        });
                    }
                }
            }),
        ];
        // The server stops measuring once nothing shows its storage.
        subscriptions.push(cx.on_release(|this: &mut Self, cx| {
            this.unwatch_storage(this.storage_page.watched, cx);
            this.unwatch_network(this.sharing_page.watched, cx);
            // Keystrokes still inside their debounce are never lost with the page.
            this.flush_instructions(cx);
            this.flush_env(cx);
            this.leave_forms(cx);
            this.leave_agents_page(AgentsPage::Installed, cx);
        }));
        subscriptions.push(cx.on_app_quit(|this: &mut Self, cx| {
            this.flush_env(cx);
            std::future::ready(())
        }));
        // A language's download shows its progress on its row.
        if let Some(models) = crate::dictation::models::DictationModels::global(cx) {
            subscriptions.push(cx.observe(&models, |_, _, cx| cx.notify()));
        }
        let agent_search = cx.new(|cx| TextInput::new("Search agents…", cx));
        subscriptions.push(
            cx.subscribe(&agent_search, |this, _, _: &TextInputEvent, cx| {
                this.registry_scroll.set_offset(gpui::point(px(0.), px(0.)));
                cx.notify();
            }),
        );
        let instructions_input = cx.new(|cx| {
            TextInput::new("Instructions for every agent…", cx)
                .multi_line(instructions::EDITOR_LINES)
        });
        subscriptions.push(cx.subscribe(
            &instructions_input,
            |this, _, event: &TextInputEvent, cx| {
                if let TextInputEvent::Changed = event {
                    this.instructions_changed(cx);
                }
            },
        ));
        if let Some(account) = crate::user_account::UserAccountStore::try_global(cx) {
            subscriptions.push(cx.observe(&account, |_, _, cx| cx.notify()));
        }
        let cleanup_instructions_input = cx.new(|cx| {
            let custom = app_settings
                .read(cx)
                .settings()
                .dictation
                .cleanup
                .custom_instructions
                .clone();
            let mut input = TextInput::new("Instructions for clean-up…", cx)
                .multi_line(instructions::EDITOR_LINES);
            input.set_text(custom, cx);
            input
        });
        subscriptions.push(cx.subscribe(
            &cleanup_instructions_input,
            |this, _, event: &TextInputEvent, cx| {
                if let TextInputEvent::Changed = event {
                    this.cleanup_instructions_changed(cx);
                }
            },
        ));
        let mut page = Self {
            focus_handle: cx.focus_handle(),
            machines,
            app_settings,
            section: Section::General,
            project_copies: Vec::new(),
            name_input,
            // A browser has no machine of its own: it opens on the first it paired with.
            agents_machine: Machines::local(cx).read(cx).machine(),
            shows_shared: true,
            instructions_input,
            instructions_pending: Vec::new(),
            pending_env: None,
            reading_values: None,
            instructions_rev: 0,
            instructions_known: None,
            project_skills: Default::default(),
            project_skills_for: None,
            project_skills_error: None,
            storage_shared: false,
            shows_all_languages: false,
            dictation_key_capture: false,
            cleanup_instructions_input,
            cleanup_try: Default::default(),
            vocabulary_rows: Vec::new(),
            snooze_rows: Vec::new(),
            agent_search,
            search_input,
            search: search::SearchState::default(),
            updating: Default::default(),
            open_routes: Default::default(),
            open_route_logs: Default::default(),
            route_pairings: Default::default(),
            keep_running: Default::default(),
            shell: Default::default(),
            agents_page: AgentsPage::Installed,
            registry_filter: RegistryFilter::All,
            skills_page: skills::SkillsPage::List,
            skill_error: None,
            adding_skill: None,
            updating_skills: Default::default(),
            mcp_servers_page: mcp_servers::McpServersPage::List,
            mcp_server_error: None,
            storage_page: storage::StoragePage::default(),
            sharing_page: network_access::SharingPage::default(),
            permissions: permissions::PermissionsState::default(),
            activity: activity::ActivityPage::default(),
            nav_scroll: ScrollHandle::new(),
            reveals_nav_row: false,
            nav_focus: cx.focus_handle().tab_stop(true),
            content_focus: cx.focus_handle(),
            _project_skills_load: None,
            content_list: ListState::new(0, ListAlignment::Top, px(0.)).measure_all(),
            content_heights: (Vec::new(), px(0.)),
            content_scroll_top: ListOffset::default(),
            content_rem_size: Pixels::ZERO,
            registry_scroll: UniformListScrollHandle::new(),
            mobile_detail_open: false,
            edge_swipe: EdgeSwipe::default(),
            mobile_page_back: None,
            mobile_linked_pages: 0,
            _subscriptions: subscriptions,
        };
        page.vocabulary_rows = page.term_rows(cx);
        // It opens on General.
        page.read_keep_running(cx);
        page.read_terminal_shells(cx);
        page
    }

    pub fn show_agents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_section(Section::Agents, window, cx);
    }

    pub fn show_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_section(Section::Account, window, cx);
    }

    pub fn show_machines(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_section(Section::Machines, window, cx);
    }

    pub fn show_project(&mut self, key: ProjectKey, window: &mut Window, cx: &mut Context<Self>) {
        self.show_section(Section::Project(key), window, cx);
    }

    /// The agent's Account tab on `machine`. An agent page already open stays, with its login
    /// sessions.
    pub fn show_agent_accounts(
        &mut self,
        machine: MachineId,
        agent_id: &AgentId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_agent_tab(machine, agent_id, AgentTab::Account, window, cx);
    }

    /// The agents installed on `machine`.
    pub fn show_machine_agents(
        &mut self,
        machine: MachineId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_section(Section::Agents, window, cx);
        self.set_agents_machine(machine, cx);
    }

    /// The registry, to install an agent on `machine`.
    pub fn show_machine_registry(
        &mut self,
        machine: MachineId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_machine_agents(machine, window, cx);
        self.show_agents_page(AgentsPage::Registry, window, cx);
    }

    /// The agent's Account tab on `machine`, with Add Account's dialog open.
    pub fn show_add_account(
        &mut self,
        machine: MachineId,
        agent_id: &AgentId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_agent_accounts(machine, agent_id, window, cx);
        self.add_account(window, cx);
    }

    /// The agent's Models tab on `machine`, from the model picker's Manage Models….
    pub fn show_agent_models(
        &mut self,
        machine: MachineId,
        agent_id: &AgentId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_agent_tab(machine, agent_id, AgentTab::Models, window, cx);
    }

    fn show_agent_tab(
        &mut self,
        machine: MachineId,
        agent_id: &AgentId,
        tab: AgentTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_open = self.section == Section::Agents
            && self.agents_machine == machine
            && self
                .agent_panel()
                .is_some_and(|panel| panel.agent_id == *agent_id);
        if !is_open {
            self.show_section(Section::Agents, window, cx);
            self.set_agents_machine(machine, cx);
            let name = self
                .registry(cx)
                .read(cx)
                .agent(agent_id)
                .map(|agent| agent.name().clone())
                .unwrap_or_else(|| agent_id.0.to_string().into());
            self.open_agent(agent_id, &name, window, cx);
        }
        self.select_agent_tab(tab, cx);
    }

    /// The store of the project whose page is open.
    fn project_store(&self, cx: &App) -> Option<Entity<ProjectStore>> {
        let Section::Project(key) = self.section else {
            return None;
        };
        self.machines.read(cx).projects(key.machine, cx)
    }

    /// The machine Settings › Agents shows.
    fn agents_client(&self, cx: &App) -> Entity<ServerClient> {
        self.machines
            .read(cx)
            .client(self.agents_machine, cx)
            .unwrap_or_else(|| Machines::local(cx))
    }

    fn registry(&self, cx: &App) -> Entity<AgentRegistryStore> {
        self.agents_client(cx).read(cx).registry().clone()
    }

    /// Shows a new page's rows from the top, measured afresh.
    fn scroll_content_to_top(&self) {
        self.content_list.reset(0);
    }

    /// Opens `section`, as a link elsewhere in the app does.
    pub(crate) fn show_section(
        &mut self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select(section, window, cx);
        self.reveals_nav_row = true;
    }

    fn select(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        if self.section != section {
            self.scroll_content_to_top();
        }
        self.section = section;
        self.mobile_detail_open = true;
        // Agents always opens on the installed agents; leaving an agent's page stops the agent.
        if !matches!(self.agents_page, AgentsPage::Installed) {
            self.show_agents_page(AgentsPage::Installed, window, cx);
        }
        self.leave_forms(cx);
        self.skill_error = None;
        self.mcp_server_error = None;
        self.storage_page.error = None;
        self.sharing_page.clear_error();
        if section == Section::Activity {
            self.follow_activity(cx);
        } else {
            self.close_activity();
        }
        if section == Section::Permissions {
            self.open_permissions(window, cx);
        }
        self.dictation_key_capture = false;
        if section == Section::Threads {
            self.sort_snooze_rows();
        }
        if section == Section::Dictation {
            self.probe_dictation(cx);
        }
        if section == Section::Account
            && let Some(account) = crate::user_account::UserAccountStore::try_global(cx)
        {
            account.update(cx, |account, cx| account.refresh_sessions(cx));
        }
        if section == Section::General {
            self.read_keep_running(cx);
            self.read_terminal_shells(cx);
        }
        if section == Section::Skills {
            self.check_repo_skills(cx);
        }
        self.sync_storage_watch(cx);
        self.sync_network_watch(cx);
        if section == Section::Agents {
            self.registry(cx)
                .update(cx, |registry, cx| registry.refresh_if_stale(cx));
        }
        if section == Section::Instructions {
            self.sync_instructions_input(cx);
        }
        if let Section::Project(key) = section {
            self.project_copies = self.copy_keys(key, cx);
            self.load_project_skills(key, cx);
            if let Some((_, project)) = self.shared_copy(key, cx) {
                // Set before the section's inputs fire their change events, which then write
                // the same values back.
                self.name_input.update(cx, |input, cx| {
                    input.set_placeholder(project.folder_name(), cx);
                    input.set_text(project.custom_name.clone().unwrap_or_default(), cx);
                });
            }
        }
        cx.notify();
    }
}

impl SettingsPage {
    /// Where focus goes as Settings opens: its search, as in Zed.
    pub fn search_focus_handle(&self, cx: &App) -> FocusHandle {
        self.search_input.focus_handle(cx)
    }

    #[cfg(test)]
    pub fn shown_page_title(&self, cx: &App) -> SharedString {
        self.page_title(self.section, cx)
    }

    /// The open page's header, and the rows under it the search keeps. `only_matching` has the
    /// page's title when it's only asked whether the search matches it.
    fn render_content(
        &self,
        only_matching: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (PageHeader, Vec<ContentRow>) {
        self.begin_search_scope(only_matching, cx);
        let (header, mut rows) = self.render_page(window, cx);
        rows.retain_mut(|row| row.is_kept(cx));
        Self::end_search_scope(cx);
        (header, rows)
    }

    fn render_page(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (PageHeader, Vec<ContentRow>) {
        let (header, sections) = match self.section {
            Section::General => (
                self.behavior_header("General", "general-machine", window, cx),
                self.render_general(window, cx),
            ),
            Section::Account => (
                PageHeader::new("Account"),
                self.render_user_account(window, cx),
            ),
            Section::Appearance => (
                PageHeader::new("Appearance"),
                self.render_appearance(window, cx),
            ),
            Section::Notifications => (
                PageHeader::new("Notifications"),
                self.render_notifications(window, cx),
            ),
            Section::Permissions => (PageHeader::new("Permissions"), self.render_permissions(cx)),
            Section::Dictation => (
                PageHeader::new("Dictation"),
                self.render_dictation(window, cx),
            ),
            Section::Threads => (
                self.behavior_header("Threads", "threads-machine", window, cx),
                self.render_threads(window, cx),
            ),
            Section::Subthreads => (
                self.behavior_header("Subthreads", "subthreads-machine", window, cx),
                self.render_subthreads(cx),
            ),
            Section::ThreadTitles => (
                self.thread_titles_header(window, cx),
                self.render_thread_titles(window, cx),
            ),
            Section::Artifacts => (
                self.behavior_header("Artifacts", "artifacts-machine", window, cx),
                self.render_artifacts(window, cx),
            ),
            Section::Agents => {
                return (
                    self.agents_header(window, cx),
                    self.render_agents(window, cx),
                );
            }
            Section::Skills => (
                self.skills_header(window, cx),
                self.render_skills(window, cx),
            ),
            Section::Instructions => (
                self.instructions_header(window, cx),
                self.render_instructions(window, cx),
            ),
            Section::McpServers => (
                self.mcp_servers_header(window, cx),
                self.render_mcp_servers(window, cx),
            ),
            Section::Activity => {
                return (PageHeader::new("Activity"), self.render_activity(cx));
            }
            Section::Machines => (self.machines_header(cx), self.render_machines(window, cx)),
            Section::Sharing => (
                self.sharing_header(window, cx),
                self.render_sharing(window, cx),
            ),
            Section::Storage => {
                return (
                    self.storage_header(window, cx),
                    self.render_storage(window, cx),
                );
            }
            Section::Project(key) => match self.project(key, cx) {
                Some(project) => (
                    self.project_header(key, window, cx),
                    self.render_project(key, project, window, cx),
                ),
                None => (PageHeader::new("General"), self.render_general(window, cx)),
            },
        };
        (
            header,
            sections.into_iter().map(ContentRow::section).collect(),
        )
    }

    /// The open page as a list, as Zed's settings pages are, so a frame lays out only the rows
    /// in view, each on its own.
    fn render_content_list(
        &mut self,
        rows: Vec<ContentRow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut heights: Vec<Option<RowHeight>> = rows.iter().map(ContentRow::height).collect();
        // The last row has the page's margin under it.
        if let Some(last) = heights.last_mut() {
            *last = None;
        }
        let items = content_list_items(rows, cx);
        // Tab goes to the next control only once it's drawn, so with the keyboard the rows just
        // past the view are too.
        self.content_list
            .set_overdraw(if window.last_input_was_keyboard() {
                KEYBOARD_OVERDRAW
            } else {
                px(0.)
            });
        let count = items.len();
        let listed = self.content_list.item_count();
        if count != listed {
            let kept = count.min(listed);
            self.content_list.splice(kept..listed, count - kept);
        }
        let scroll_top = self.content_list.logical_scroll_top();
        let scrolled = scroll_top.item_ix != self.content_scroll_top.item_ix
            || scroll_top.offset_in_item != self.content_scroll_top.offset_in_item;
        self.content_scroll_top = scroll_top;
        // Activity can list thousands of changes, all as tall as each other, so its rows out of
        // view are measured again only as rows come or go, or the text size changes.
        let has_resized_text =
            std::mem::replace(&mut self.content_rem_size, window.rem_size()) != window.rem_size();
        let keeps_heights =
            self.section == Section::Activity && count == listed && !has_resized_text;
        if has_resized_text || (!scrolled && !keeps_heights) {
            // The list lays out the rows in view each frame, but keeps the height a row out of
            // view had when it was last laid out, and anything but a scroll may have changed it
            // (a usage read, a login).
            let first_in_view = scroll_top.item_ix.min(count);
            let viewport_bottom = self.content_list.viewport_bounds().bottom();
            let after_view = (first_in_view..count)
                .find(|&index| {
                    self.content_list
                        .bounds_for_item(index)
                        .is_none_or(|bounds| bounds.top() >= viewport_bottom)
                })
                .unwrap_or(count);
            let rem = window.rem_size();
            let (measured, measured_rem) =
                std::mem::replace(&mut self.content_heights, (heights.clone(), rem));
            // One as tall as what was there before keeps its height: a card can have a
            // thousand of them.
            let keeps_height = |index: usize| {
                let height = heights.get(index).copied().flatten();
                height.is_some()
                    && measured_rem == rem
                    && measured.get(index).copied().flatten() == height
            };
            for out_of_view in [0..first_in_view, after_view..count] {
                let mut start = None;
                for index in out_of_view.clone() {
                    if keeps_height(index) {
                        if let Some(start) = start.take() {
                            self.content_list.remeasure_items(start..index);
                        }
                    } else {
                        start.get_or_insert(index);
                    }
                }
                if let Some(start) = start {
                    self.content_list.remeasure_items(start..out_of_view.end);
                }
            }
        }

        let items = Rc::new(RefCell::new(items));
        let render_item = cx.processor(move |this, index: usize, window, cx| {
            let mut items = items.borrow_mut();
            // The list can lay out a row more than once in a frame, after it was taken.
            if items.get(index).is_none_or(Option::is_none) {
                let (_, rows) = this.render_content(None, window, cx);
                *items = content_list_items(rows, cx);
            }
            items
                .get_mut(index)
                .and_then(Option::take)
                .unwrap_or_else(|| div().into_any_element())
        });
        div()
            .id("settings-content-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .child(list(self.content_list.clone(), render_item).size_full())
            .vertical_scrollbar_for(&self.content_list, window, cx)
            .into_any_element()
    }
}

impl SettingsPage {
    /// Page Up and Page Down, a little less than what's in view, so a row carries over.
    fn scroll_page(&mut self, down: bool, cx: &mut Context<Self>) {
        let distance = self.content_list.viewport_bounds().size.height * 0.9;
        self.content_list
            .scroll_by(if down { distance } else { -distance });
        cx.notify();
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        // The recorder gives the page the keys; going to a field instead ends the recording.
        if self.dictation_key_capture && !self.focus_handle.is_focused(window) {
            self.dictation_key_capture = false;
        }
        self.sync_snooze_rows(window, cx);
        self.update_search(window, cx);
        let (header, content) = if self.shows_no_results() {
            // No page shows, so the bar names none, as t3code's breadcrumb off a section.
            (PageHeader::default(), self.render_no_results())
        } else {
            let (header, rows) = self.render_content(None, window, cx);
            let content = if self.section == Section::Agents
                && matches!(self.agents_page, AgentsPage::Registry)
            {
                self.render_registry(window, cx)
            } else {
                self.render_content_list(rows, window, cx)
            };
            (header, content)
        };
        let is_phone = crate::responsive::is_phone(window);
        let reveals_nav_row = std::mem::take(&mut self.reveals_nav_row);
        let page = h_flex()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &CloseSettings, window, cx| this.escape(window, cx)))
            .on_action(
                cx.listener(|this, _: &menu::SelectFirst, _, cx| this.scroll_page(false, cx)),
            )
            .on_action(cx.listener(|this, _: &menu::SelectLast, _, cx| this.scroll_page(true, cx)))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                this.capture_dictation_key(event, window, cx)
            }))
            .relative()
            .size_full()
            .when(!is_phone, |el| {
                el.rounded(SETTINGS_CORNER_RADIUS)
                    .border_1()
                    .border_color(colors.border)
            })
            .bg(colors.editor_background);
        let page = if crate::responsive::has_phone_chrome(window) {
            page.child(if self.mobile_detail_open {
                self.render_phone_detail_page(header, content, window, cx)
            } else {
                self.render_phone_root_page(window, cx)
            })
        } else {
            page.when(!is_phone || !self.mobile_detail_open, |el| {
                el.child(self.render_nav(reveals_nav_row, window, cx))
            })
            .when(!is_phone || self.mobile_detail_open, |el| {
                el.child(
                    v_flex()
                        .track_focus(&self.content_focus)
                        .when(self.shows_form(), |el| el.key_context(FORM_KEY_CONTEXT))
                        .on_action(cx.listener(|this, _: &menu::Confirm, window, cx| {
                            this.save_form(window, cx)
                        }))
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .child(self.render_header(header, window, cx))
                        .child(content),
                )
            })
        };
        keyboard_scope(div().size_full().child(page), cx)
    }
}

#[cfg(test)]
mod tests;
