//! What the main area shows: opening and starting threads (`modes.rs` has the layout modes),
//! opening and closing Settings over them (Usage and Stats are `sheets.rs`'), Go To's places, and the sidebar and terminal drawer
//! toggles, and the sidebar's keys: ⌘1–⌘9, ⌘⇧[ and ⌘⇧] (⌃⇧Tab and ⌃Tab), the keys shown while ⌘ is held, and
//! Escape clearing the selected cards.

use agentz_protocol::agents::AgentId;
use gpui::{App, Context, Focusable as _, ModifiersChangedEvent, Subscription, Window};
use ui::prelude::*;
use util::ResultExt as _;

use super::attention::notification_tag;
use super::{MainView, OpenThread, OverlayKind, Shell, ThreadView};
use crate::agent_view::{AgentView, AgentViewEvent};
use crate::app_settings::AppSettingsStore;
use crate::go_to_picker::Place;
use crate::machines::{MachineId, ProjectKey, ThreadKey};
use crate::panel_layouts::PanelLayouts;
use crate::settings_page::{SettingsPage, SettingsPageEvent};
use crate::sidebar::{Direction, NextThread, OpenCard, PreviousThread};
use crate::spaces_view::AfterOpen;
use crate::tabbed_panel::PanelTab;
use crate::terminal_thread_view::TerminalThreadView;
use crate::terminal_view;
use crate::thread_entity::AgentThread;
use crate::{OpenInEditor, OpenSettings, ToggleSidebar, ToggleTerminalDrawer};

