//! The lineage's subthreads in Running and Previous agents groups, with the rows of
//! t3code's `ThreadSubagentsPanel` (`SubagentRowLayout`; `design/composer-subthreads`,
//! topic 7 A): the whole family of the thread's top-level thread, each row its agent's
//! logo (a dot while it runs), its title, its time or state and its latest line under it.
//! Within a group, a subthread whose parent is there too stays indented under it with a
//! corner line, up to three levels. A dot marks the thread that's open; hovering a row shows
//! its card, with the model and result.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime};

use gpui::{AnyElement, Context, Entity, Pixels, Subscription, px, relative};
use projects::{TaskEnd, ThreadId};
use ui::{Tooltip, prelude::*};

use super::lineage::{
    LineageGroup, LineageState, SubthreadCard, render_card_beside, render_subthread_card,
};
use super::{ThreadInspector, ThreadInspectorEvent, rows};
use crate::agent_view::format_elapsed;
use crate::project_store::{ProjectStore, ThreadStatus};
use crate::subthread_rows::{
    latest_line, render_agent_avatar, result_line, subthread_ran, thread_agent_icon,
    wants_other_place, working_thread,
};
use crate::thread_entity::AgentThread;

/// How far each level indents, t3code's `1.25rem` less the panel's tighter rows.
const TREE_INDENT: Pixels = px(18.);
/// The deepest level that indents further (t3code's `Math.min(depth, 3)`).
const MAX_TREE_DEPTH: usize = 3;
/// t3code's two-line rows: the title and the latest line.
const TREE_ROW_HEIGHT: Pixels = px(44.);
/// The middle of a row's 16 px logo, where its children's corner lines start.
const LOGO_MIDDLE: Pixels = px(8.);

/// The subthreads followed for their latest line while they run, by thread.
pub(super) type FollowedSubthreads = HashMap<ThreadId, (Entity<AgentThread>, Subscription)>;

/// A subthread's row in its lineage group.
pub(super) struct TreeRow {
    id: ThreadId,
    /// The thread whose agent delegated it.
    parent: ThreadId,
    depth: usize,
    /// When it started work, for Running's order.
    started_at: Option<SystemTime>,
    /// When it ended, for Previous agents' order.
    ended_at: Option<SystemTime>,
    title: SharedString,
    icon: Icon,
    state: LineageState,
    /// Its time or state: "6m", "Done · 4m", "Queued", "Failed".
    trailing: Option<String>,
    /// Its latest line while it works, or its result once it ended.
    line: Option<SharedString>,
    /// The thread shown here.
    is_open: bool,
    /// One of the agent's own subagents, marked Subagent (`design/composer-subthreads`, topic
    /// 10 A); agentZ's own are subthreads.
    is_agents_own: bool,
    can_stop: bool,
    card: SubthreadCard,
}

impl TreeRow {
    pub(super) fn is_running(&self) -> bool {
        self.state == LineageState::Running
    }
}

/// The lineage's subthreads: the ones at work (running, then the queued among them) and the
/// finished ones.
pub(super) struct SubthreadGroups {
    pub(super) running: Vec<TreeRow>,
    pub(super) previous: Vec<TreeRow>,
}

impl ThreadInspector {
    /// The top of this thread's family: the thread that delegated, through every level, the
    /// task this one works on, or this thread. A subchat's family is its own.
    fn tree_root(&self, store: &ProjectStore) -> ThreadId {
        let mut id = self.thread_id;
        for _ in 0..store.threads().len() {
            match store
                .thread(id)
                .filter(|thread| thread.task.is_some())
                .and_then(projects::Thread::parent)
            {
                Some(parent) => id = parent,
                None => break,
            }
        }
        id
    }

    /// The family's subthreads, each after its parent with its depth. Their groups order
    /// them; this walk only keeps the parent-child shape.
    fn tree_threads(&self, store: &ProjectStore) -> Vec<(ThreadId, usize)> {
        let mut threads = Vec::new();
        let mut stack = vec![(self.tree_root(store), 0)];
        // Bounded, in case a broken state file has a cycle.
        let mut budget = store.threads().len();
        while let Some((parent, depth)) = stack.pop() {
            if budget == 0 {
                break;
            }
            budget -= 1;
            if depth > 0 {
                threads.push((parent, depth - 1));
            }
            let mut children: Vec<&projects::Thread> = store
                .subthreads(parent)
                .into_iter()
                .filter(|thread| thread.task.as_ref().is_some_and(|task| task.is_listed()))
                .collect();
            children.sort_by_key(|thread| thread.id);
            // Reversed onto the stack, so the first comes off first.
            stack.extend(children.iter().rev().map(|child| (child.id, depth + 1)));
        }
        threads
    }

