//! New threads and drafts: New Thread and New Chat, the project a draft opens in, reusing the
//! open draft, and the draft that opens once the Threads view has no thread to show (t3code's
//! index route).

use std::path::PathBuf;

use agentz_protocol::accounts::AccountChoice;
use agentz_protocol::agents::AgentId;
use agentz_protocol::workspace::WorkspaceChoice;
use anyhow::Result;
use gpui::{App, Context, DismissEvent, Task, Window};
use projects::{ProjectId, ThreadId};
use ui::prelude::*;
use util::ResultExt as _;

use super::{DraftLanding, Shell, ThreadView};
use crate::machines::{MachineId, Machines, ProjectKey, Scope, ThreadKey};
use crate::new_thread_modal::{NewThreadModal, NewThreadModalEvent};
use crate::spaces_view::{PaneItem, PaneKey};
use crate::{NewChat, NewThread, OpenFolder};

impl Shell {
    /// The project the sidebar lists a thread under.
    pub(super) fn project_of(&self, key: ThreadKey, cx: &App) -> Option<ProjectKey> {
        let thread = self.thread(key, cx)?;
        let project = self
            .machines
            .read(cx)
            .thread_project(key.machine, &thread, cx)?;
        Some(ProjectKey {
            machine: key.machine,
            project,
        })
    }

    /// The project's first thread in the sidebar, which t3code opens after deleting the open
    /// thread.
    pub(super) fn latest_thread_in(&self, project: ProjectKey, cx: &App) -> Option<ThreadKey> {
        let machines = self.machines.read(cx);
        if project.project == ProjectId::CHATS {
            return machines
                .active_threads(cx)
                .into_iter()
                .find(|(_, thread)| thread.is_chat())
                .map(|(machine, thread)| ThreadKey {
                    machine,
                    thread: thread.id,
                });
        }
        let group = machines.group_of(project.machine, project.project, cx)?;
        machines
            .active_threads(cx)
            .into_iter()
            .find_map(|(machine, thread)| {
                let project = machines.thread_project(machine, &thread, cx)?;
                group.contains(machine, project).then_some(ThreadKey {
                    machine,
                    thread: thread.id,
                })
            })
    }

    /// The project of the sidebar's first thread, as t3code lands in its most recently active
    /// project, or else the first project shown. Chats land in a chat, and only they do.
    pub(super) fn latest_project(&self, cx: &App) -> Option<ProjectKey> {
        let machines = self.machines.read(cx);
        if machines.scope(cx) == Scope::Chats {
            return Some(ProjectKey {
                machine: MachineId::Local,
                project: ProjectId::CHATS,
            });
        }
        machines
            .active_threads(cx)
            .into_iter()
            .filter(|(_, thread)| !thread.is_chat())
            .find_map(|(machine, thread)| {
                let project = machines.thread_project(machine, &thread, cx)?;
                machines
                    .is_online(machine, cx)
                    .then_some(ProjectKey { machine, project })
            })
            .or_else(|| {
                machines
                    .visible_groups(cx)
                    .iter()
                    .find_map(|group| machines.new_thread_member(group, cx))
            })
    }

    /// A draft in the shown project, as t3code's New Thread opens one; with several shown, the
    /// modal asks which first. With Chats shown, a chat.
    pub(super) fn new_thread(
        &mut self,
        _: &NewThread,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.machines.read(cx).scope(cx) == Scope::Chats {
            self.start_chat(MachineId::Local, window, cx);
            return;
        }
        let machines = self.machines.read(cx);
        if machines.project_groups(cx).is_empty() {
            window.dispatch_action(Box::new(OpenFolder), cx);
            return;
        }
        let project = match machines.visible_groups(cx).as_slice() {
            [group] => machines.new_thread_member(group, cx),
            _ => None,
        };
        match project {
            Some(project) => self.start_draft(project, None, window, cx),
            None => self.open_new_thread_modal(window, cx),
        }
    }

    /// A chat draft on this machine, as t3code's New Chat opens a thread with no project.
    pub(super) fn new_chat(&mut self, _: &NewChat, window: &mut Window, cx: &mut Context<Self>) {
        self.start_chat(MachineId::Local, window, cx);
    }

