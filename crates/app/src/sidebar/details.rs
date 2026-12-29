//! The details popover a thread's row shows after a hover (t3code's row tooltip): the title,
//! project, branch and model. The thread inspector draws the same card.

use std::path::Path;

use agentz_protocol::agents::AgentId;
use gpui::{AnyElement, App, Context, FontWeight, Window, anchored, deferred};
use projects::{Project, Thread, WorkspaceKind};
use ui::prelude::*;

use super::parts::{lineage_label, subchat_count, subthread_states, thread_agent_icon};
use super::{DETAILS_DELAY, Sidebar, ThreadCheckout};
use crate::controls::AgentIcon;
use crate::machines::{MachineId, Machines, ThreadKey, project_at};
use crate::project_info::{render_project_icon, workspace_icon};
use crate::project_switcher::compact_path;
use crate::settings_page::{AccountEntry, account_entry, render_entry_avatar};

/// The widest a details card gets, 336 px, with its margins.
const DETAILS_ROOM: Pixels = px(350.);

impl Sidebar {
    /// Shows the hovered thread's details after a moment, like t3code's row tooltip.
    pub(super) fn thread_hovered(
        &mut self,
        thread_id: ThreadKey,
        hovered: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !hovered {
            if self.hovered_thread == Some(thread_id) {
                self.hovered_thread = None;
            }
            // Leaving one row may be reported after entering the next, so only this row's
            // popover is cancelled.
            let is_pending = self
                .details_delay
                .as_ref()
                .is_some_and(|(pending, _)| *pending == thread_id);
            if is_pending || self.details_thread == Some(thread_id) {
                self.hide_details(cx);
            }
            return;
        }
        self.hovered_thread = Some(thread_id);
        // Cards pass under the pointer while one is dragged, and beside an open menu the
        // details would be a second box.
        if self.details_thread == Some(thread_id)
            || self.thread_drag.is_some()
            || self.has_open_menu()
            || !self.has_room_for_details(window)
        {
            return;
        }
        let delay = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DETAILS_DELAY).await;
            this.update(cx, |this, cx| {
                this.details_delay = None;
                this.details_thread = Some(thread_id);
                cx.notify();
            })
            .ok();
        });
        self.details_delay = Some((thread_id, delay));
    }

    /// Whether the details fit beside the sidebar. In a narrow window, where the sidebar lies
    /// over the thread, they'd be pushed back over the row they're about and its neighbors.
    fn has_room_for_details(&self, window: &Window) -> bool {
        self.bounds
            .get()
            .is_none_or(|sidebar| window.viewport_size().width - sidebar.right() >= DETAILS_ROOM)
    }

    /// For the buttons on a row: the details would sit beside the button, so they give way to
    /// it, and come back as the pointer is on the row again.
    pub(super) fn hides_details_over(
        thread_id: ThreadKey,
        cx: &mut Context<Self>,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        cx.listener(move |this, hovered, window, cx| {
            if *hovered {
                this.hide_details(cx);
            } else if this.hovered_thread == Some(thread_id) {
                this.thread_hovered(thread_id, true, window, cx);
            }
        })
    }

    pub(super) fn hide_details(&mut self, cx: &mut Context<Self>) {
        self.details_delay = None;
        if self.details_thread.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn thread_details(
        &self,
        machine: MachineId,
        thread: &Thread,
        project: Option<&Project>,
        cx: &App,
    ) -> ThreadDetails {
        let machines = self.machines.read(cx);
        let registry = machines
            .client(machine, cx)
            .map(|client| client.read(cx).registry().read(cx));
        let faint_icon = Color::Custom(cx.theme().colors().text_muted.opacity(0.6));
        let agent = thread.agent_id.as_ref().map(|agent_id| {
            let agent_id = AgentId::new(agent_id.clone());
            let registry_agent = registry.and_then(|registry| registry.agent(&agent_id));
            let agent_name = registry_agent
                .map(|agent| agent.name().clone())
                .unwrap_or_else(|| agent_id.0.clone());
            let label = match &thread.model {
                Some(model) => format!("{model} · {agent_name}").into(),
                None => agent_name,
            };
            (thread_agent_icon(machine, thread, faint_icon, cx), label)
        });
        let store = machines.projects(machine, cx);
        let store = store.as_ref().map(|store| store.read(cx));
        // A terminal's agent CLI, by name.
        let agent = agent.or_else(|| {
            let name = store?.terminal_agent(thread.id)?;
            Some((
                Icon::new(IconName::Terminal).color(faint_icon).into(),
                SharedString::from(name.to_string()),
            ))
        });
        // Only while the agent has others to tell it from, as its icon's color shows.
        let account = thread.agent_id.as_ref().and_then(|agent_id| {
            let client = machines.client(machine, cx)?;
            let accounts = client.read(cx).accounts(&AgentId::new(agent_id.clone()));
            (accounts.listed().len() > 1).then(|| account_entry(&accounts, thread.account))
        });
        let checkout = self.thread_checkout(machine, thread, cx);
        // A terminal is described by where it is now: that folder's project and branch, or its
        // path outside git, and its worktree or pasture only while it's still in there.
        let folder = store.and_then(|store| store.terminal_folder(thread.id));
        let (project, branch, path, checkout) = match (folder, store) {
            (Some(folder), Some(store)) => {
                let project = project_at(store.projects(), &folder.path);
                // In no project, only the path says which repository it's in.
                let path = (!folder.is_repository || project.is_none()).then(|| {
                    folder
                        .display_path
                        .clone()
                        .unwrap_or_else(|| compact_path(&folder.path))
                });
                (
                    project,
                    folder.branch.clone(),
                    path,
                    checkout.filter(|checkout| folder.path.starts_with(&checkout.folder)),
                )
            }
            _ => (
                project,
                checkout.as_ref().and_then(ThreadCheckout::branch),
                None,
                checkout,
            ),
        };
        ThreadDetails {
            title: thread.title.clone().into(),
            project: project.map(|project| (machine, project.clone())),
            machine: (
                machines.machine_mark(machine, cx),
                machines.label(machine, cx),
            ),
            branch: branch.map(SharedString::from),
            path: path.map(SharedString::from),
            workspace: checkout.and_then(|checkout| {
                // Its own, or the project's own folder when that's a linked worktree.
                let (kind, folder) = match checkout.workspace {
                    Some(workspace) => (workspace.kind, checkout.folder),
                    None => (WorkspaceKind::Worktree, checkout.head?.worktree?),
                };
                Some((kind, describe_folder(kind, &folder)))
            }),
            agent,
            account,
            subthreads: store.and_then(|store| {
                lineage_label(
                    &subthread_states(store, thread.id),
                    subchat_count(store, thread.id),
                )
                .map(SharedString::from)
            }),
        }
    }
}

