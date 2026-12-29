//! What the main area shows: opening and starting threads (`side_panel.rs` has the side panel's
//! state), opening and closing Settings over them (Usage and Stats are `sheets.rs`'), Go To's
//! places, the sidebar's toggle, and the sidebar's keys: ⌘1–⌘9, ⌘⇧[ and ⌘⇧] (⌃⇧Tab
//! and ⌃Tab), the keys shown while ⌘ is held, and Escape clearing the selected cards and
//! closing the sidebar over the thread.

use agentz_protocol::agents::AgentId;
use agentz_protocol::diff::DiffScope;
use gpui::{
    App, Context, FocusHandle, Focusable as _, ModifiersChangedEvent, Subscription, Task, Window,
};
use ui::prelude::*;
use util::ResultExt as _;

use super::attention::notification_tag;
use super::{OpenThread, OverlayKind, Shell, ThreadView};
use crate::agent_view::{AgentView, AgentViewEvent, ComposerDraft};
use crate::app_settings::AppSettingsStore;
use crate::go_to_picker::Place;
use crate::machines::{MachineId, ProjectKey, ThreadKey};
use crate::panel_layouts::PanelLayouts;
use crate::settings_page::{SettingsPage, SettingsPageEvent};
use crate::sidebar::{
    Direction, NextThread, OpenCard, PreviousThread, RENAME_KEY_CONTEXT, SEARCH_KEY_CONTEXT,
};
use crate::tabbed_panel::PanelTab;
use crate::terminal_thread_view::{TerminalThreadEvent, TerminalThreadView};
use crate::terminal_view;
use crate::thread_entity::AgentThread;
use crate::{BrowseFiles, OpenInEditor, OpenSettings, ToggleSidebar};

