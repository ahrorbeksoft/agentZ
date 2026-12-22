//! The sidebar's agents list: every pane's agent with its state, and the state panes roll up
//! to for their tab and workspace, herdr's.

use agentz_protocol::spaces::PaneContent;
use collections::HashSet;
use gpui::{AnyElement, App, Context, ElementId, Window};
use ui::{WithScrollbar as _, prelude::*};

use super::tabs::tab_label;
use super::{PaneKey, SpacesView};
use crate::controls::AgentIcon;
use crate::machines::ThreadKey;
use crate::project_store::ThreadStatus;
use crate::sidebar::render_status_dot;

/// An agent row's second line starts past the first's state slot.
const AGENT_ROW_INDENT: Pixels = px(14.);

/// A row of the sidebar's agents list.
struct AgentEntry {
    pane: PaneKey,
    icon: AgentIcon,
    title: SharedString,
    status: Option<ThreadStatus>,
    space: SharedString,
    tab: SharedString,
}

impl SpacesView {
    /// The agents in panes on every machine, in workspace and tab order as herdr lists them:
    /// agent CLIs found in terminal panes, and agent threads. A terminal thread is no agent.
    fn agent_entries(&self, cx: &App) -> Vec<AgentEntry> {
        let machines = self.machines.read(cx);
        let mut entries = Vec::new();
        let mut threads_in_panes = HashSet::default();
        for (machine, space) in self.all_spaces(cx) {
            let space_label: SharedString = space.label().into();
            for (index, tab) in space.tabs.iter().enumerate() {
                for pane in &tab.panes {
                    let is_agent = match &pane.content {
                        // A thread in several panes is listed at the first.
                        PaneContent::Thread(thread) => {
                            let is_agent = machines
                                .projects(machine, cx)
                                .and_then(|store| store.read(cx).thread(*thread).cloned())
                                .is_some_and(|thread| thread.terminal.is_none());
                            is_agent
                                && threads_in_panes.insert(ThreadKey {
                                    machine,
                                    thread: *thread,
                                })
                        }
                        PaneContent::Terminal(_) => pane.agent.is_some(),
                        PaneContent::Unknown(_) => false,
                    };
                    if !is_agent {
                        continue;
                    }
                    let key = PaneKey {
                        machine,
                        pane: pane.id,
                    };
                    let (icon, title, _) = self.pane_title(key, pane, Color::Muted, cx);
                    entries.push(AgentEntry {
                        pane: key,
                        icon,
                        title,
                        status: self.pane_status(machine, pane, cx),
                        space: space_label.clone(),
                        tab: tab_label(tab, index).into(),
                    });
                }
            }
        }
        entries
    }

    pub(super) fn render_agents(
        &self,
        has_remotes: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let entries = self.agent_entries(cx);
        let focused_pane = self.is_visible.then(|| self.focused_pane(cx)).flatten();
        let rows = entries
            .into_iter()
            .enumerate()
            .map(|(index, entry)| {
                self.render_agent_row(index, entry, focused_pane, has_remotes, cx)
            })
            .collect::<Vec<_>>();
        let has_rows = !rows.is_empty();
        let rule_color = cx.theme().colors().border;

        v_flex()
            .debug_selector(|| "workspace-agents".into())
            .flex_none()
            .pt_1()
            .child(
                h_flex()
                    .h_8()
                    .mx_1()
                    .px_2()
                    .gap_2()
                    .child(
                        Label::new("Agents")
                            .size(LabelSize::Small)
                            .weight(gpui::FontWeight::MEDIUM)
                            .color(Color::Muted),
                    )
                    .child(div().flex_1().min_w_2().h_px().bg(rule_color)),
            )
            .child(
                div()
                    .relative()
                    .child(
                        v_flex()
                            .id("workspace-agents-list")
                            .max_h(window.viewport_size().height * 0.4)
                            .overflow_y_scroll()
                            .track_scroll(&self.agents_scroll)
                            .px_1()
                            .pb_1()
                            .children(rows)
                            .when(!has_rows, |list| {
                                list.child(
                                    div().px_2().py_1().child(
                                        Label::new("No agents yet")
                                            .size(LabelSize::Small)
                                            .color(Color::Muted),
                                    ),
                                )
                            }),
                    )
                    .vertical_scrollbar_for(&self.agents_scroll, window, cx),
            )
    }

    /// The agents in panes waiting on the user, and the most urgent of their states.
    pub fn waiting(&self, cx: &App) -> (usize, Option<ThreadStatus>) {
        let statuses: Vec<ThreadStatus> = self
            .agent_entries(cx)
            .into_iter()
            .filter_map(|entry| entry.status)
            .filter(|status| {
                matches!(
                    status,
                    ThreadStatus::PendingApproval | ThreadStatus::AwaitingInput
                )
            })
            .collect();
        (statuses.len(), rolled_up(statuses.into_iter()))
    }

    /// herdr's default agent row: the state and where it is (machine, workspace, tab), then
    /// the agent below.
    fn render_agent_row(
        &self,
        index: usize,
        entry: AgentEntry,
        focused_pane: Option<PaneKey>,
        has_remotes: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let pane = entry.pane;
        let is_active = Some(pane) == focused_pane;
        let is_offline = self.machines.read(cx).shows_offline(pane.machine, cx);
        let location = match has_remotes.then(|| self.machines.read(cx).label(pane.machine, cx)) {
            Some(machine) => format!("{machine} · {} › {}", entry.space, entry.tab),
            None => format!("{} › {}", entry.space, entry.tab),
        };

        v_flex()
            .id(ElementId::Name(format!("workspace-agent-{index}").into()))
            .debug_selector(|| format!("agent-row-{index}"))
            .w_full()
            .px_2()
            .py_1()
            .gap_0p5()
            .rounded_md()
            .cursor_pointer()
            .when(is_active, |row| row.bg(colors.ghost_element_selected))
            .when(!is_active, |row| {
                row.hover(|row| row.bg(colors.ghost_element_hover))
            })
            .when(is_offline, |row| row.opacity(0.5))
            .child(
                h_flex()
                    .gap_2()
                    .child(render_state_slot(entry.status, cx))
                    .child(
                        div().flex_1().min_w_0().child(
                            Label::new(location)
                                .size(LabelSize::XSmall)
                                .color(Color::Muted)
                                .truncate(),
                        ),
                    ),
            )
            .child(
                h_flex()
                    // Under the location, past the state's slot.
                    .pl(AGENT_ROW_INDENT)
                    .gap_2()
                    .child(entry.icon.size(IconSize::Small))
                    .child(
                        div().flex_1().min_w_0().child(
                            Label::new(entry.title)
                                .size(LabelSize::Small)
                                .color(if is_active {
                                    Color::Default
                                } else {
                                    Color::Muted
                                })
                                .truncate(),
                        ),
                    ),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.focus_pane(pane, window, cx)))
            .into_any_element()
    }
}

/// The status dot, or a space of its size so names line up.
fn render_state_slot(status: Option<ThreadStatus>, cx: &App) -> AnyElement {
    match status {
        Some(status) => render_status_dot(status, cx).into_any_element(),
        None => div().flex_none().size_1p5().into_any_element(),
    }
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
