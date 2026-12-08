//! What a workspace's row tells beyond its name: its checkout at a glance in the details
//! popover shown on hover, and its terminals and agents, counted and by icon.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agentz_protocol::spaces::{PaneContent, Space, SpaceGit};
use collections::HashSet;
use gpui::{AnyElement, App, Context};
use ui::prelude::*;

use super::panes::pane_agent_icon;
use super::sidebar::{GroupRole, SpaceEntry, child_label};
use super::{SpaceKey, SpacesView};
use crate::controls::AgentIcon;
use crate::machines::MachineId;
use crate::sidebar::{
    DETAILS_DELAY, details_card, details_row, format_relative_time, thread_agent_icon,
};

impl SpacesView {
    /// A workspace's checkout at a glance: the branch and its upstream, what isn't committed,
    /// the last commit, where it is, and its worktrees.
    pub(super) fn render_git_glance(
        &self,
        entry: &SpaceEntry,
        git: &SpaceGit,
        title: &SharedString,
        path: &SharedString,
        cx: &App,
    ) -> AnyElement {
        let small_icon = |name: IconName| {
            Icon::new(name)
                .size(IconSize::XSmall)
                .color(Color::Muted)
                .into_any_element()
        };
        let detail = |text: String| Label::new(text).size(LabelSize::Small);
        let mut rows = Vec::new();
        let branch = git.branch.clone().unwrap_or_else(|| "detached".to_string());
        rows.push(
            h_flex()
                .min_w_0()
                .gap_2()
                .child(small_icon(IconName::GitBranch))
                .child(
                    h_flex()
                        .min_w_0()
                        .gap_1()
                        .child(detail(branch).truncate())
                        .children(git.upstream.clone().map(|upstream| {
                            detail(format!("→ {upstream}"))
                                .color(Color::Muted)
                                .truncate()
                        }))
                        .when(git.ahead > 0, |line| {
                            line.child(detail(format!("↑{}", git.ahead)).color(Color::Created))
                        })
                        .when(git.behind > 0, |line| {
                            line.child(detail(format!("↓{}", git.behind)).color(Color::Deleted))
                        }),
                )
                .into_any_element(),
        );
        let changes = git.changes;
        rows.push(if changes.files == 0 {
            details_row(
                small_icon(IconName::Diff),
                Label::new("Nothing uncommitted"),
                cx,
            )
        } else {
            h_flex()
                .gap_2()
                .child(small_icon(IconName::Diff))
                .child(
                    h_flex()
                        .gap_1()
                        .child(detail(format!(
                            "{} {} changed",
                            changes.files,
                            if changes.files == 1 { "file" } else { "files" }
                        )))
                        .when(changes.added > 0, |line| {
                            line.child(detail(format!("+{}", changes.added)).color(Color::Created))
                        })
                        .when(changes.removed > 0, |line| {
                            line.child(
                                detail(format!("−{}", changes.removed)).color(Color::Deleted),
                            )
                        }),
                )
                .into_any_element()
        });
        if let Some(commit) = &git.last_commit {
            let time = UNIX_EPOCH + Duration::from_secs(commit.time);
            rows.push(details_row(
                small_icon(IconName::GitCommit),
                Label::new(format!(
                    "“{}” · {}",
                    commit.subject,
                    format_relative_time(time, SystemTime::now())
                ))
                .truncate(),
                cx,
            ));
        }
        rows.push(details_row(
            small_icon(IconName::Folder),
            Label::new(path.clone()).truncate_middle(),
            cx,
        ));
        // A parent lists its worktrees; a worktree says whose it is.
        let worktrees = self.group_worktree_names(entry, cx);
        if !worktrees.is_empty() {
            rows.push(details_row(
                small_icon(IconName::GitWorktree),
                Label::new(format!(
                    "{} {}: {}",
                    worktrees.len(),
                    if worktrees.len() == 1 {
                        "worktree"
                    } else {
                        "worktrees"
                    },
                    worktrees.join(", ")
                ))
                .truncate(),
                cx,
            ));
        } else if let Some(repository) = git.repository.as_ref().filter(|_| entry.child.is_some()) {
            rows.push(details_row(
                small_icon(IconName::GitWorktree),
                Label::new(format!("Worktree of {repository}")).truncate(),
                cx,
            ));
        }
        details_card(title.clone(), rows, cx)
    }

    /// The names of a group parent's worktrees, folded or not.
    fn group_worktree_names(&self, entry: &SpaceEntry, cx: &App) -> Vec<String> {
        let Some(group) = &entry.group else {
            return Vec::new();
        };
        self.all_spaces(cx)
            .into_iter()
            .filter(|(machine, space)| {
                self.group_membership(*machine, space, cx)
                    .is_some_and(|(main, role)| {
                        role == GroupRole::Child && (*machine, main) == *group
                    })
            })
            .map(|(_, space)| child_label(&space).unwrap_or_else(|| space.label()))
            .collect()
    }