/// t3code's thread popover: the title, then the project, branch, and model with agent.
pub(crate) struct ThreadDetails {
    pub(crate) title: SharedString,
    pub(crate) project: Option<(MachineId, Project)>,
    /// The machine's icon and name.
    pub(crate) machine: (IconName, SharedString),
    pub(crate) branch: Option<SharedString>,
    /// Where a terminal is, outside git or every project.
    pub(crate) path: Option<SharedString>,
    /// The worktree or pasture it works in, described.
    pub(crate) workspace: Option<(WorkspaceKind, SharedString)>,
    /// The agent's icon, on its account's color, and its label.
    pub(crate) agent: Option<(AgentIcon, SharedString)>,
    /// The account the thread runs on, while its agent has more than one.
    pub(crate) account: Option<AccountEntry>,
    /// How many subthreads the thread has, and what they're doing.
    pub(crate) subthreads: Option<SharedString>,
}

/// A details card's row: an icon, then a label in the details' color.
pub(crate) fn details_row(icon: AnyElement, label: Label, cx: &App) -> AnyElement {
    let detail_color = Color::Custom(cx.theme().colors().text.opacity(0.75));
    h_flex()
        .min_w_0()
        .gap_2()
        .child(div().flex_none().child(icon))
        .child(
            div()
                .min_w_0()
                .child(label.size(LabelSize::Small).color(detail_color)),
        )
        .into_any_element()
}

