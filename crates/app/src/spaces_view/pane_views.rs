//! What a pane shows: the view of its thread, terminal, file or changes, made when the pane is
//! first shown and hidden while another pane has its place or its tab isn't on screen, and
//! what the pane is called, with its icon and state.

use std::path::PathBuf;

use agentz_protocol::agents::AgentId;
use agentz_protocol::diff::DiffScope;
use agentz_protocol::spaces::{Pane, PaneContent, Space, SpaceFolder};
use agentz_protocol::terminal::TerminalKey;
use collections::HashSet;
use gpui::{App, Context, Entity, FocusHandle, Focusable as _, Subscription, Window};
use ui::prelude::*;

use super::items::PaneItem;
use super::open::AfterOpen;
use super::{PaneKey, SpacesView, SpacesViewEvent};
use crate::agent_icons::agent_logo_or;
use crate::agent_view::{AgentView, AgentViewEvent};
use crate::controls::AgentIcon;
use crate::diff_panel::{DiffPanel, DiffPanelEvent};
use crate::file_viewer::{self, FileViewer, FileViewerEvent};
use crate::machines::{MachineId, ProjectKey, ThreadKey};
use crate::project_store::ThreadStatus;
use crate::sidebar::thread_agent_icon;
use crate::subthread_state::SubthreadState;
use crate::terminal_element::TerminalMode;
use crate::terminal_entity::Terminal;
use crate::terminal_view::TerminalView;
use crate::thread_entity::AgentThread;
use crate::thread_terminals::thread_terminal;

#[derive(Clone)]
pub(super) enum PaneView {
    Terminal(Entity<TerminalView>),
    Agent(Entity<AgentView>),
    File(Entity<FileViewer>),
    Changes(Entity<DiffPanel>),
    /// Drawn by the workspace itself (`empty_pane.rs`).
    Empty(FocusHandle),
}

impl PaneView {
    pub(super) fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Terminal(view) => view.focus_handle(cx),
            Self::Agent(view) => view.focus_handle(cx),
            Self::File(view) => view.focus_handle(cx),
            Self::Changes(view) => view.focus_handle(cx),
            Self::Empty(focus_handle) => focus_handle.clone(),
        }
    }
}

/// The view showing a pane's content, made when the pane is first shown.
pub(super) struct OpenPane {
    pub(super) content: PaneContent,
    pub(super) item: PaneItem,
    pub(super) view: PaneView,
    _subscriptions: Vec<Subscription>,
}

/// A pane's icon, title, and a detail: where a terminal or a file is, or a thread's agent.
pub(super) struct PaneTitle {
    pub(super) icon: AgentIcon,
    /// How a subthread stands, whose mark takes the icon's place and says its state.
    pub(super) subthread: Option<SubthreadState>,
    pub(super) title: SharedString,
    pub(super) detail: Option<SharedString>,
}

impl SpacesView {
    /// Tells the views on screen from those that aren't, in other tabs and workspaces, under
    /// another tab of their pane, or all of them while the mode isn't Workspace: a hidden
    /// terminal stops streaming frames, and a hidden file or diff isn't read again.
    pub(super) fn sync_hidden_panes(&mut self, cx: &mut Context<Self>) {
        let shown: HashSet<PaneKey> = if self.is_visible {
            self.drawn_panes(cx).into_iter().collect()
        } else {
            HashSet::default()
        };
        for (key, open) in &self.panes {
            let is_shown = shown.contains(key);
            match &open.view {
                PaneView::Terminal(view) => {
                    view.update(cx, |view, cx| view.set_hidden(!is_shown, cx))
                }
                PaneView::File(view) => view.update(cx, |view, cx| view.set_shown(is_shown, cx)),
                PaneView::Changes(view) => {
                    view.update(cx, |view, cx| view.set_hidden(!is_shown, cx))
                }
                PaneView::Agent(_) | PaneView::Empty(_) => {}
            }
        }
    }

