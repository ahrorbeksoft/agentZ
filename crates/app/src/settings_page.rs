//! The settings page, laid out like t3code's: a list of pages on the left under small headings
//! (agentZ: General, Appearance, Notifications; Threads: Threads, Subthreads, Thread titles,
//! Artifacts; Agents: Agents, Skills, MCP Servers; Machines: Machines, Storage; then one
//! entry per project) under Zed's search, and the chosen page's rows on the right. The shell
//! shows it as a sheet over the window.

mod account_card;
mod account_dialog;
mod account_entries;
mod account_limits;
mod accounts_menu;
mod accounts_tab;
mod agent_defaults;
mod agent_env;
mod agent_models;
mod agent_page;
mod agent_panel;
mod agent_threads;
mod agents_list;
mod appearance;
mod artifacts;
mod custom_agent;
mod defaults;
mod dictation;
mod general;
mod machines_page;
mod mcp_servers;
mod nav;
mod notifications;
mod permissions;
mod project_page;
mod rows;
mod search;
mod sharing;
mod skills;
mod storage;
mod subthread_open;
mod thread_titles;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use agentz_protocol::agents::AgentId;
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    ListAlignment, ListOffset, ListState, ScrollHandle, Subscription, Task,
    UniformListScrollHandle, Window, actions, list,
};
use text_input::{TextInput, TextInputEvent};
use ui::{ScrollableHandle as _, Tooltip, WithScrollbar as _, prelude::*};

use crate::app_settings::{AppSettingsStore, MachineProfile};
use crate::confirm_dialog::ConfirmRequest;
use crate::form_fields::{FocusNextField, FocusPreviousField};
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
use project_page::next_copy;
pub(crate) use project_page::remove_workspace;
use rows::{
    ContentRow, content_list_items, on_page, render_row, render_row_with_note, render_rows,
    render_section, render_section_with_actions, render_section_with_note,
};

const KEY_CONTEXT: &str = "SettingsPage";
const ACCOUNT_RENAME_KEY_CONTEXT: &str = "AccountRename";
const ACCOUNT_DIALOG_KEY_CONTEXT: &str = "AccountDialog";
/// An account card's avatar, which its limits line up after.
const AVATAR_SIZE: Pixels = px(32.);
/// A window's column in an agent's table of account lines, and the gap between columns.
/// Narrower than the design's 128 and 18, so three windows leave room for an email.
const USAGE_COLUMN_WIDTH: Pixels = px(112.);
const USAGE_COLUMN_GAP: Pixels = px(16.);
/// An account's avatar in a menu and on its trigger.
const MENU_AVATAR_SIZE: Pixels = px(16.);
const CONTENT_WIDTH: Pixels = px(720.);
/// The sections list, as wide as Zed's settings window's.
const NAV_WIDTH: Pixels = px(226.);
/// The sheet's corners, which the page rounds itself: an element's content isn't clipped to
/// its rounded corners.
pub const SETTINGS_CORNER_RADIUS: Pixels = px(12.);
/// The space above each of a page's sections.
const SECTION_SPACING: Rems = rems(1.5);
/// The space between an agent's account cards.
const ACCOUNT_SPACING: Rems = rems(0.625);
/// An account's avatar on its line, with several accounts.
const LINE_AVATAR_SIZE: Pixels = px(26.);
/// An account's card in its dialog, and Add Account's dialog.
const ACCOUNT_DIALOG_WIDTH: Pixels = px(600.);
pub(crate) const ADD_ACCOUNT_DIALOG_WIDTH: Pixels = px(480.);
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
        KeyBinding::new("escape", menu::Cancel, Some(ACCOUNT_DIALOG_KEY_CONTEXT)),
        KeyBinding::new("enter", text_input::Newline, Some("SkillBody > TextInput")),
    ]);
    crate::form_fields::bind_keys(KEY_CONTEXT, cx);
}

