//! The agents in panes, which the status line's count lists, and the state panes roll up to
//! for their tab and workspace, herdr's.

use collections::HashSet;
use gpui::App;
use ui::prelude::*;

use super::items::PaneItem;
use super::{PaneKey, SpacesView};
use crate::controls::AgentIcon;
use crate::machines::{Machines, ThreadKey};
use crate::project_store::ThreadStatus;

/// An agent in a pane, and where that is.
pub(crate) struct PaneAgent {
    pub(crate) pane: PaneKey,
    pub(crate) thread: Option<ThreadKey>,
    pub(crate) icon: AgentIcon,
    pub(crate) title: SharedString,
    pub(crate) status: Option<ThreadStatus>,
    /// Its machine, once there are several, its workspace and its tab.
    pub(crate) place: SharedString,
}

impl SpacesView {
    /// The agents in panes on every machine, in workspace and tab order as herdr lists them:
    /// agent CLIs found in terminal panes, and agent threads. A terminal thread is no agent.
    pub(crate) fn pane_agents(&self, cx: &App) -> Vec<PaneAgent> {
        let machines = self.machines.read(cx);
        let mut agents = Vec::new();
        let mut threads_in_panes = HashSet::default();
        for (machine, space) in self.all_spaces(cx) {
            let space_label = match machines.has_remotes() {
                true => format!("{} · {}", machines.label(machine, cx), space.label()),
                false => space.label(),
            };
            for tab in &space.tabs {
                for pane in &tab.panes {
                    let item = machines.pane_item(machine, &pane.content, cx);
                    let thread = item.as_ref().and_then(|item| match item {
                        PaneItem::Thread(thread) => Some(*thread),
                        _ => None,
                    });
                    let is_agent = match item {
                        // A thread in several panes is listed at the first.
                        Some(PaneItem::Thread(thread)) => {
                            machines
                                .projects(thread.machine, cx)
                                .and_then(|store| {
                                    Some(store.read(cx).thread(thread.thread)?.terminal.is_none())
                                })
                                .unwrap_or_default()
                                && threads_in_panes.insert(thread)
                        }
                        Some(PaneItem::Terminal) => pane.agent.is_some(),
                        _ => false,
                    };
                    if !is_agent {
                        continue;
                    }
                    let key = PaneKey {
                        machine,
                        pane: pane.id,
                    };
                    let title = self.pane_title(key, pane, Color::Muted, cx);
                    agents.push(PaneAgent {
                        pane: key,
                        thread,
                        icon: title.icon,
                        title: title.title,
                        status: self.pane_status(machine, pane, cx),
                        place: format!("{space_label} › {}", self.tab_title(machine, tab, cx))
                            .into(),
                    });
                }
            }
        }
        agents
    }

    /// The agents in panes waiting on the user, and the most urgent of their states.
    pub fn waiting(&self, cx: &App) -> (usize, Option<ThreadStatus>) {
        let agents: Vec<_> = self
            .pane_agents(cx)
            .into_iter()
            .map(|agent| (agent.thread, agent.status))
            .collect();
        let status = rolled_up(
            agents
                .iter()
                .filter_map(|(_, status)| *status)
                .filter(|status| status.needs_user()),
        );
        let count = count_waiting(self.machines.read(cx), agents.into_iter(), cx);
        (count, status)
    }
}

/// How many of the listed agents need the user. A thread stands as its subthreads do, so one
/// that only waits with a subthread listed beside it isn't counted again.
pub(crate) fn count_waiting(
    machines: &Machines,
    agents: impl Iterator<Item = (Option<ThreadKey>, Option<ThreadStatus>)>,
    cx: &App,
) -> usize {
    let waiting: Vec<Option<ThreadKey>> = agents
        .filter(|(_, status)| status.is_some_and(ThreadStatus::needs_user))
        .map(|(thread, _)| thread)
        .collect();
    let parents: HashSet<ThreadKey> = waiting
        .iter()
        .flatten()
        .filter_map(|key| {
            let store = machines.projects(key.machine, cx)?.read(cx);
            Some(ThreadKey {
                machine: key.machine,
                thread: store.thread(key.thread)?.task.as_ref()?.parent,
            })
        })
        .collect();
    let waits_itself = |key: &ThreadKey| {
        machines.projects(key.machine, cx).is_some_and(|store| {
            let store = store.read(cx);
            store.is_thread_blocked(key.thread)
                || store.is_thread_awaiting_input(key.thread)
                || store.is_thread_asking_for_secret(key.thread)
        })
    };
    waiting
        .iter()
        .filter(|thread| {
            thread
                .as_ref()
                .is_none_or(|key| !parents.contains(key) || waits_itself(key))
        })
        .count()
}

/// herdr's rolled-up state: blocked first (on a permission, then on input), then failed, then
/// finished but unseen, then working, then waiting on background work.
pub(super) fn rolled_up(statuses: impl Iterator<Item = ThreadStatus>) -> Option<ThreadStatus> {
    statuses.max_by_key(|status| match status {
        ThreadStatus::PendingApproval => 5,
        ThreadStatus::AwaitingInput => 4,
        ThreadStatus::Failed(_) => 3,
        ThreadStatus::Completed => 2,
        ThreadStatus::Working => 1,
        ThreadStatus::Waiting => 0,
    })
}