/// The card a details popover shows: a title over its rows.
pub(crate) fn details_card(title: SharedString, rows: Vec<AnyElement>, cx: &App) -> AnyElement {
    v_flex()
        .elevation_2(cx)
        .font(theme::theme_settings(cx).ui_font(cx).clone())
        .text_ui(cx)
        .py_1()
        .px_2()
        .child(
            v_flex()
                .min_w(px(220.))
                .max_w(px(320.))
                .gap_2()
                .px_1()
                .py_2()
                .child(
                    Label::new(title)
                        .size(LabelSize::Small)
                        .weight(FontWeight::MEDIUM)
                        // The one place in the sidebar with room for a long one.
                        .line_clamp(3),
                )
                .child(v_flex().gap_1p5().pl_0p5().children(rows)),
        )
        .into_any_element()
}

impl ThreadDetails {
    fn render(self, cx: &App) -> AnyElement {
        let detail_row = |icon: AnyElement, label: Label| details_row(icon, label, cx);
        let small_icon = |name: IconName| {
            Icon::new(name)
                .size(IconSize::XSmall)
                .color(Color::Muted)
                .into_any_element()
        };
        let mut rows = Vec::new();
        if let Some((machine, project)) = &self.project {
            let name = Machines::global(cx)
                .read(cx)
                .project_label(*machine, project, cx);
            rows.push(detail_row(
                render_project_icon(*machine, project, px(12.), cx),
                Label::new(name).truncate(),
            ));
        }
        let (machine_icon, machine) = &self.machine;
        rows.push(detail_row(
            small_icon(*machine_icon),
            Label::new(machine.clone()).truncate(),
        ));
        if let Some(branch) = &self.branch {
            rows.push(detail_row(
                small_icon(IconName::GitBranch),
                Label::new(branch.clone()).truncate_middle(),
            ));
        }
        if let Some(path) = &self.path {
            rows.push(detail_row(
                small_icon(IconName::Folder),
                Label::new(path.clone()).truncate_middle(),
            ));
        }
        if let Some((kind, description)) = &self.workspace {
            rows.push(detail_row(
                small_icon(workspace_icon(*kind)),
                Label::new(description.clone()).truncate_middle(),
            ));
        }
        if let Some((icon, label)) = self.agent {
            rows.push(detail_row(
                icon.size(IconSize::XSmall).into_any_element(),
                Label::new(label).truncate(),
            ));
        }
        if let Some(account) = &self.account {
            rows.push(detail_row(
                render_entry_avatar(account, px(12.), cx),
                Label::new(crate::privacy::mask_emails_in(&account.name, cx)).truncate(),
            ));
        }
        if let Some(subthreads) = &self.subthreads {
            rows.push(detail_row(
                small_icon(IconName::Bot),
                Label::new(subthreads.clone()).truncate(),
            ));
        }
        details_card(self.title, rows, cx)
    }
}

/// "Pasture · ~/.cow/pastures/app-1a2b".
fn describe_folder(kind: WorkspaceKind, folder: &Path) -> SharedString {
    format!("{} · {}", kind.label(), compact_path(folder)).into()
}

/// Placed beside the row's right edge, top-aligned, as t3code places its row tooltip.
pub(crate) fn render_details_popover(details: ThreadDetails, cx: &App) -> AnyElement {
    render_card_popover(details.render(cx))
}

/// A card beside the row it belongs to, kept inside the window.
pub(crate) fn render_card_popover(card: AnyElement) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .left_full()
        .child(
            deferred(
                anchored()
                    .snap_to_window_with_margin(px(8.))
                    .child(div().ml_1().child(card)),
            )
            .with_priority(1),
        )
        .into_any_element()
}