impl Shell {
    pub(super) fn open_agent_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(&OpenSettings, window, cx);
        if let Some((page, _)) = &self.settings_page {
            page.update(cx, |page, cx| page.show_agents(window, cx));
        }
    }

    /// Manage Accounts…, from an agent's accounts in a thread's agent picker.
    pub(super) fn open_agent_accounts(
        &mut self,
        machine: MachineId,
        agent_id: &AgentId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(&OpenSettings, window, cx);
        if let Some((page, _)) = &self.settings_page {
            page.update(cx, |page, cx| {
                page.show_agent_accounts(machine, agent_id, window, cx)
            });
        }
    }

    /// Manage Models…, from a thread's model picker.
    pub(super) fn open_agent_models(
        &mut self,
        machine: MachineId,
        agent_id: &AgentId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(&OpenSettings, window, cx);
        if let Some((page, _)) = &self.settings_page {
            page.update(cx, |page, cx| {
                page.show_agent_models(machine, agent_id, window, cx)
            });
        }
    }

    /// Settings › Dictation, from a dictation's capsule.
    pub(super) fn open_dictation_settings(
        &mut self,
        _: &crate::OpenDictationSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(&OpenSettings, window, cx);
        if let Some((page, _)) = &self.settings_page {
            page.update(cx, |page, cx| {
                page.show_section(crate::settings_page::Section::Dictation, window, cx)
            });
        }
    }

    /// The setting an agent changed, from its tool row.
    pub(super) fn open_settings_place(
        &mut self,
        machine: MachineId,
        place: &agentz_protocol::setup::SettingsPlace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(&OpenSettings, window, cx);
        if let Some((page, _)) = &self.settings_page {
            page.update(cx, |page, cx| page.show_place(machine, place, window, cx));
        }
    }

    /// Cmd-J with focus outside the thread view (the Changes panel, the sidebar): the open
    /// thread's terminal. With focus inside, the thread view handles it first. A full screen
    /// panel makes room for it, and a drawer that was open behind it shows rather than closes.
    pub(super) fn toggle_terminal_drawer(
        &mut self,
        action: &ToggleTerminalDrawer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.view(cx) != MainView::Agents || self.has_sheet() {
            return;
        }
        let view = self
            .active_thread
            .and_then(|thread_id| self.open_threads.get(&thread_id))
            .map(|open_thread| open_thread.view.clone());
        if let Some(ThreadView::Agent(view)) = view {
            let was_behind_panel =
                view.read(cx).can_toggle_drawer(cx) && self.leave_panel_full_screen(cx);
            view.update(cx, |view, cx| {
                if !(was_behind_panel && view.focus_open_drawer(window, cx)) {
                    view.toggle_terminal_drawer(action, window, cx)
                }
            });
        }
    }

    /// Cmd-Shift-O with focus outside the thread view: the open thread's folder in its editor.
    pub(super) fn open_in_editor(
        &mut self,
        action: &OpenInEditor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.view(cx) != MainView::Agents || self.has_sheet() {
            return;
        }
        let view = self
            .active_thread
            .and_then(|thread_id| self.open_threads.get(&thread_id))
            .map(|open_thread| open_thread.view.clone());
        if let Some(ThreadView::Agent(view)) = view {
            view.update(cx, |view, cx| view.open_in_editor(action, window, cx));
        }
    }

    pub(super) fn toggle_sidebar(
        &mut self,
        _: &ToggleSidebar,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::responsive::sidebar_is_drawer(window) {
            self.tablet_drawer_open = !self.tablet_drawer_open;
            cx.notify();
            return;
        }
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| settings.is_sidebar_hidden = !settings.is_sidebar_hidden,
                cx,
            )
        });
        self.spaces_view.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    pub(super) fn open_settings(
        &mut self,
        _: &OpenSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = match &self.settings_page {
            Some((page, _)) => page.clone(),
            None => {
                let page = cx.new(SettingsPage::new);
                let subscription =
                    cx.subscribe_in(&page, window, |this, _, event, window, cx| match event {
                        SettingsPageEvent::Close => this.close_settings(window, cx),
                        SettingsPageEvent::EditMachine(profile) => {
                            this.open_machine_modal(profile.as_ref(), window, cx)
                        }
                        SettingsPageEvent::PairMachine(found) => {
                            this.open_pair_modal(found.clone(), window, cx)
                        }

                        SettingsPageEvent::Confirm(request) => {
                            this.open_confirm_dialog(request.clone(), window, cx)
                        }
                        SettingsPageEvent::OpenThread(thread) => {
                            this.open_thread(*thread, window, cx)
                        }
                        SettingsPageEvent::OpenDialog(dialog) => {
                            this.open_account_dialog(dialog.clone(), window, cx)
                        }
                        SettingsPageEvent::ImportDialog(dialog) => {
                            this.open_import_skills_dialog(dialog.clone(), window, cx)
                        }
                        SettingsPageEvent::GitHubDialog(dialog) => this.open_settings_overlay(
                            OverlayKind::GitHubSkills,
                            dialog.clone(),
                            window,
                            cx,
                        ),
                        SettingsPageEvent::OpenMcpSignIn(dialog) => {
                            this.open_mcp_sign_in(dialog.clone(), window, cx)
                        }
                        SettingsPageEvent::ChooseIcon(picker) => this.open_settings_overlay(
                            OverlayKind::ProjectIcon,
                            picker.clone(),
                            window,
                            cx,
                        ),
                        SettingsPageEvent::ChooseIconFile(picker) => this.open_settings_overlay(
                            OverlayKind::ProjectIconFile,
                            picker.clone(),
                            window,
                            cx,
                        ),
                        SettingsPageEvent::OpenUserAccount(mode) => {
                            this.open_user_account_modal(*mode, window, cx)
                        }
                    });
                // From Usage or Stats, focus goes back where it would have from them.
                if !self.replace_sheet(cx) {
                    self.sheet_previous_focus = window.focused(cx);
                }
                self.settings_page = Some((page.clone(), subscription));
                page
            }
        };
        // Zed's settings open on their search.
        window.focus(&page.read(cx).search_focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn open_project_settings(
        &mut self,
        project_id: ProjectKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(&OpenSettings, window, cx);
        if let Some((page, _)) = &self.settings_page {
            page.update(cx, |page, cx| page.show_project(project_id, window, cx));
        }
    }

    pub(super) fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_page.take().is_none() {
            return;
        }
        self.account_dialog = None;
        self.drop_mcp_sign_in(cx);
        self.give_back_sheet_focus(window, cx);
    }

    pub(super) fn open_machine_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(&OpenSettings, window, cx);
        if let Some((page, _)) = &self.settings_page {
            page.update(cx, |page, cx| page.show_machines(window, cx));
        }
    }

    pub(super) fn open_account_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(&OpenSettings, window, cx);
        if let Some((page, _)) = &self.settings_page {
            page.update(cx, |page, cx| page.show_account(window, cx));
        }
    }

    pub(super) fn open_thread(
        &mut self,
        thread_id: ThreadKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A task delegated to another machine opens there.
        let thread_id = self.machines.read(cx).working_thread(thread_id, cx);
        if self.in_workspace(cx) {
            self.open_in_workspace(thread_id, None, window, cx);
            return;
        }
        self.settings_page = None;
        self.usage_sheet = None;
        self.sheet_previous_focus = None;
        self.mobile_showing_thread = true;
        self.tablet_drawer_open = false;
        self.change_mode(PanelLayouts::threads_mode(cx), window, cx);
        self.clear_full_place();
        if !self.open_threads.contains_key(&thread_id) {
            let Some(open_thread) = self.start_thread(thread_id, false, window, cx) else {
                return;
            };
            self.open_threads.insert(thread_id, open_thread);
        }
        // Leaving a thread keeps its view hidden, saving what's typed, so going back is
        // instant; the oldest kept views close. Either way the server no longer counts the
        // thread as open: it runs its agent without a view, sends its queued messages, and
        // stops it once no window has had the thread open for a while. A draft, a new thread
        // before its first message, is removed then, unless something is typed. A thread
        // dictating keeps its view however many were left since: its view is the session's
        // target, and returning to it must return to the same composer.
        self.active_thread = Some(thread_id);
        self.keep_recent_threads(thread_id, cx);
        self.active_project = self.project_of(thread_id, cx);
        self.pending_draft = None;
        if self
            ._starting_draft
            .as_ref()
            .is_some_and(|(for_pane, _)| !*for_pane)
        {
            self._starting_draft = None;
        }
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.set_active_thread(Some(thread_id), cx)
        });
        if let Some(open_thread) = self.open_threads.get(&thread_id) {
            window.focus(&open_thread.view.focus_handle(cx), cx);
        }
        self.mark_active_thread_viewed(window, cx);
        self.sync_panel(cx);
    }

    /// Hides the terminal threads kept open but not shown, so their terminals stop streaming
    /// frames until shown again. `covered` is whether the thread's area is out of view.
    pub(super) fn sync_hidden_terminal_threads(&self, covered: bool, cx: &mut App) {
        for (thread_id, open_thread) in &self.open_threads {
            if let ThreadView::Terminal(view) = &open_thread.view {
                let hidden = covered || self.active_thread != Some(*thread_id);
                view.update(cx, |view, cx| view.set_hidden(hidden, cx));
            }
        }
    }

    /// Whether the user can see the thread right now, as Zed's `agent_status_visible` decides.
    pub(super) fn is_thread_visible(
        &self,
        thread_id: ThreadKey,
        window: &Window,
        cx: &App,
    ) -> bool {
        if !window.is_window_active() || self.has_sheet() {
            return false;
        }
        match self.view(cx) {
            MainView::Agents => {
                self.active_thread == Some(thread_id) && self.thing_in_place(cx).is_none()
            }
            MainView::Workspaces => self.spaces_view.read(cx).shows_thread(thread_id, cx),
        }
    }

    pub(super) fn mark_active_thread_viewed(&self, window: &Window, cx: &mut Context<Self>) {
        let Some(thread_id) = self.active_thread else {
            return;
        };
        if self.view(cx) == MainView::Agents && self.is_thread_visible(thread_id, window, cx) {
            if let Some(store) = self.machines.read(cx).projects(thread_id.machine, cx) {
                store.update(cx, |store, cx| store.mark_viewed(thread_id.thread, cx));
            }
            cx.dismiss_system_notification(&notification_tag(thread_id))
                .detach();
        }
    }

    /// A view of the thread, for the main view or, `in_panel`, a tab of the tabbed panel.
    pub(super) fn start_thread(
        &mut self,
        key: ThreadKey,
        in_panel: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<OpenThread> {
        let client = self.machines.read(cx).client(key.machine, cx)?;
        let thread_id = key.thread;
        let thread = client
            .read(cx)
            .projects()
            .read(cx)
            .thread(thread_id)?
            .clone();
        if let Some(command) = thread.terminal.clone() {
            let title = SharedString::from(thread.title);
            let has_agent = client
                .read(cx)
                .projects()
                .read(cx)
                .terminal_agent(thread_id)
                .is_some();
            let view = cx.new(|cx| {
                let mut view = TerminalThreadView::new(&client, thread_id, title, command, cx);
                view.set_has_agent(has_agent, cx);
                view
            });
            return Some(OpenThread {
                view: ThreadView::Terminal(view),
                _subscriptions: Vec::new(),
            });
        }
        let agent_id = thread.agent_id.clone().map(AgentId::new);
        let agent_thread = AgentThread::shared(&client, thread_id, cx);
        let title = SharedString::from(thread.title);
        let is_archived = thread.archived_at.is_some();
        let store = client.read(cx).projects().clone();
        let view = cx.new(|cx| {
            let mut view = AgentView::new(thread_id, agent_thread, title, agent_id, cx);
            view.set_archived(is_archived, cx);
            if in_panel {
                view.show_in_panel_tab(cx);
            }
            view
        });
        let view_subscription = cx.subscribe_in(
            &view,
            window,
            move |this, _, event, window, cx| match event {
                AgentViewEvent::Unarchive => {
                    store.update(cx, |store, cx| store.unarchive_thread(thread_id, cx))
                }
                AgentViewEvent::OpenThread(other) => this.open_thread(
                    ThreadKey {
                        machine: key.machine,
                        thread: *other,
                    },
                    window,
                    cx,
                ),
                AgentViewEvent::OpenThreadOn(other) => this.open_thread(*other, window, cx),
                AgentViewEvent::OpenInPanel(other) => {
                    this.open_in_panel(PanelTab::thread(*other), window, cx)
                }
                AgentViewEvent::OpenFile { path, line } => {
                    this.open_file_in_panel(key.machine, path, *line, window, cx)
                }
                AgentViewEvent::BackToThread => {
                    this.leave_full_place(cx);
                }
                AgentViewEvent::ToggleTerminalTab => this.toggle_terminal_tab(cx),
                AgentViewEvent::ShowTerminalTab => {
                    this.open_in_panel(PanelTab::Terminal, window, cx)
                }
                // Only a workspace pane's view asks for one in a pane.
                AgentViewEvent::OpenTerminal(_) => {}
                AgentViewEvent::TogglePanel => this.toggle_panel(cx),
                AgentViewEvent::TerminalTabFullScreen => this.toggle_panel_full_screen(cx),
                AgentViewEvent::TerminalTabClosed => {
                    this.close_terminal_tab_of(key, cx);
                }
                AgentViewEvent::OpenChangesAgainstBase => {
                    this.open_diff_against_base(key, window, cx)
                }
                AgentViewEvent::OpenChanges => this.open_all_changes(key, window, cx),
                AgentViewEvent::Confirm(request) => {
                    this.open_confirm_dialog(request.clone(), window, cx)
                }
                AgentViewEvent::OpenMcpSignIn(dialog) => {
                    this.open_mcp_sign_in(dialog.clone(), window, cx)
                }
                AgentViewEvent::OpenAddSecret(dialog) => {
                    this.open_add_secret(dialog.clone(), window, cx)
                }
                AgentViewEvent::NewThreadInProject(project) => this.start_draft(
                    ProjectKey {
                        machine: key.machine,
                        project: *project,
                    },
                    None,
                    window,
                    cx,
                ),
                AgentViewEvent::OpenAgentModels { agent_id } => {
                    this.open_agent_models(key.machine, agent_id, window, cx)
                }
                AgentViewEvent::OpenSettingsPlace(place) => {
                    this.open_settings_place(key.machine, place, window, cx)
                }
                AgentViewEvent::Replaced { thread, draft } => {
                    this.open_thread(*thread, window, cx);
                    if let Some(OpenThread {
                        view: ThreadView::Agent(view),
                        ..
                    }) = this.open_threads.get(thread)
                    {
                        let draft = draft.clone();
                        view.update(cx, |view, cx| view.set_composer_draft(draft, cx));
                    }
                }
            },
        );
        Some(OpenThread {
            view: ThreadView::Agent(view),
            _subscriptions: vec![view_subscription],
        })
    }

    /// Shows the place in its view and focuses it.
    pub(super) fn go_to(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        if let Place::Thread(thread) = place {
            self.open_thread(thread, window, cx);
            return;
        }
        if let Place::Message {
            thread,
            entry,
            query,
        } = place
        {
            // Where the thread opens: a task delegated to another machine opens there.
            let thread = self.machines.read(cx).working_thread(thread, cx);
            if self.in_workspace(cx) {
                let find = AfterOpen::Find { entry, query };
                self.open_in_workspace(thread, Some(find), window, cx);
                return;
            }
            self.open_thread(thread, window, cx);
            if self.active_thread == Some(thread)
                && let Some(OpenThread {
                    view: ThreadView::Agent(view),
                    ..
                }) = self.open_threads.get(&thread)
            {
                view.update(cx, |view, cx| {
                    view.find_at_message(query, entry, window, cx)
                });
            }
            return;
        }
        self.set_view(MainView::Workspaces, window, cx);
        self.spaces_view.update(cx, |view, cx| match place {
            Place::Space(space) => view.activate_space(space, window, cx),
            Place::Tab(tab) => view.activate_tab(tab, window, cx),
            Place::Pane(pane) => view.focus_pane(pane, window, cx),
            Place::Thread(_) | Place::Message { .. } => {}
        });
    }

    /// Focus goes back to what the main area shows.
    pub(crate) fn focus_main(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((page, _)) = &self.settings_page {
            window.focus(&page.focus_handle(cx), cx);
            return;
        }
        if let Some(focus) = self.usage_sheet_focus(cx) {
            window.focus(&focus, cx);
            return;
        }
        match self.view(cx) {
            MainView::Agents => match self
                .active_thread
                .and_then(|thread_id| self.open_threads.get(&thread_id))
            {
                Some(open_thread) => {
                    window.focus(&open_thread.view.focus_handle(cx), cx);
                    // What covers it takes the focus once it's drawn.
                    if let Some((_, tab)) = self.thing_in_place(cx) {
                        self.focus_tab(&tab, window, cx);
                        self.focus_panel_tab = Some(tab);
                    }
                }
                None => window.focus(&self.focus_handle, cx),
            },
            MainView::Workspaces => self
                .spaces_view
                .update(cx, |view, cx| view.focus_active(window, cx)),
        }
    }

    /// ⌘1–⌘9: the card at that place in the sidebar.
    pub(super) fn open_card(
        &mut self,
        action: &OpenCard,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(card) = self.sidebar.read(cx).card_at(action.0, cx) {
            self.open_thread(card, window, cx);
        }
    }

    /// ⌘⇧[ or ⌃⇧Tab: the card above the open thread's, or the last above the first.
    pub(super) fn open_previous_card(
        &mut self,
        _: &PreviousThread,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_adjacent_card(Direction::Previous, window, cx);
    }

    /// ⌘⇧] or ⌃Tab: the card below the open thread's, or the first below the last.
    pub(super) fn open_next_card(
        &mut self,
        _: &NextThread,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_adjacent_card(Direction::Next, window, cx);
    }

    fn open_adjacent_card(
        &mut self,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(card) = self.sidebar.read(cx).adjacent_card(direction, cx) {
            self.open_thread(card, window, cx);
        }
    }

    /// Holding ⌘ shows the cards' keys in the Threads view, unless a terminal has the keys:
    /// holding a modifier is routine there (t3code's `shouldShowThreadJumpHintsForModifiers`).
    pub(super) fn modifiers_changed(
        &mut self,
        event: &ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let in_terminal = window
            .context_stack()
            .iter()
            .any(|context| context.contains(terminal_view::KEY_CONTEXT));
        let can_show = self.view(cx) == MainView::Agents && !self.has_sheet() && !in_terminal;
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.modifiers_changed(event.modifiers, can_show, cx)
        });
    }

    /// Puts back what's held: a thread slides to where it was in the list, or its label fades
    /// out of it, and tabs, panes and workspaces are where they were at once.
    fn cancel_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.cancel_drag(cx));
        self.panel_tab_drag = None;
        self.spaces_view.update(cx, |view, cx| view.cancel_drag(cx));
        cx.stop_active_drag(window);
        cx.notify();
    }

    /// Escape first cancels a drag, as Zed's workspace does, then clears the cards' selection,
    /// wherever the keys are, so it doesn't also stop a turn or close a panel. A menu open over
    /// the selection closes first.
    pub(super) fn take_escape_first(window: &mut Window, cx: &mut Context<Self>) -> Subscription {
        let shell = cx.entity().downgrade();
        let window_id = window.window_handle().window_id();
        cx.intercept_keystrokes(move |event, window, cx| {
            let keystroke = &event.keystroke;
            if window.window_handle().window_id() != window_id
                || keystroke.key != "escape"
                || keystroke.modifiers.number_of_modifiers() > 0
            {
                return;
            }
            if cx.has_active_drag() {
                shell
                    .update(cx, |shell, cx| shell.cancel_drag(window, cx))
                    .log_err();
                cx.stop_propagation();
                return;
            }
            if window
                .context_stack()
                .iter()
                .any(|context| context.contains("menu"))
            {
                return;
            }
            let cleared = shell
                .update(cx, |shell, cx| {
                    shell
                        .sidebar
                        .update(cx, |sidebar, cx| sidebar.clear_card_selection(cx))
                })
                .unwrap_or(false);
            if cleared {
                cx.stop_propagation();
            }
        })
    }
}