impl Shell {
    pub(super) fn open_agent_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(&OpenSettings, window, cx);
        if let Some((page, _)) = &self.settings_page {
            page.update(cx, |page, cx| page.show_agents(window, cx));
        }
    }

    /// Welcome's Install an Agent…: the registry's list, as there's none to show yet.
    pub(super) fn open_agent_registry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(&OpenSettings, window, cx);
        if let Some((page, _)) = &self.settings_page {
            page.update(cx, |page, cx| page.show_agent_registry(window, cx));
        }
    }

    /// The agent's Account tab, from the notice of a thread without an account and from Usage.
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

    /// Usage's Install an Agent…, with no agent on the machines it shows.
    pub(super) fn open_machine_registry(
        &mut self,
        machine: MachineId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(&OpenSettings, window, cx);
        if let Some((page, _)) = &self.settings_page {
            page.update(cx, |page, cx| {
                page.show_machine_registry(machine, window, cx)
            });
        }
    }

    /// Usage's Add Account…, with no account on the machines it shows that has limits.
    pub(super) fn open_add_account(
        &mut self,
        machine: MachineId,
        agent_id: Option<&AgentId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(&OpenSettings, window, cx);
        if let Some((page, _)) = &self.settings_page {
            page.update(cx, |page, cx| match agent_id {
                Some(agent_id) => page.show_add_account(machine, agent_id, window, cx),
                None => page.show_machine_agents(machine, window, cx),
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

    /// Settings › Threads, from Custom…'s Edit Snooze Options.
    pub(super) fn open_snooze_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(&OpenSettings, window, cx);
        if let Some((page, _)) = &self.settings_page {
            page.update(cx, |page, cx| page.show_snooze_options(window, cx));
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

    /// Cmd-Shift-O with focus outside the thread view: the open thread's folder in its editor.
    pub(super) fn open_in_editor(
        &mut self,
        action: &OpenInEditor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.has_sheet() {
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

    /// ⌘⇧E: the open thread's Files, in its panel. What covers the thread goes.
    pub(super) fn browse_files(
        &mut self,
        _: &BrowseFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.has_sheet() {
            return;
        }
        if let Some(view) = self.active_thread.and_then(|key| self.agent_view(key)) {
            self.show_own_thread(cx);
            view.update(cx, |view, cx| view.browse_files(window, cx));
            // The files have the focus already.
            self.refocus_after_panel_close = false;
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
        cx.notify();
    }

    /// Closes the sidebar where it's open over the thread, which gets the keys. Returns whether
    /// it was, with nothing over it that Escape would close first.
    fn close_sidebar_drawer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.tablet_drawer_open
            || self.has_sheet()
            || self.shown_modal(cx).is_some()
            || self.switcher_handle.is_deployed()
            || self.artifacts_handle.is_deployed()
        {
            return false;
        }
        self.tablet_drawer_open = false;
        self.focus_main(window, cx);
        cx.notify();
        true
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
                        SettingsPageEvent::ImportDialog(dialog) => this.open_settings_overlay(
                            OverlayKind::ImportSkills,
                            dialog.clone(),
                            window,
                            cx,
                        ),
                        SettingsPageEvent::GitHubDialog(dialog) => {
                            this.open_github_skills(dialog.clone(), window, cx)
                        }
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
                            this.open_user_account_modal(*mode, window, cx);
                        }
                        SettingsPageEvent::ConnectApp => {
                            this.connect_app(&crate::ConnectApp, window, cx)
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
        // Zed's settings open on their search, but on a phone it would bring the keyboard up
        // over the pages.
        let focus = if self.is_phone && crate::responsive::is_touch_device() {
            page.focus_handle(cx)
        } else {
            page.read(cx).search_focus_handle(cx)
        };
        window.focus(&focus, cx);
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
        if self.drop_settings(cx) {
            self.give_back_sheet_focus(window, cx);
        }
    }

    /// Lets go of Settings and the dialogs that are part of it. Returns whether it was open.
    pub(super) fn drop_settings(&mut self, cx: &mut Context<Self>) -> bool {
        if self.settings_page.take().is_none() {
            return false;
        }
        self.account_dialog = None;
        self.drop_mcp_sign_in(cx);
        self.overlay
            .take_if(|overlay| overlay.kind.belongs_to_settings());
        true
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
        // Gone since it was offered, as in an old notification: what's shown stays.
        if self.thread(thread_id, cx).is_none()
            && !self.open_threads.contains_key(&thread_id)
            && !self.panel_views.contains_key(&thread_id)
        {
            return;
        }
        self.drop_settings(cx);
        self.usage_sheet = None;
        self.sheet_previous_focus = None;
        self.close_phone_sheet(cx);
        self.mobile_showing_thread = true;
        self.phone_file = None;
        self.tablet_drawer_open = false;
        self.clear_full_place();
        if self.active_thread == Some(thread_id) {
            // Asked for itself, it comes out from under its own tabs.
            self.show_own_thread(cx);
        }
        if !self.view_in_main(thread_id, window, cx) {
            return;
        }
        // Leaving a thread keeps its view hidden, saving what's typed, so going back is
        // instant; the oldest kept views close. Either way the server no longer counts the
        // thread as open: it runs its agent without a view, sends its queued messages, and
        // stops it once no window has had the thread open for a while. A draft, a new thread
        // before its first message, is removed then, unless something is typed. A thread
        // dictating keeps its view however many were left since: its view is the session's
        // target, and returning to it must return to the same composer.
        self.make_active(thread_id, cx);
        self.focus_main(window, cx);
        self.mark_shown_threads_viewed(window, cx);
        self.sync_panel(cx);
    }

    /// Has the thread, which has a view in the main area, be the open one.
    fn make_active(&mut self, thread_id: ThreadKey, cx: &mut Context<Self>) {
        self.active_thread = Some(thread_id);
        self.keep_recent_threads(thread_id, cx);
        self.active_project = self.project_of(thread_id, cx);
        self.pending_draft = None;
        self.starting_draft = None;
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.set_active_thread(Some(thread_id), cx)
        });
        self.fill_panel(thread_id, cx);
    }

    /// Puts `new`, the draft `old` made again, where that is, with `draft` in its composer: in
    /// the main area, in its tab of the panel, or kept hidden where the user went elsewhere
    /// meanwhile, who isn't brought back. Gives whether its machine has the text in the end;
    /// `None` where `new` has no view: `old` stays then.
    fn replace_draft(
        &mut self,
        old: ThreadKey,
        new: ThreadKey,
        draft: ComposerDraft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Task<bool>> {
        if !self.view_in_main(new, window, cx) {
            return None;
        }
        // First, so the text is in the view, and on its way, before anything can close it.
        let saved = match self.agent_view(new) {
            Some(view) => view.update(cx, |view, cx| view.take_over_draft(draft, cx)),
            None => Task::ready(true),
        };
        let (old_tab, new_tab) = (PanelTab::thread(old), PanelTab::thread(new));
        let had_keys = self.panel_focus.contains_focused(window, cx)
            && self
                .panel_tabs(cx)
                .is_some_and(|(_, tabs)| tabs.selected_tab(tabs.focused()) == Some(&old_tab));
        PanelLayouts::replace_tab(&old_tab, &new_tab, cx);
        if let Some(open_thread) = self.panel_views.remove(&old) {
            self.open_threads.insert(old, open_thread);
            self.view_in_tab(new, window, cx);
            if had_keys {
                self.focus_panel_tab = Some(new_tab);
            }
            self.note_just_left(old);
            self.trim_kept_threads(cx);
        } else if self.active_thread != Some(old) {
            self.note_just_left(new);
            self.trim_kept_threads(cx);
        } else if self.has_sheet() || self.is_phone && !self.mobile_showing_thread {
            // Settings opened over the draft stays, with the keys, as a phone's list does.
            self.make_active(new, cx);
        } else {
            self.open_thread(new, window, cx);
        }
        self.sync_panel(cx);
        Some(saved)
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

    /// Whether the thread is on screen, by itself or as a tab, rather than under a sheet or what
    /// has its place.
    pub(super) fn shows_thread(&self, thread_id: ThreadKey, cx: &App) -> bool {
        !self.has_sheet() && self.shown_threads(cx).contains(&thread_id)
    }

    /// The open thread, unless something covers it, and those whose tabs show.
    pub(super) fn shown_threads(&self, cx: &App) -> Vec<ThreadKey> {
        let tabs = self.side_panel(cx).map(|(_, tabs)| tabs);
        let tabs = tabs.iter().flat_map(|tabs| tabs.shown_tabs());
        self.active_thread
            .filter(|_| !self.is_thread_covered(cx))
            .into_iter()
            .chain(tabs.filter_map(PanelTab::thread_key))
            .collect()
    }

    /// Whether the user can see the thread right now, as Zed's `agent_status_visible` decides.
    pub(super) fn is_thread_visible(
        &self,
        thread_id: ThreadKey,
        window: &Window,
        cx: &App,
    ) -> bool {
        window.is_window_active() && self.shows_thread(thread_id, cx)
    }

    pub(super) fn mark_shown_threads_viewed(&self, window: &Window, cx: &mut Context<Self>) {
        if !window.is_window_active() || self.has_sheet() {
            return;
        }
        for thread_id in self.shown_threads(cx) {
            if let Some(store) = self.machines.read(cx).projects(thread_id.machine, cx) {
                store.update(cx, |store, cx| store.mark_viewed(thread_id.thread, cx));
            }
            cx.dismiss_system_notification(&notification_tag(thread_id))
                .detach();
        }
    }

    /// A view of the thread, which has one alone (`kept_threads.rs`).
    pub(super) fn start_thread(
        &mut self,
        key: ThreadKey,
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
            let subscription =
                cx.subscribe_in(
                    &view,
                    window,
                    move |this, _, event, window, cx| match event {
                        TerminalThreadEvent::NewThreadInProject(project) => this.start_draft(
                            ProjectKey {
                                machine: key.machine,
                                project: *project,
                            },
                            window,
                            cx,
                        ),
                        TerminalThreadEvent::Renaming if this.active_thread == Some(key) => {
                            this.show_own_thread(cx)
                        }
                        TerminalThreadEvent::Renaming => {}
                        TerminalThreadEvent::OpenAllChanges => {
                            this.open_changes_at(key, DiffScope::All, window, cx)
                        }
                    },
                );
            return Some(OpenThread {
                view: ThreadView::Terminal(view),
                _subscriptions: vec![subscription],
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
            view
        });
        let view_subscription = cx.subscribe_in(
            &view,
            window,
            move |this, view, event, window, cx| match event {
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
                AgentViewEvent::CustomSnooze(thread) => {
                    this.open_custom_snooze(vec![*thread], window, cx)
                }
                AgentViewEvent::OpenInPanel(other) => {
                    this.open_in_panel(PanelTab::thread(*other), window, cx)
                }
                AgentViewEvent::OpenFile { path, line } => {
                    this.open_file_in_panel(key.machine, path, *line, window, cx)
                }
                AgentViewEvent::BackToThread => {
                    this.leave_full_place(cx);
                    // The click took the focus from what had the thread's place.
                    this.focus_main(window, cx);
                }
                AgentViewEvent::Renaming if this.active_thread == Some(key) => {
                    this.show_own_thread(cx)
                }
                AgentViewEvent::Renaming => {}
                AgentViewEvent::OpenTerminal(number) => this.open_terminal(key, *number, cx),
                AgentViewEvent::TerminalClosed(number) => this.terminal_closed(key, *number, cx),
                AgentViewEvent::OpenChangesAgainstBase => {
                    this.open_changes_at(key, DiffScope::AgainstBase, window, cx)
                }
                AgentViewEvent::Confirm(request) => {
                    this.open_confirm_dialog(request.clone(), window, cx)
                }
                AgentViewEvent::OpenMcpSignIn(dialog) => {
                    this.open_mcp_sign_in(dialog.clone(), window, cx)
                }
                AgentViewEvent::OpenLogin(dialog) => {
                    this.open_login_dialog(key, dialog.clone(), window, cx)
                }
                AgentViewEvent::OpenAddSecret(dialog) => {
                    this.open_add_secret(dialog.clone(), window, cx)
                }
                AgentViewEvent::NewThreadInProject(project) => this.start_draft(
                    ProjectKey {
                        machine: key.machine,
                        project: *project,
                    },
                    window,
                    cx,
                ),
                AgentViewEvent::OpenAgentModels { agent_id } => {
                    this.open_agent_models(key.machine, agent_id, window, cx)
                }
                AgentViewEvent::AddAccount { agent_id } => {
                    this.open_agent_accounts(key.machine, agent_id, window, cx);
                    if let Some((page, _)) = &this.settings_page {
                        page.update(cx, |page, cx| page.add_account(window, cx));
                    }
                }
                AgentViewEvent::OpenSettingsPlace(place) => {
                    this.open_settings_place(key.machine, place, window, cx)
                }
                AgentViewEvent::Replaced { thread, draft } => {
                    let saved = this.replace_draft(key, *thread, draft.clone(), window, cx);
                    view.update(cx, |view, cx| match saved {
                        Some(saved) => view.delete_once_saved(saved, thread.machine, cx),
                        None => view.keep_unreplaced(cx),
                    });
                }
            },
        );
        Some(OpenThread {
            view: ThreadView::Agent(view),
            _subscriptions: vec![view_subscription],
        })
    }

    /// Shows the place and focuses it.
    pub(super) fn go_to(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        match place {
            Place::Thread(thread) => self.open_thread(thread, window, cx),
            Place::Message {
                thread,
                entry,
                query,
            } => {
                // Where the thread opens: a task delegated to another machine opens there.
                let thread = self.machines.read(cx).working_thread(thread, cx);
                self.open_thread(thread, window, cx);
                self.show_own_thread(cx);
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
            }
        }
    }

    /// Focus goes back to what the main area shows, unless a dialog over it has the keys: it
    /// gives them back as it closes.
    pub(crate) fn focus_main(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown_modal(cx).is_some() {
            return;
        }
        if let Some((page, _)) = &self.settings_page {
            window.focus(&page.focus_handle(cx), cx);
            return;
        }
        if let Some(focus) = self.usage_sheet_focus(cx) {
            window.focus(&focus, cx);
            return;
        }
        match self
            .active_thread
            .and_then(|thread_id| self.open_threads.get(&thread_id))
        {
            Some(open_thread) => {
                if let ThreadView::Agent(view) = &open_thread.view {
                    // Known only once it's drawn otherwise, and it decides what has the focus.
                    let is_phone = crate::responsive::has_phone_chrome(window);
                    view.update(cx, |view, _| view.set_in_mobile_shell(is_phone));
                }
                window.focus(&open_thread.view.focus_handle(cx), cx);
                // What covers it takes the focus once it's drawn.
                if let Some(tab) = self.tab_over_thread(cx) {
                    self.focus_tab(&tab, window, cx);
                    self.focus_panel_tab = Some(tab);
                }
            }
            None => window.focus(&self.focus_handle, cx),
        }
    }

    /// What had the focus is no longer drawn: a menu's item, or a field that closed. Something
    /// just focused may only be drawn next, as a tab's view is, so it gets that frame first.
    pub(super) fn focus_lost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.checks_focus = true;
        // It's heard as a frame ends, too late to ask for the next one there.
        cx.defer_in(window, |_, _, cx| cx.notify());
    }

    /// As the frame after it's drawn.
    pub(super) fn check_lost_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.checks_focus) {
            cx.defer_in(window, |this, window, cx| {
                let is_kept = window.focused(cx).is_some_and(|focus| {
                    focus.is_rendered(window) || this.awaits_focus(&focus, cx)
                });
                if !is_kept {
                    this.take_back_focus(window, cx);
                }
            });
        }
    }

    /// Whether it's the message box of a thread on screen, which draws it once it has loaded.
    fn awaits_focus(&self, focus: &FocusHandle, cx: &App) -> bool {
        self.shown_threads(cx).iter().any(|key| {
            self.open_threads
                .get(key)
                .or_else(|| self.panel_views.get(key))
                .is_some_and(|open_thread| open_thread.view.focus_handle(cx) == *focus)
        })
    }

    /// No key would reach anything: the focus goes to the dialog that's open, or to the main
    /// area.
    fn take_back_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(shown) = self.shown_modal(cx) {
            window.focus(&shown.focus_handle, cx);
        } else if crate::responsive::has_phone_chrome(window) && !self.has_sheet() {
            // The message box would open the on-screen keyboard.
            window.focus(&self.focus_handle, cx);
        } else {
            self.focus_main(window, cx);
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

    /// Holding ⌘ shows the cards' keys, unless a sheet or a dialog covers them or a terminal
    /// has the keys: holding a modifier is routine there (t3code's
    /// `shouldShowThreadJumpHintsForModifiers`).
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
        let can_show = !self.has_sheet() && self.shown_modal(cx).is_none() && !in_terminal;
        // In the message box the first numbers pick the user's favorite models.
        let taken = if can_show {
            self.focused_composer_favorites(window, cx)
        } else {
            0
        };
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.modifiers_changed(event.modifiers, can_show, taken, cx)
        });
    }

    /// Puts back what's held: a thread slides to where it was in the list, or its label fades
    /// out of it, and tabs are where they were at once.
    fn cancel_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.cancel_drag(cx));
        self.panel_tab_drag = None;
        cx.stop_active_drag(window);
        cx.notify();
    }

    /// Escape first cancels a drag, as Zed's workspace does, then clears the cards' selection,
    /// wherever the keys are, so it doesn't also stop a turn or close a panel, and then closes
    /// the sidebar open over the thread. A menu open over them closes first, and the sidebar's
    /// own fields have their Escape first.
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
            let context_stack = window.context_stack();
            let is_in = |name: &str| context_stack.iter().any(|context| context.contains(name));
            if is_in("menu") {
                return;
            }
            let in_sidebar_field = is_in(SEARCH_KEY_CONTEXT) || is_in(RENAME_KEY_CONTEXT);
            let cleared = shell
                .update(cx, |shell, cx| {
                    shell
                        .sidebar
                        .update(cx, |sidebar, cx| sidebar.clear_card_selection(cx))
                        || !in_sidebar_field && shell.close_sidebar_drawer(window, cx)
                })
                .unwrap_or(false);
            if cleared {
                cx.stop_propagation();
            }
        })
    }
}