    /// Follows the family's subthreads at work, for their latest line, and stops following
    /// those that ended.
    pub(super) fn sync_followed_subthreads(&mut self, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let running: Vec<(
            ThreadId,
            Entity<crate::server_client::ServerClient>,
            ThreadId,
        )> = self
            .tree_threads(store)
            .into_iter()
            .filter_map(|(id, _)| {
                let thread = store.thread(id)?;
                let task = thread.task.as_ref()?;
                (task.outcome.is_none() && !task.is_queued()).then(|| {
                    let (client, working) = working_thread(&self.client, thread, cx);
                    (id, client, working)
                })
            })
            .collect();
        self.followed
            .retain(|id, _| running.iter().any(|(running, _, _)| running == id));
        for (id, client, working) in running {
            if self.followed.contains_key(&id) {
                continue;
            }
            let thread = AgentThread::shared(&client, working, cx);
            let subscription = cx.observe(&thread, |_, _, cx| cx.notify());
            self.followed.insert(id, (thread, subscription));
        }
    }

    /// The family's rows, before they are grouped and ordered.
    fn tree_rows(&self, cx: &mut Context<Self>) -> Vec<TreeRow> {
        let project_store = self.store.read(cx);
        let now = SystemTime::now();
        self.tree_threads(project_store)
            .into_iter()
            .filter_map(|(id, depth)| {
                let thread = project_store.thread(id)?;
                let task = thread.task.as_ref()?;
                // An ended task the user messaged works again, as t3code's `currentSubagent`
                // has a newer run; it keeps its first result.
                let works_again = task.outcome.is_some()
                    && project_store.thread_status(id) == Some(ThreadStatus::Working);
                let outcome = task.outcome.as_ref().filter(|_| !works_again);
                let started_at = task.started_at(thread.created_at);
                let ended_at = outcome.map(|outcome| outcome.ended_at);
                let state = match outcome.map(|outcome| outcome.end) {
                    None if task.is_queued() => LineageState::Queued,
                    None => LineageState::Running,
                    Some(TaskEnd::Completed) => LineageState::Done,
                    Some(TaskEnd::Failed) => LineageState::Failed,
                    Some(TaskEnd::Cancelled | TaskEnd::Interrupted) => LineageState::Stopped,
                };
                let ran = subthread_ran(thread, now).filter(|_| !works_again);
                let compact = ran.map(|ran| super::compact_elapsed(ran.as_secs()));
                let trailing = match state {
                    LineageState::Queued => Some("Queued".to_string()),
                    LineageState::Failed => Some(state.label().to_string()),
                    LineageState::Running if works_again => Some(state.label().to_string()),
                    LineageState::Running => compact,
                    _ => Some(match compact {
                        Some(compact) => format!("{} · {compact}", state.label()),
                        None => state.label().to_string(),
                    }),
                };
                let line = match state {
                    LineageState::Running => self
                        .followed
                        .get(&id)
                        .and_then(|(thread, _)| latest_line(thread.read(cx).entries())),
                    LineageState::Queued => None,
                    _ => result_line(task),
                };
                let icon = thread_agent_icon(thread, cx);
                let card = SubthreadCard {
                    title: thread.title.clone().into(),
                    icon: thread.agent_id.as_ref().and_then(|agent| {
                        crate::agent_icons::agent_logo(
                            &agentz_protocol::agents::AgentId::new(agent.clone()),
                            cx,
                        )
                    }),
                    detail: thread.model.clone().unwrap_or_default().into(),
                    state,
                    elapsed: ran.map(|ran| format_elapsed(ran.max(Duration::from_secs(1)))),
                    summary: outcome.and_then(|_| result_line(task)),
                };
                Some(TreeRow {
                    id,
                    parent: task.parent,
                    depth,
                    started_at,
                    ended_at,
                    title: thread.title.clone().into(),
                    icon,
                    state,
                    trailing,
                    line,
                    is_open: id == self.thread_id,
                    is_agents_own: task.is_agents_own(),
                    can_stop: task.can_stop() && task.outcome.is_none(),
                    card,
                })
            })
            .collect()
    }

    /// The family's rows in their lineage groups. Running keeps the order they started, so
    /// rows don't jump, with the queued ones after them in the order they'll start; Previous
    /// agents is newest first. A child whose parent is in another group starts at the group's
    /// top level.
    pub(super) fn subthread_groups(&self, cx: &mut Context<Self>) -> SubthreadGroups {
        let mut running = Vec::new();
        let mut previous = Vec::new();
        for row in self.tree_rows(cx) {
            match row.state {
                LineageState::Running | LineageState::Queued => running.push(row),
                _ => previous.push(row),
            }
        }
        SubthreadGroups {
            running: arrange_forest(running, compare_working),
            previous: arrange_forest(previous, compare_previous),
        }
    }