    /// Shows a workspace's details after a moment, like the thread cards do.
    pub(super) fn space_hovered(&mut self, key: SpaceKey, hovered: bool, cx: &mut Context<Self>) {
        if !hovered {
            if self.hovered_space == Some(key) {
                self.hovered_space = None;
            }
            let is_pending = self
                .details_delay
                .as_ref()
                .is_some_and(|(pending, _)| *pending == key);
            if is_pending || self.details_space == Some(key) {
                self.hide_details(cx);
            }
            return;
        }
        self.hovered_space = Some(key);
        if self.details_space == Some(key) || self.hovered_contents == Some(key) {
            return;
        }
        let delay = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DETAILS_DELAY).await;
            this.update(cx, |this, cx| {
                this.details_delay = None;
                this.details_space = Some(key);
                cx.notify();
            })
            .ok();
        });
        self.details_delay = Some((key, delay));
    }

    pub(super) fn hide_details(&mut self, cx: &mut Context<Self>) {
        self.details_delay = None;
        if self.details_space.take().is_some() {
            cx.notify();
        }
    }

    /// How many terminals and agents a workspace holds across its tabs. An agent CLI in a
    /// terminal is an agent, not a terminal, and a thread in several panes counts once.
    pub(super) fn space_contents(
        &self,
        machine: MachineId,
        space: &Space,
        cx: &App,
    ) -> (usize, usize) {
        let store = self.machines.read(cx).projects(machine, cx);
        let store = store.as_ref().map(|store| store.read(cx));
        let mut threads = HashSet::default();
        let (mut terminals, mut agents) = (0, 0);
        for pane in space.tabs.iter().flat_map(|tab| &tab.panes) {
            match &pane.content {
                PaneContent::Terminal(_) if pane.agent.is_some() => agents += 1,
                PaneContent::Terminal(_) => terminals += 1,
                PaneContent::Thread(thread_id) => {
                    if !threads.insert(*thread_id) {
                        continue;
                    }
                    let is_terminal = store
                        .and_then(|store| store.thread(*thread_id))
                        .is_some_and(|thread| thread.terminal.is_some());
                    let has_agent =
                        store.is_some_and(|store| store.terminal_agent(*thread_id).is_some());
                    if is_terminal && !has_agent {
                        terminals += 1;
                    } else {
                        agents += 1;
                    }
                }
                PaneContent::Unknown(_) => {}
            }
        }
        (terminals, agents)
    }

    /// The icons of the agents in a workspace's panes, each thread once, in `color` (a thread's
    /// maybe on its account's).
    pub(super) fn space_agent_icons(
        &self,
        machine: MachineId,
        space: &Space,
        color: Color,
        cx: &App,
    ) -> Vec<AgentIcon> {
        let store = self.machines.read(cx).projects(machine, cx);
        let store = store.as_ref().map(|store| store.read(cx));
        let mut threads = HashSet::default();
        let mut icons = Vec::new();
        for pane in space.tabs.iter().flat_map(|tab| &tab.panes) {
            match &pane.content {
                PaneContent::Terminal(_) if pane.agent.is_some() => {
                    icons.push(pane_agent_icon(pane, cx).color(color).into())
                }
                PaneContent::Thread(thread_id) if threads.insert(*thread_id) => {
                    let Some(thread) = store.and_then(|store| store.thread(*thread_id)) else {
                        continue;
                    };
                    let has_agent_cli =
                        store.is_some_and(|store| store.terminal_agent(*thread_id).is_some());
                    if thread.terminal.is_none() {
                        icons.push(thread_agent_icon(machine, thread, color, cx));
                    } else if has_agent_cli {
                        icons.push(Icon::new(IconName::ZedAgent).color(color).into());
                    }
                }
                PaneContent::Terminal(_) | PaneContent::Thread(_) | PaneContent::Unknown(_) => {}
            }
        }
        icons
    }
}

/// "2 terminals · 1 agent", leaving out what's zero.
pub(super) fn contents_label(terminals: usize, agents: usize) -> Option<String> {
    let plural =
        |count: usize, word: &str| format!("{count} {word}{}", if count == 1 { "" } else { "s" });
    match (terminals, agents) {
        (0, 0) => None,
        (terminals, 0) => Some(plural(terminals, "terminal")),
        (0, agents) => Some(plural(agents, "agent")),
        (terminals, agents) => Some(format!(
            "{} · {}",
            plural(terminals, "terminal"),
            plural(agents, "agent")
        )),
    }
}