    /// The view for a pane's content, made the first time it's needed. `None` for a thread or
    /// a machine that isn't there.
    pub(super) fn ensure_view(
        &mut self,
        key: PaneKey,
        content: &PaneContent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<PaneView> {
        if let Some(open) = self.panes.get(&key)
            && open.content == *content
        {
            return Some(open.view.clone());
        }
        let machines = self.machines.read(cx);
        let item = machines.pane_item(key.machine, content, cx)?;
        let client = machines.client(item.machine().unwrap_or(key.machine), cx)?;
        let (view, subscriptions) = match &item {
            // The view draws the terminal's frames; this view draws nothing of it, so it
            // doesn't observe it, or every frame of any pane's terminal, in a tab not shown
            // too, would redraw the window.
            PaneItem::Terminal => {
                let terminal = Terminal::shared(&client, TerminalKey::Pane(key.pane), cx);
                let view = cx.new(|cx| TerminalView::new(terminal, TerminalMode::Scrollable, cx));
                (PaneView::Terminal(view), Vec::new())
            }
            PaneItem::ThreadTerminal(terminal) => {
                let thread = terminal.thread.thread;
                client.read(cx).projects().read(cx).thread(thread)?;
                let key = TerminalKey::drawer(thread, terminal.number);
                let terminal = Terminal::shared(&client, key, cx);
                let view = cx.new(|cx| TerminalView::new(terminal, TerminalMode::Scrollable, cx));
                (PaneView::Terminal(view), Vec::new())
            }
            PaneItem::Thread(thread) => {
                let thread = *thread;
                let record = client.read(cx).projects().read(cx).thread(thread.thread)?;
                if record.terminal.is_some() {
                    let terminal =
                        Terminal::shared(&client, TerminalKey::Thread(thread.thread), cx);
                    let view =
                        cx.new(|cx| TerminalView::new(terminal, TerminalMode::Scrollable, cx));
                    (PaneView::Terminal(view), Vec::new())
                } else {
                    let title: SharedString = record.title.clone().into();
                    let agent_id = record.agent_id.clone().map(AgentId::new);
                    let is_archived = record.archived_at.is_some();
                    let agent_thread = AgentThread::shared(&client, thread.thread, cx);
                    let composer_draft = self.replaced_composer_drafts.remove(&thread);
                    let view = cx.new(|cx| {
                        let mut view =
                            AgentView::new(thread.thread, agent_thread, title, agent_id, cx);
                        view.set_archived(is_archived, cx);
                        view.show_in_pane(cx);
                        if let Some(draft) = composer_draft {
                            view.set_composer_draft(draft, cx);
                        }
                        view
                    });
                    let events =
                        cx.subscribe_in(&view, window, move |this, _, event, window, cx| {
                            this.pane_thread_event(key, thread, event, window, cx)
                        });
                    (PaneView::Agent(view), vec![events])
                }
            }
            PaneItem::File {
                machine,
                thread,
                path,
            } => {
                let (machine, thread, path) = (*machine, *thread, path.clone());
                let host = thread.map(|thread| ThreadKey { machine, thread });
                // The thread's pictures are there to go through beside it.
                let host_view = self
                    .agent_views()
                    .find(|(_, open, _)| Some(*open) == host)
                    .map(|(_, _, view)| view.downgrade());
                let view = cx.new(|cx| FileViewer::new(client, thread, path, host_view, cx));
                let events = cx.subscribe_in(
                    &view,
                    window,
                    move |this, _, event: &FileViewerEvent, window, cx| match event {
                        FileViewerEvent::AddToPrompt { path, lines, text } => {
                            if let Some(host) = host.or_else(|| this.thread_beside(key, cx)) {
                                this.open_item_then(
                                    PaneItem::Thread(host),
                                    AfterOpen::Mention {
                                        path: path.clone(),
                                        lines: lines.clone(),
                                        text: text.clone(),
                                    },
                                    window,
                                    cx,
                                );
                            }
                        }
                        FileViewerEvent::ShownChanged => cx.notify(),
                    },
                );
                (PaneView::File(view), vec![events])
            }
            PaneItem::Changes(thread) => {
                let thread = *thread;
                client.read(cx).projects().read(cx).thread(thread.thread)?;
                let view = cx.new(|cx| DiffPanel::new(client, thread.thread, cx));
                let events = cx.subscribe_in(
                    &view,
                    window,
                    move |this, _, event: &DiffPanelEvent, window, cx| match event {
                        DiffPanelEvent::OpenFile { path, line } => this.open_file(
                            thread.machine,
                            Some(thread.thread),
                            path,
                            *line,
                            window,
                            cx,
                        ),
                    },
                );
                (PaneView::Changes(view), vec![events])
            }
            PaneItem::Empty => (PaneView::Empty(cx.focus_handle()), Vec::new()),
        };
        self.panes.insert(
            key,
            OpenPane {
                content: content.clone(),
                item,
                view: view.clone(),
                _subscriptions: subscriptions,
            },
        );
        Some(view)
    }

    /// What a thread in a pane asks for. What it opens goes to a pane too.
    fn pane_thread_event(
        &mut self,
        pane: PaneKey,
        thread: ThreadKey,
        event: &AgentViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let machine = thread.machine;
        match event {
            AgentViewEvent::Unarchive => {
                if let Some(store) = self.machines.read(cx).projects(machine, cx) {
                    store.update(cx, |store, cx| store.unarchive_thread(thread.thread, cx));
                }
            }
            AgentViewEvent::OpenThread(other) => {
                let other = ThreadKey {
                    machine,
                    thread: *other,
                };
                self.open_item(PaneItem::Thread(other), window, cx)
            }
            AgentViewEvent::OpenThreadOn(other) | AgentViewEvent::OpenInPanel(other) => {
                self.open_item(PaneItem::Thread(*other), window, cx)
            }
            AgentViewEvent::OpenFile { path, line } => {
                self.open_file(machine, Some(thread.thread), path, *line, window, cx)
            }
            AgentViewEvent::OpenChangesAgainstBase => self.open_item_then(
                PaneItem::Changes(thread),
                AfterOpen::Scope(DiffScope::AgainstBase),
                window,
                cx,
            ),
            AgentViewEvent::OpenChanges => self.open_item_then(
                PaneItem::Changes(thread),
                AfterOpen::Scope(DiffScope::All),
                window,
                cx,
            ),
            AgentViewEvent::Confirm(request) => cx.emit(SpacesViewEvent::Confirm(request.clone())),
            AgentViewEvent::OpenMcpSignIn(dialog) => {
                cx.emit(SpacesViewEvent::OpenMcpSignIn(dialog.clone()))
            }
            AgentViewEvent::OpenAddSecret(dialog) => {
                cx.emit(SpacesViewEvent::OpenAddSecret(dialog.clone()))
            }
            AgentViewEvent::NewThreadInProject(project) => cx.emit(SpacesViewEvent::NewThread {
                project: ProjectKey {
                    machine,
                    project: *project,
                },
                folder: None,
            }),
            AgentViewEvent::Replaced {
                thread: other,
                draft,
            } => {
                self.replaced_composer_drafts.insert(*other, draft.clone());
                self.show_item_in_pane(pane, &PaneItem::Thread(*other), window, cx);
            }
            AgentViewEvent::OpenAgentModels { agent_id } => {
                cx.emit(SpacesViewEvent::OpenAgentModels {
                    machine,
                    agent_id: agent_id.clone(),
                })
            }
            AgentViewEvent::OpenSettingsPlace(place) => {
                cx.emit(SpacesViewEvent::OpenSettingsPlace {
                    machine,
                    place: place.clone(),
                })
            }
            AgentViewEvent::OpenTerminal(number) => {
                self.open_thread_terminal(thread, *number, window, cx)
            }
            // Of the tabbed panel and of Full Screen: a pane has neither, nor a drawer.
            AgentViewEvent::ShowTerminalTab
            | AgentViewEvent::ToggleTerminalTab
            | AgentViewEvent::TogglePanel
            | AgentViewEvent::TerminalTabFullScreen
            | AgentViewEvent::TerminalTabClosed
            | AgentViewEvent::BackToThread => {}
        }
    }

    /// A thread in the same tab as `pane`: its first.
    fn thread_beside(&self, pane: PaneKey, cx: &App) -> Option<ThreadKey> {
        let (space, tab, _) = self.find_pane(pane, cx)?;
        let tab = space.tabs.iter().find(|candidate| candidate.id == tab)?;
        let machines = self.machines.read(cx);
        tab.panes.iter().find_map(|pane_state| {
            match machines.pane_item(pane.machine, &pane_state.content, cx)? {
                PaneItem::Thread(thread) => Some(thread),
                _ => None,
            }
        })
    }

    /// What a pane holds, wherever this window has it.
    pub(super) fn item_of(&self, machine: MachineId, pane: &Pane, cx: &App) -> Option<PaneItem> {
        self.machines.read(cx).pane_item(machine, &pane.content, cx)
    }

    /// The agent view of a thread's pane, once it's been shown.
    pub(super) fn agent_view_in(&self, pane: PaneKey) -> Option<&Entity<AgentView>> {
        match &self.panes.get(&pane)?.view {
            PaneView::Agent(view) => Some(view),
            _ => None,
        }
    }

    /// The threads shown in panes so far, each with its view.
    pub(crate) fn agent_views(
        &self,
    ) -> impl Iterator<Item = (PaneKey, ThreadKey, &Entity<AgentView>)> {
        self.panes
            .iter()
            .filter_map(|(key, open)| match (&open.item, &open.view) {
                (PaneItem::Thread(thread), PaneView::Agent(view)) => Some((*key, *thread, view)),
                _ => None,
            })
    }

    /// A pane's state: its thread's, or its terminal agent's.
    pub(super) fn pane_status(
        &self,
        machine: MachineId,
        pane: &Pane,
        cx: &App,
    ) -> Option<ThreadStatus> {
        let machines = self.machines.read(cx);
        match machines.pane_item(machine, &pane.content, cx)? {
            PaneItem::Thread(thread) => machines
                .projects(thread.machine, cx)?
                .read(cx)
                .thread_status(thread.thread),
            PaneItem::Terminal => machines
                .client(machine, cx)?
                .read(cx)
                .pane_agent_status(pane),
            PaneItem::File { .. }
            | PaneItem::Changes(_)
            | PaneItem::ThreadTerminal(_)
            | PaneItem::Empty => None,
        }
    }

    /// A pane's icon in `color` (a thread's maybe on its account's), title and detail.
    pub(super) fn pane_title(
        &self,
        key: PaneKey,
        pane: &Pane,
        color: Color,
        cx: &App,
    ) -> PaneTitle {
        let plain = |icon: IconName, title: &'static str| PaneTitle {
            icon: Icon::new(icon).color(color).into(),
            subthread: None,
            title: title.into(),
            detail: None,
        };
        let machines = self.machines.read(cx);
        let thread_title = |thread: ThreadKey| {
            let store = machines.projects(thread.machine, cx)?;
            Some(SharedString::from(
                store.read(cx).thread(thread.thread)?.title.clone(),
            ))
        };
        match &pane.content {
            PaneContent::Terminal(terminal) => {
                // What runs there: its agent, the command it was opened with, or what's in
                // front of the shell.
                let title = pane
                    .agent
                    .as_ref()
                    .map(|agent| agent.name.clone())
                    .or_else(|| terminal.command.clone())
                    .or_else(|| pane.program.clone())
                    .unwrap_or_else(|| "Shell".to_string());
                let folder = pane.folder.as_ref().and_then(|folder| {
                    let (space, _, _) = self.find_pane(key, cx)?;
                    Some(pane_folder_label(&space, folder).into())
                });
                return PaneTitle {
                    icon: pane_agent_icon(pane, color, cx).into(),
                    subthread: None,
                    title: title.into(),
                    detail: folder,
                };
            }
            PaneContent::Unknown(_) => return plain(IconName::Screen, "Unknown"),
            PaneContent::Empty => {
                let is_tab = self
                    .find_pane(key, cx)
                    .and_then(|(space, tab, _)| {
                        let tab = space.tabs.iter().find(|candidate| candidate.id == tab)?;
                        Some(tab.panes.len() == 1 || tab.sharing(pane.place()).count() > 1)
                    })
                    .unwrap_or_default();
                return plain(IconName::Plus, if is_tab { "New Tab" } else { "New Pane" });
            }
            PaneContent::Thread(_)
            | PaneContent::RemoteThread(_)
            | PaneContent::File(_)
            | PaneContent::Changes(_)
            | PaneContent::DrawerTerminal(_) => {}
        }
        match machines.pane_item(key.machine, &pane.content, cx) {
            Some(PaneItem::Thread(thread)) => {
                let record = machines
                    .projects(thread.machine, cx)
                    .and_then(|store| store.read(cx).thread(thread.thread).cloned());
                match record {
                    // Like the thread's toolbar in the other modes: its title, then its agent,
                    // or what a chat is beside.
                    Some(record) => PaneTitle {
                        icon: if record.is_subchat() {
                            Icon::new(IconName::Chat).color(color).into()
                        } else {
                            thread_agent_icon(thread.machine, &record, color, cx)
                        },
                        subthread: SubthreadState::at_work(machines, thread, cx)
                            .map(|(state, _)| state),
                        detail: match &record.subchat {
                            Some(subchat) => thread_title(ThreadKey {
                                machine: thread.machine,
                                thread: subchat.parent,
                            }),
                            None => self
                                .agent_view_in(key)
                                .map(|view| view.read(cx).agent_name(cx)),
                        },
                        title: record.title.into(),
                    },
                    None => plain(IconName::Chat, "Thread"),
                }
            }
            Some(PaneItem::File {
                machine,
                thread,
                path,
            }) => {
                let title = |icon: Icon, title, detail| PaneTitle {
                    icon: icon.color(color).into(),
                    subthread: None,
                    title,
                    detail,
                };
                match self.panes.get(&key).map(|open| &open.view) {
                    // A picture's viewer may show another of the thread's.
                    Some(PaneView::File(viewer)) => {
                        let viewer = viewer.read(cx);
                        title(
                            viewer.shown_icon(cx),
                            viewer.shown_name(),
                            viewer.shown_folder(cx),
                        )
                    }
                    _ => title(
                        file_viewer::file_icon(&path, cx),
                        file_viewer::file_name(&path),
                        machines.projects(machine, cx).and_then(|store| {
                            file_viewer::shown_folder(&path, thread, store.read(cx))
                        }),
                    ),
                }
            }
            Some(PaneItem::Changes(thread)) => PaneTitle {
                detail: thread_title(thread),
                ..plain(IconName::Diff, "Changes")
            },
            Some(PaneItem::ThreadTerminal(terminal)) => {
                let name = machines.projects(terminal.thread.machine, cx).map(|store| {
                    thread_terminal(store.read(cx), terminal.thread.thread, terminal.number).name()
                });
                PaneTitle {
                    detail: thread_title(terminal.thread),
                    title: name.unwrap_or_else(|| "Shell".into()),
                    ..plain(IconName::Terminal, "Shell")
                }
            }
            Some(PaneItem::Terminal | PaneItem::Empty) => plain(IconName::Screen, "Pane"),
            // On a machine this window doesn't have.
            None => match &pane.content {
                PaneContent::File(file) => {
                    plain(IconName::File, "File").named(file_viewer::file_name(&file.path))
                }
                PaneContent::Changes(_) => plain(IconName::Diff, "Changes"),
                PaneContent::DrawerTerminal(_) => plain(IconName::Terminal, "Shell"),
                _ => plain(IconName::Chat, "Thread"),
            },
        }
    }