    /// A lineage group's subthread rows, paged as the other lineage groups are.
    pub(super) fn render_tree_group(
        &self,
        group: LineageGroup,
        rows: Vec<TreeRow>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.render_lineage_page(group, rows, |row, cx| self.render_tree_row(row, cx), cx)
    }

    /// t3code's "Previous agents": the finished subthreads under a row that folds them, with
    /// how many failed, and how many there are while folded.
    pub(super) fn render_previous_group(
        &self,
        rows: Vec<TreeRow>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if rows.is_empty() {
            return None;
        }
        let expanded = self.previous_expanded;
        let failed = rows
            .iter()
            .filter(|row| row.state == LineageState::Failed)
            .count();
        let count = rows.len();
        Some(
            v_flex()
                .child(
                    Self::render_row("inspector-previous", cx)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.previous_expanded = !this.previous_expanded;
                            cx.notify();
                        }))
                        .child(rows::row_icon(IconName::Bot))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(rows::row_label("Previous agents", cx).truncate()),
                        )
                        .when(failed > 0, |row| {
                            row.child(
                                Label::new(format!("{failed} failed"))
                                    .size(LabelSize::XSmall)
                                    .color(Color::Error),
                            )
                        })
                        .when(!expanded, |row| {
                            row.child(
                                Label::new(count.to_string())
                                    .size(LabelSize::XSmall)
                                    .color(Color::Muted),
                            )
                        })
                        .child(rows::row_chevron(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })),
                )
                .when(expanded, |group| {
                    group.children(self.render_tree_group(LineageGroup::Previous, rows, cx))
                })
                .into_any_element(),
        )
    }

    /// t3code's `SubagentRowLayout`: the logo, the title with its marks and its time or state,
    /// the latest line under them; a running one's Stop takes the time's place on hover. A
    /// click opens it where the setting says, ⌘-click or a middle click in the other place.
    fn render_tree_row(&self, row: TreeRow, cx: &mut Context<Self>) -> AnyElement {
        let TreeRow {
            id,
            depth,
            title,
            icon,
            state,
            trailing,
            line,
            is_open,
            is_agents_own,
            can_stop,
            card,
            ..
        } = row;
        let colors = cx.theme().colors();
        let hover = rows::row_hover(cx);
        let indent = depth.min(MAX_TREE_DEPTH);
        let group: SharedString = format!("lineage-row-{}", id.0).into();
        let avatar = if state == LineageState::Queued {
            div().flex_none().child(rows::row_icon(IconName::Clock))
        } else {
            render_agent_avatar(icon, state == LineageState::Running, IconSize::Medium, cx)
        };
        let card = (self.card_row == Some(id)).then(|| render_subthread_card(&card, cx));
        let kind = if is_agents_own {
            "Subagent"
        } else {
            "Subthread"
        };
        let title_line = h_flex()
            .min_w_0()
            .gap_1p5()
            .child(
                div()
                    .debug_selector(move || format!("inspector-title-{}", id.0))
                    .min_w_0()
                    .child(rows::row_label(title, cx).truncate()),
            )
            .when(is_agents_own, |line| {
                line.child(
                    div()
                        .debug_selector(move || format!("inspector-subagent-{}", id.0))
                        .flex_none()
                        .child(
                            Label::new("Subagent")
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        ),
                )
            })
            .when(is_open, |line| {
                line.child(
                    div()
                        .debug_selector(move || format!("inspector-open-{}", id.0))
                        .flex_none()
                        .size(px(6.))
                        .rounded_full()
                        .bg(colors.text_accent),
                )
            })
            .child(div().flex_1())
            .children(trailing.map(|trailing| {
                let selector = format!("inspector-trailing-{}-{trailing}", id.0);
                div()
                    .debug_selector(move || selector)
                    .flex_none()
                    .when(can_stop, |label| {
                        label.group_hover(group.clone(), |style| style.invisible())
                    })
                    .child(Label::new(trailing).size(LabelSize::XSmall).color(
                        if state == LineageState::Failed {
                            Color::Error
                        } else {
                            Color::Muted
                        },
                    ))
            }));
        h_flex()
            .id(("inspector-lineage-row", id.0))
            .debug_selector(move || format!("inspector-subthread-{}", id.0))
            .group(group.clone())
            .relative()
            .min_h(TREE_ROW_HEIGHT)
            .flex_none()
            .min_w_0()
            .py_1()
            .pl(rows::ROW_PADDING + TREE_INDENT * indent as f32)
            .pr(rows::ROW_PADDING)
            .gap(rows::ROW_PADDING)
            .rounded_lg()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                this.hover_lineage_row(id, *hovered, cx)
            }))
            .on_click(cx.listener(move |_, event: &gpui::ClickEvent, _, cx| {
                cx.emit(ThreadInspectorEvent::OpenSubthread {
                    thread: id,
                    other_place: wants_other_place(event, cx),
                })
            }))
            .on_aux_click(cx.listener(move |_, event: &gpui::ClickEvent, _, cx| {
                if event.is_middle_click() {
                    cx.emit(ThreadInspectorEvent::OpenSubthread {
                        thread: id,
                        other_place: true,
                    })
                }
            }))
            .children(card.map(render_card_beside))
            // t3code's corner line, from the parent's logo down to this row's middle.
            .when(indent > 0, |row| {
                row.child(
                    div()
                        .absolute()
                        .top_0()
                        .h(relative(0.5))
                        .left(rows::ROW_PADDING + TREE_INDENT * (indent - 1) as f32 + LOGO_MIDDLE)
                        .w(TREE_INDENT - LOGO_MIDDLE)
                        .border_l_1()
                        .border_b_1()
                        .border_color(colors.border)
                        .rounded_bl(px(4.)),
                )
            })
            .child(avatar)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(title_line)
                    .children(line.map(|line| {
                        div()
                            .debug_selector(move || format!("inspector-line-{}", id.0))
                            .min_w_0()
                            .child(
                                Label::new(line)
                                    .size(LabelSize::XSmall)
                                    .color(if state == LineageState::Failed {
                                        Color::Error
                                    } else {
                                        Color::Placeholder
                                    })
                                    .truncate(),
                            )
                    })),
            )
            .when(can_stop, |row| {
                row.child(
                    div()
                        .debug_selector(move || format!("inspector-subthread-stop-{}", id.0))
                        .absolute()
                        .top(px(4.))
                        .right(px(4.))
                        .visible_on_hover(group.clone())
                        .child(
                            IconButton::new(("inspector-subthread-stop", id.0), IconName::Stop)
                                .icon_size(IconSize::XSmall)
                                .icon_color(Color::Error)
                                .tooltip(Tooltip::text(format!("Stop {kind}")))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.emit(ThreadInspectorEvent::StopSubthread(id))
                                })),
                        ),
                )
            })
            .into_any_element()
    }
}