    fn start_chat(&mut self, machine: MachineId, window: &mut Window, cx: &mut Context<Self>) {
        if !Machines::chats_enabled(cx) {
            return;
        }
        let chats = ProjectKey {
            machine,
            project: ProjectId::CHATS,
        };
        self.start_draft(chats, None, window, cx);
    }

    pub(super) fn open_new_thread_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let modal = cx.new(|cx| NewThreadModal::new(window, cx));
        let subscriptions = vec![
            cx.subscribe_in(&modal, window, |this, _, _: &DismissEvent, window, cx| {
                this.dismiss_modal(window, cx);
            }),
            cx.subscribe_in(&modal, window, |this, _, event, window, cx| match event {
                NewThreadModalEvent::ProjectChosen(project) => {
                    this.dismiss_modal(window, cx);
                    this.start_draft(*project, None, window, cx);
                }
                NewThreadModalEvent::ChatChosen => {
                    this.dismiss_modal(window, cx);
                    this.start_chat(MachineId::Local, window, cx);
                }
            }),
        ];
        self.new_thread_modal = Some((modal, subscriptions));
        cx.notify();
    }

    /// Opens a draft in the project, working in `folder` (one of its workspaces, or its own
    /// folder): the one open already with nothing typed, as t3code reuses an untouched draft,
    /// or else a new one with the agent used last. Without an agent installed, Settings ›
    /// Agents opens instead.
    pub(super) fn start_draft(
        &mut self,
        project: ProjectKey,
        folder: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = self.machines.read(cx).projects(project.machine, cx) else {
            return;
        };
        let workspace = folder.filter(|folder| {
            store
                .read(cx)
                .project(project.project)
                .is_none_or(|project| project.path != *folder)
        });
        let spaces_view = self.spaces_view.read(cx);
        let in_panes = spaces_view.agent_views().map(|(_, key, view)| (key, view));
        let on_their_own =
            self.open_threads
                .iter()
                .filter_map(|(key, open_thread)| match &open_thread.view {
                    ThreadView::Agent(view) => Some((*key, view)),
                    ThreadView::Terminal(_) => None,
                });
        // An empty pane takes a draft of its own: one elsewhere would take the focus there.
        let is_pane_empty =
            self.in_workspace(cx) && spaces_view.focused_item(cx) == Some(PaneItem::Empty);
        let mut drafts = in_panes.chain(on_their_own).filter(|_| !is_pane_empty);
        let untouched = drafts.find_map(|(key, view)| {
            let thread = store.read(cx).thread(key.thread)?;
            (key.machine == project.machine
                && thread.project_id == project.project
                && thread.workspace == workspace
                && thread.terminal.is_none()
                && view.read(cx).is_untouched_draft(cx))
            .then_some(key)
        });
        drop(drafts);
        // After a browser reload `open_threads` is empty, while the previous untouched draft is
        // still on the server; reuse it instead of creating a new draft on every refresh.
        #[cfg(target_family = "wasm")]
        let untouched = untouched.or_else(|| {
            store.read(cx).threads().iter().find_map(|thread| {
                (thread.is_draft
                    && thread.unsent_text.as_deref().unwrap_or("").is_empty()
                    && thread.archived_at.is_none()
                    && thread.project_id == project.project
                    && thread.workspace == workspace
                    && thread.terminal.is_none()
                    && thread.forked_from.is_none()
                    && thread.subchat.is_none()
                    && thread.task.is_none())
                .then_some(ThreadKey {
                    machine: project.machine,
                    thread: thread.id,
                })
            })
        });
        if let Some(draft) = untouched {
            self.open_thread(draft, window, cx);
            return;
        }
        let Some(agent_id) = self.default_agent(project.machine, cx) else {
            self.open_agent_settings(window, cx);
            return;
        };
        if self._starting_draft.is_some() {
            return;
        }
        let choice = workspace.map_or(WorkspaceChoice::Checkout, WorkspaceChoice::Existing);
        let created = store.update(cx, |store, cx| {
            store.create_thread(
                project.project,
                agent_id,
                choice,
                AccountChoice::Default,
                cx,
            )
        });
        self.show_draft_when_made(project.machine, created, None, window, cx);
    }

    /// Opens the pending draft once the Threads view shows no thread and one can start: the
    /// session has arrived, there's a project, and its machine has an agent. Until then it
    /// waits, so the first project, or the first agent installed, opens it.
    pub(super) fn open_pending_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(landing) = self.pending_draft else {
            return;
        };
        if !self.shows_agents(cx) || self.active_thread.is_some() || self._starting_draft.is_some()
        {
            return;
        }
        // On the phone the Agents list is itself the landing: no blank draft opens over it
        // (each visit to `/` would start another empty thread, which the server then reaps).
        if crate::responsive::has_phone_chrome(window) {
            return;
        }
        #[cfg(target_family = "wasm")]
        if self.has_pending_browser_route() {
            return;
        }
        if !Machines::local(cx)
            .read(cx)
            .projects()
            .read(cx)
            .has_snapshot()
        {
            return;
        }
        let machines = self.machines.read(cx);
        let project = match landing {
            DraftLanding::In(project)
                if machines.is_online(project.machine, cx)
                    && if project.project == ProjectId::CHATS {
                        Machines::chats_enabled(cx)
                    } else {
                        machines
                            .projects(project.machine, cx)
                            .is_some_and(|store| store.read(cx).project(project.project).is_some())
                    } =>
            {
                Some(project)
            }
            _ => self.latest_project(cx),
        };
        let Some(project) =
            project.filter(|project| self.default_agent(project.machine, cx).is_some())
        else {
            return;
        };
        self.pending_draft = None;
        self.start_draft(project, None, window, cx);
    }

    /// Archiving the open thread here opens a draft in its project, as t3code's does. The
    /// thread stays on screen, read-only, until the draft is ready, and without an agent.
    pub(super) fn open_draft_after_archiving(
        &mut self,
        thread: ThreadKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_thread != Some(thread) || !self.shows_agents(cx) {
            return;
        }
        // On the phone the archived thread closes and the list shows; a draft pushed over it
        // would hide that anything happened.
        if crate::responsive::has_phone_chrome(window) {
            self.mobile_go_back(window, cx);
            return;
        }
        if let Some(project) = self
            .project_of(thread, cx)
            .filter(|project| self.default_agent(project.machine, cx).is_some())
        {
            self.start_draft(project, None, window, cx);
        }
    }

    /// New Thread… in a pane: a draft of a workspace's thread working in `folder`, shown in the
    /// pane, with the agent used last.
    pub(super) fn start_pane_draft(
        &mut self,
        pane: PaneKey,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = self.machines.read(cx).projects(pane.machine, cx) else {
            return;
        };
        let Some(agent_id) = self.default_agent(pane.machine, cx) else {
            self.open_agent_settings(window, cx);
            return;
        };
        if self._starting_draft.is_some() {
            return;
        }
        let created = store.update(cx, |store, cx| {
            store.create_workspaces_thread(
                folder,
                agent_id,
                WorkspaceChoice::Checkout,
                AccountChoice::Default,
                cx,
            )
        });
        self.show_draft_when_made(pane.machine, created, Some(pane), window, cx);
    }

    fn show_draft_when_made(
        &mut self,
        machine: MachineId,
        created: Task<Result<ThreadId>>,
        pane: Option<PaneKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let for_pane = pane.is_some();
        self._starting_draft = Some((
            for_pane,
            cx.spawn_in(window, async move |this, cx| {
                let created = created.await;
                this.update_in(cx, |this, window, cx| {
                    this._starting_draft = None;
                    match created {
                        Ok(thread) => {
                            let draft = ThreadKey { machine, thread };
                            this.show_new_thread(draft, pane, window, cx);
                        }
                        Err(error) => log::error!("couldn't start a thread: {error:#}"),
                    }
                })
                .log_err();
            }),
        ));
    }

    /// Shows a thread just started: in the pane it was asked for from, or on its own.
    fn show_new_thread(
        &mut self,
        thread: ThreadKey,
        pane: Option<PaneKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match pane {
            Some(pane) if pane.machine == thread.machine => {
                self.spaces_view.update(cx, |view, cx| {
                    view.show_item_in_pane(pane, &PaneItem::Thread(thread), window, cx)
                })
            }
            _ => self.open_thread(thread, window, cx),
        }
    }

    /// The agent a new draft starts with: that of the machine's newest thread, as t3code
    /// carries the user's last choice, or else the first installed.
    pub(super) fn default_agent(&self, machine: MachineId, cx: &App) -> Option<AgentId> {
        let client = self.machines.read(cx).client(machine, cx)?;
        client.read(cx).default_agent(cx)
    }
}