pub enum SettingsPageEvent {
    Close,
    /// Open the Add Machine dialog, or Edit… for the machine given.
    EditMachine(Option<MachineProfile>),
    /// Ask before a destructive action, in the shell's modal layer.
    Confirm(ConfirmRequest),
    /// Leave settings for the thread, as an agent's Threads tab opens one.
    OpenThread(ThreadKey),
    /// Show an account's dialog, in the shell's modal layer.
    OpenDialog(Entity<AccountDialog>),
    /// Show a project's Choose icon dialog, in the shell's modal layer.
    ChooseIcon(Entity<ProjectIconPicker>),
    /// Show a project's Choose file picker, in the shell's modal layer.
    ChooseIconFile(Entity<ProjectImagePicker>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Section {
    General,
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
    McpServers,
    Machines,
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
    /// The machine whose agents Settings › Agents shows.
    agents_machine: MachineId,
    /// What Settings › Thread titles shows: Shared, or a machine's own.
    titles_scope: sharing::MachineScope,
    /// Skills and MCP Servers show Shared rather than `agents_machine`'s.
    lists_shared: bool,
    /// Storage shows Shared's cleanup rules rather than `agents_machine`.
    storage_shared: bool,
    /// The next keystroke becomes Dictation's custom push-to-talk key.
    dictation_key_capture: bool,
    agent_search: Entity<TextInput>,
    /// Zed's "Search settings…" atop the sections list.
    search_input: Entity<TextInput>,
    search: search::SearchState,
    /// Machines whose server is being updated, so a second click doesn't restart it midway.
    updating: HashSet<MachineId>,
    /// Whether this Mac's server has a launch agent, so it starts at login.
    starts_at_login: bool,
    agents_page: AgentsPage,
    registry_filter: RegistryFilter,
    skills_page: skills::SkillsPage,
    /// Why adding or deleting a skill failed.
    skill_error: Option<SharedString>,
    /// Add from Folder…, from picking the folder until the server has the skill.
    adding_skill: Option<Task<()>>,
    mcp_servers_page: mcp_servers::McpServersPage,
    /// Why deleting or switching an MCP server failed.
    mcp_server_error: Option<SharedString>,
    /// Choose… for the window's picture, from picking the file until the window shows it.
    choosing_picture: Option<Task<()>>,
    /// Why the picture picked couldn't be used.
    picture_error: Option<SharedString>,
    storage_page: storage::StoragePage,
    permissions: permissions::PermissionsState,
    nav_scroll: ScrollHandle,
    /// The open section's rows, a list as Zed's settings pages are: laying out a page whole
    /// made each frame of a scroll slow (taffy measures every row again at each level of
    /// nesting), so a frame lays out the rows in view, each on its own.
    content_list: ListState,
    /// How far the content was scrolled when it was last drawn, which tells a scroll's frames
    /// from changes to its rows.
    content_scroll_top: ListOffset,
    registry_scroll: UniformListScrollHandle,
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
                    this.agents_machine = MachineId::Local;
                }
                this.sync_storage_watch(cx);
                cx.notify();
            }),
            cx.observe(&app_settings, |this, _, cx| {
                this.search.pages_changed();
                cx.notify();
            }),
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
        subscriptions.push(
            cx.on_release(|this: &mut Self, cx| {
                this.unwatch_storage(this.storage_page.watched, cx)
            }),
        );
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
        Self {
            focus_handle: cx.focus_handle(),
            machines,
            app_settings,
            section: Section::General,
            project_copies: Vec::new(),
            name_input,
            agents_machine: MachineId::Local,
            titles_scope: sharing::MachineScope::Shared,
            lists_shared: true,
            storage_shared: false,
            dictation_key_capture: false,
            agent_search,
            search_input,
            search: search::SearchState::default(),
            updating: Default::default(),
            starts_at_login: crate::login_item::is_enabled(),
            agents_page: AgentsPage::Installed,
            registry_filter: RegistryFilter::All,
            skills_page: skills::SkillsPage::List,
            skill_error: None,
            adding_skill: None,
            choosing_picture: None,
            picture_error: None,
            mcp_servers_page: mcp_servers::McpServersPage::List,
            mcp_server_error: None,
            storage_page: storage::StoragePage::default(),
            permissions: permissions::PermissionsState::default(),
            nav_scroll: ScrollHandle::new(),
            content_list: ListState::new(0, ListAlignment::Top, px(0.)).measure_all(),
            content_scroll_top: ListOffset::default(),
            registry_scroll: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    pub fn show_agents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select(Section::Agents, window, cx);
    }

    pub fn show_machines(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select(Section::Machines, window, cx);
    }

    pub fn show_project(&mut self, key: ProjectKey, window: &mut Window, cx: &mut Context<Self>) {
        self.select(Section::Project(key), window, cx);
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
            self.select(Section::Agents, window, cx);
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

    fn select(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        if self.section != section {
            self.scroll_content_to_top();
        }
        self.section = section;
        // Agents always opens on the installed agents; leaving an agent's page stops the agent.
        if !matches!(self.agents_page, AgentsPage::Installed) {
            self.show_agents_page(AgentsPage::Installed, window, cx);
        }
        self.skills_page = skills::SkillsPage::List;
        self.skill_error = None;
        self.mcp_servers_page = mcp_servers::McpServersPage::List;
        self.mcp_server_error = None;
        self.storage_page.error = None;
        if section == Section::Permissions {
            self.open_permissions(window, cx);
        }
        self.dictation_key_capture = false;
        if section == Section::Dictation {
            self.probe_dictation(cx);
        }
        self.sync_storage_watch(cx);
        if section == Section::Agents {
            self.registry(cx)
                .update(cx, |registry, cx| registry.refresh_if_stale(cx));
        }
        if let Section::Project(key) = section {
            self.project_copies = self.copy_keys(key, cx);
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

    /// The open page's header, and the rows under it the search keeps.
    fn render_content(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, Vec<ContentRow>) {
        self.begin_search_scope(cx);
        let (header, mut rows) = self.render_page(window, cx);
        rows.retain_mut(|row| row.is_kept(cx));
        Self::end_search_scope(cx);
        (header, rows)
    }

    fn render_page(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, Vec<ContentRow>) {
        let headline = |title: SharedString| {
            Headline::new(title)
                .size(HeadlineSize::Small)
                .into_any_element()
        };
        let (header, sections) = match self.section {
            Section::General => (headline("General".into()), self.render_general(window, cx)),
            Section::Appearance => (
                headline("Appearance".into()),
                self.render_appearance(window, cx),
            ),
            Section::Notifications => (
                headline("Notifications".into()),
                self.render_notifications(window, cx),
            ),
            Section::Permissions => (headline("Permissions".into()), self.render_permissions(cx)),
            Section::Dictation => (
                headline("Dictation".into()),
                self.render_dictation(window, cx),
            ),
            Section::Threads => (headline("Threads".into()), self.render_threads(window, cx)),
            Section::Subthreads => (
                headline("Subthreads".into()),
                self.render_subthreads(window, cx),
            ),
            Section::ThreadTitles => (
                self.render_thread_titles_header(window, cx),
                self.render_thread_titles(window, cx),
            ),
            Section::Artifacts => (
                headline("Artifacts".into()),
                self.render_artifacts(window, cx),
            ),
            Section::Agents => {
                return (
                    self.render_agents_header(window, cx),
                    self.render_agents(window, cx),
                );
            }
            Section::Skills => (
                self.render_skills_header(window, cx),
                self.render_skills(window, cx),
            ),
            Section::McpServers => (
                self.render_mcp_servers_header(window, cx),
                self.render_mcp_servers(window, cx),
            ),
            Section::Machines => (headline("Machines".into()), self.render_machines(cx)),
            Section::Storage => (
                self.render_storage_header(window, cx),
                self.render_storage(window, cx),
            ),
            Section::Project(key) => match self.project(key, cx) {
                Some(project) => (
                    self.render_project_header(key, window, cx),
                    self.render_project(key, project, window, cx),
                ),
                None => (headline("General".into()), self.render_general(window, cx)),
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
        header: AnyElement,
        rows: Vec<ContentRow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let items = content_list_items(header, rows);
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
        if !scrolled {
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
            self.content_list.remeasure_items(0..first_in_view);
            self.content_list.remeasure_items(after_view..count);
        }

        let items = Rc::new(RefCell::new(items));
        let render_item = cx.processor(move |this, index: usize, window, cx| {
            let mut items = items.borrow_mut();
            // The list can lay out a row more than once in a frame, after it was taken.
            if items.get(index).is_none_or(Option::is_none) {
                let (header, rows) = this.render_content(window, cx);
                *items = content_list_items(header, rows);
            }
            items
                .get_mut(index)
                .and_then(Option::take)
                .unwrap_or_else(|| div().into_any_element())
        });
        div()
            .id("settings-content-scroll")
            .flex_1()
            .min_w_0()
            .h_full()
            .child(list(self.content_list.clone(), render_item).size_full())
            .vertical_scrollbar_for(&self.content_list, window, cx)
            .into_any_element()
    }
}

impl SettingsPage {
    /// Tab and Shift-Tab go round the open form's fields, as in Zed's forms. Elsewhere, as in
    /// the search, they do nothing.
    fn focus_next_field(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let fields: Vec<&Entity<TextInput>> = match (self.section, &self.agents_page) {
            (Section::Agents, AgentsPage::CustomAgent(form)) => form.fields(),
            (Section::McpServers, _) => match &self.mcp_servers_page {
                mcp_servers::McpServersPage::Form(form) => form.fields(),
                mcp_servers::McpServersPage::List => Vec::new(),
            },
            (Section::Skills, _) => match &self.skills_page {
                skills::SkillsPage::Create(form) => form.fields().to_vec(),
                skills::SkillsPage::List => Vec::new(),
            },
            _ => Vec::new(),
        };
        let fields: Vec<FocusHandle> = fields
            .into_iter()
            .map(|input| input.focus_handle(cx))
            .collect();
        crate::form_fields::focus_next_field(&fields, forward, window, cx);
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        self.update_search(window, cx);
        let content = if self.shows_no_results() {
            self.render_no_results()
        } else {
            let (header, rows) = self.render_content(window, cx);
            if self.section == Section::Agents && matches!(self.agents_page, AgentsPage::Registry) {
                self.render_registry(header, window, cx)
            } else {
                self.render_content_list(header, rows, window, cx)
            }
        };
        h_flex()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|_, _: &CloseSettings, _, cx| cx.emit(SettingsPageEvent::Close)))
            .on_action(cx.listener(|this, _: &FocusNextField, window, cx| {
                this.focus_next_field(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FocusPreviousField, window, cx| {
                this.focus_next_field(false, window, cx)
            }))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                this.capture_dictation_key(event, cx)
            }))
            .relative()
            .size_full()
            .rounded(SETTINGS_CORNER_RADIUS)
            .border_1()
            .border_color(colors.border)
            .bg(colors.editor_background)
            .child(self.render_nav(window, cx))
            .child(content)
            .child(
                div()
                    .debug_selector(|| "close-settings".into())
                    .absolute()
                    .top_2p5()
                    .right_2p5()
                    .child(
                        IconButton::new("close-settings", IconName::Close)
                            .icon_size(IconSize::Small)
                            .tooltip(|_, cx| {
                                Tooltip::for_action("Close Settings", &CloseSettings, cx)
                            })
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsPageEvent::Close))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests;