/// Running first, oldest start first so rows don't jump; then the queued in the order the
/// server starts them (their delegation order).
fn compare_working(a: &TreeRow, b: &TreeRow) -> Ordering {
    let rank = |row: &TreeRow| match row.state {
        LineageState::Running => 0,
        LineageState::Queued => 1,
        _ => 2,
    };
    rank(a).cmp(&rank(b)).then_with(|| {
        if a.state == LineageState::Queued {
            a.id.cmp(&b.id)
        } else {
            a.started_at
                .cmp(&b.started_at)
                .then_with(|| a.id.cmp(&b.id))
        }
    })
}

/// The finished ones, newest first.
fn compare_previous(a: &TreeRow, b: &TreeRow) -> Ordering {
    b.ended_at.cmp(&a.ended_at).then_with(|| b.id.cmp(&a.id))
}

/// The group's rows in the order `compare` gives, keeping a subthread indented under its
/// parent only while the parent is in the group too. A parent in another group (a running
/// one whose child finished, say) doesn't indent it there.
fn arrange_forest(rows: Vec<TreeRow>, compare: fn(&TreeRow, &TreeRow) -> Ordering) -> Vec<TreeRow> {
    let ids: HashSet<ThreadId> = rows.iter().map(|row| row.id).collect();
    let mut roots = Vec::new();
    let mut children: HashMap<ThreadId, Vec<TreeRow>> = HashMap::new();
    for row in rows {
        if row.parent != row.id && ids.contains(&row.parent) {
            children.entry(row.parent).or_default().push(row);
        } else {
            roots.push(row);
        }
    }
    roots.sort_by(compare);

    let mut arranged = Vec::new();
    let mut stack: Vec<(TreeRow, usize)> = roots.into_iter().rev().map(|row| (row, 0)).collect();
    while let Some((mut row, depth)) = stack.pop() {
        row.depth = depth;
        let mut child_rows = children.remove(&row.id).unwrap_or_default();
        child_rows.sort_by(compare);
        arranged.push(row);
        stack.extend(child_rows.into_iter().rev().map(|child| (child, depth + 1)));
    }
    // A cycle in a broken state file is no reason to drop rows.
    let mut cycles: Vec<TreeRow> = children.into_values().flatten().collect();
    cycles.sort_by(compare);
    for mut row in cycles {
        row.depth = 0;
        arranged.push(row);
    }
    arranged
}