    /// Where the pane is: its shell's current folder, or its thread's, or else the workspace's.
    pub(super) fn pane_folder(&self, pane: PaneKey, cx: &App) -> Option<PathBuf> {
        let (space, _, pane_state) = self.find_pane(pane, cx)?;
        let machines = self.machines.read(cx);
        let content_folder = || match &pane_state.content {
            PaneContent::Terminal(terminal) => {
                Some(terminal.folder.clone()).filter(|folder| !folder.as_os_str().is_empty())
            }
            // Another machine's folder says nothing of where to work on this one.
            content => {
                let thread = machines.pane_item(pane.machine, content, cx)?.thread()?;
                if thread.machine != pane.machine {
                    return None;
                }
                machines
                    .projects(pane.machine, cx)?
                    .read(cx)
                    .thread_folder(thread.thread)
            }
        };
        Some(
            pane_state
                .folder
                .as_ref()
                .map(|folder| folder.path.clone())
                .or_else(content_folder)
                .unwrap_or_else(|| space.current_folder().to_path_buf()),
        )
    }
}

impl PaneTitle {
    fn named(self, title: SharedString) -> Self {
        Self { title, ..self }
    }
}

/// A terminal pane's icon: its agent CLI's logo ([`agent_logo_or`]) in its own color or else
/// `color`, or a terminal.
fn pane_agent_icon(pane: &Pane, color: Color, cx: &App) -> Icon {
    match pane
        .agent
        .as_ref()
        .and_then(|agent| agent.registry_agent.clone())
    {
        Some(agent) => agent_logo_or(&AgentId::new(agent), IconName::Terminal, color, cx),
        None => Icon::new(IconName::Terminal).color(color),
    }
}

/// Where a pane is: within its workspace's folder as "storefront/src", elsewhere as its
/// path.
pub(super) fn pane_folder_label(space: &Space, folder: &SpaceFolder) -> String {
    let root = space.current_folder();
    let is_home = space
        .current
        .as_ref()
        .is_some_and(|current| current.display_path == "~");
    if !is_home && let (Ok(rest), Some(name)) = (folder.path.strip_prefix(root), root.file_name()) {
        let name = name.to_string_lossy();
        if rest.as_os_str().is_empty() {
            return name.into_owned();
        }
        return format!("{name}/{}", rest.display());
    }
    folder.display_path.clone()
}
