//! The lineage's subthreads in Running, Queued and Previous agents groups
//! (`design/composer-subthreads`, topic 7 A, which the user asked back on December 23, 2026),
//! with the rows of `design/small-and-wide`, topic 41 B: one line each, an agent's own
//! subagents among them, how each stands only in its mark and the word at its end. Within a
//! group, a subthread whose parent is there too is under it, joined by a corner line, and
//! folds with it. Hovering a row shows its card, with the model, what it does now and its
//! result.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

use gpui::{AnyElement, App, Context, Entity, Pixels, Subscription, px};
use projects::ThreadId;
use ui::{Tooltip, prelude::*};

use super::lineage::{
    LineageGroup, SubthreadCard, lineage_heading, render_card_beside, render_subthread_card,
};
use super::{LINEAGE_INITIAL_ROWS, ThreadInspector, ThreadInspectorEvent, rows};
use crate::agent_view::format_elapsed;
use crate::project_store::{ProjectStore, ThreadStatus};
use crate::subthread_rows::{
    latest_line, result_line, thread_agent_icon, wants_other_place, working_thread,
};
use crate::subthread_state::{
    RowWord, SubthreadMark, SubthreadState, render_state_counts, state_time,
};
use crate::thread_entity::AgentThread;

const TREE_ROW_HEIGHT: Pixels = px(28.);
/// How far each level indents.
const TREE_INDENT: Pixels = px(30.);
/// The deepest level that indents further (t3code's `Math.min(depth, 3)`).
const MAX_TREE_DEPTH: usize = 3;
/// The mark is wider than the panel's 16 px icons: its padding centers it over theirs, and its
/// gap starts the title where their labels do.
const MARK_PADDING: Pixels = px(7.);
/// From a row's edge to the middle of its 22 px mark, where its children's corner lines start.
const MARK_MIDDLE: Pixels = px(18.);

/// The subthreads followed for their latest line while they run, by thread.
pub(super) type FollowedSubthreads = HashMap<ThreadId, (Entity<AgentThread>, Subscription)>;

/// A subthread's place in its group.
struct Placed {
    id: ThreadId,
    /// The thread whose agent delegated it.
    parent: ThreadId,
    /// How far in it is, under its parents of the same group.
    depth: usize,
    state: SubthreadState,
    /// When it started work, for Running's order.
    started_at: Option<SystemTime>,
    /// When it ended, for Previous agents' order.
    ended_at: Option<SystemTime>,
}

/// The lineage's subthreads: the running ones, the queued ones in the order they'll start,
/// and the ended ones.
struct SubthreadGroups {
    running: Vec<Placed>,
    queued: Vec<Placed>,
    previous: Vec<Placed>,
}

/// A subthread's row in its group.
struct TreeRow {
    id: ThreadId,
    depth: usize,
    title: SharedString,
    logo: Icon,
    state: SubthreadState,
    /// "8m" while it works, "2m 30s" once it's done.
    word: RowWord,
    /// One of the agent's own subagents, marked Subagent; agentZ's own are subthreads.
    is_agents_own: bool,
    can_stop: bool,
    /// The subthreads under it, at any depth.
    descendants: usize,
    /// Folded, whether one of them waits for the user.
    hides_waiting: bool,
    card: SubthreadCard,
}

impl ThreadInspector {
    /// The shown thread's own subthreads, each after its parent. Inside a subthread these are
    /// only its descendants: not its siblings or its parent's other children. The groups order
    /// them.
    fn tree_threads(&self, store: &ProjectStore) -> Vec<ThreadId> {
        let mut threads = Vec::new();
        let mut parents = vec![self.thread_id];
        let mut seen = HashSet::from([self.thread_id]);
        while let Some(parent) = parents.pop() {
            for thread in store.subthreads(parent) {
                // Seen once, in case a broken state file has a cycle.
                if thread.task.is_some() && seen.insert(thread.id) {
                    threads.push(thread.id);
                    parents.push(thread.id);
                }
            }
        }
        threads
    }

    /// Running keeps the order they started, so its rows don't jump; Queued has the order the
    /// server starts them; and Previous agents is newest first. A subthread whose parent is in
    /// another group starts at its group's top level.
    fn subthread_groups(&self, store: &ProjectStore) -> SubthreadGroups {
        let mut running = Vec::new();
        let mut queued = Vec::new();
        let mut previous = Vec::new();
        for id in self.tree_threads(store) {
            let Some(thread) = store.thread(id) else {
                continue;
            };
            let (Some(task), Some(state)) = (&thread.task, SubthreadState::of(store, thread))
            else {
                continue;
            };
            let placed = Placed {
                id,
                parent: task.parent,
                depth: 0,
                state,
                started_at: task.started_at(thread.created_at),
                ended_at: task.outcome.as_ref().map(|outcome| outcome.ended_at),
            };
            match state {
                SubthreadState::Queued => queued.push(placed),
                state if state.has_ended() => previous.push(placed),
                _ => running.push(placed),
            }
        }
        SubthreadGroups {
            running: arrange_forest(running, |a, b| {
                (a.started_at, a.id).cmp(&(b.started_at, b.id))
            }),
            queued: arrange_forest(queued, |a, b| a.id.cmp(&b.id)),
            previous: arrange_forest(previous, |a, b| (b.ended_at, b.id).cmp(&(a.ended_at, a.id))),
        }
    }

    /// Follows the subthreads at work, for their latest line, and stops following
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
            .filter_map(|id| {
                let thread = store.thread(id)?;
                let task = thread.task.as_ref()?;
                // An ended task the user messaged works again, and its row shows what it does
                // now, as one that never ended does.
                let at_work = (task.outcome.is_none() && !task.is_queued())
                    || store.thread_status(id) == Some(ThreadStatus::Working);
                at_work.then(|| {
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

    /// The groups that have subthreads, each under its heading.
    pub(super) fn render_subthread_groups(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let SubthreadGroups {
            running,
            queued,
            previous,
        } = self.subthread_groups(self.store.read(cx));
        if running.is_empty() && queued.is_empty() && previous.is_empty() {
            return None;
        }
        let count_of = |state| {
            running
                .iter()
                .filter(|placed| placed.state == state)
                .count()
        };
        let counts = [
            (count_of(SubthreadState::NeedsYou), SubthreadState::NeedsYou),
            (count_of(SubthreadState::Working), SubthreadState::Working),
        ];
        let (has_running, has_queued) = (!running.is_empty(), !queued.is_empty());
        Some(
            v_flex()
                .when(has_running, |groups| {
                    groups.child(
                        h_flex()
                            .pr(rows::ROW_PADDING)
                            .child(div().flex_1().child(lineage_heading("Running")))
                            .child(render_state_counts(&counts)),
                    )
                })
                .children(self.render_tree_group(LineageGroup::Running, running, cx))
                .when(has_queued, |groups| groups.child(lineage_heading("Queued")))
                .children(self.render_tree_group(LineageGroup::Queued, queued, cx))
                .children(self.render_previous_group(previous, cx))
                .into_any_element(),
        )
    }

    /// A group's rows, the first of them and then more a click, as the other lineage groups
    /// are paged. What runs is never behind "Show 12 more".
    fn render_tree_group(
        &self,
        group: LineageGroup,
        placed: Vec<Placed>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if placed.is_empty() {
            return None;
        }
        let mut shown = self.unfolded_rows(&placed);
        let limit = match group {
            LineageGroup::Running => shown.len(),
            _ => self
                .shown_rows
                .get(&group)
                .copied()
                .unwrap_or(LINEAGE_INITIAL_ROWS),
        };
        let hidden = shown.len().saturating_sub(limit);
        shown.truncate(limit);
        let guides = tree_guides(&placed, &shown);
        let mut elements = Vec::with_capacity(shown.len());
        for (index, guides) in shown.into_iter().zip(guides) {
            let queue_place = (group == LineageGroup::Queued).then_some(index);
            if let Some(row) = self.tree_row(&placed, index, queue_place, cx) {
                elements.push(self.render_tree_row(row, &guides, cx));
            }
        }
        Some(
            v_flex()
                .child(
                    v_flex()
                        .id(("inspector-lineage-list", group as usize))
                        .children(elements),
                )
                .when(hidden > 0, |list| {
                    list.child(self.render_show_more(group, hidden, cx))
                })
                .into_any_element(),
        )
    }

    /// t3code's "Previous agents": the ended subthreads under a row that folds them, with how
    /// many failed, and how many there are while folded.
    fn render_previous_group(
        &self,
        placed: Vec<Placed>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if placed.is_empty() {
            return None;
        }
        let is_open = self.previous_expanded;
        let count = placed.len();
        let failed = placed
            .iter()
            .filter(|placed| placed.state == SubthreadState::Failed)
            .count();
        Some(
            v_flex()
                .child(
                    Self::render_row("inspector-previous", cx)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.previous_expanded = !this.previous_expanded;
                            this.clear_hover_card(cx);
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
                        .when(!is_open, |row| {
                            row.child(
                                div()
                                    .debug_selector(move || format!("inspector-previous-{count}"))
                                    .child(
                                        Label::new(count.to_string())
                                            .size(LabelSize::XSmall)
                                            .color(Color::Muted),
                                    ),
                            )
                        })
                        .child(rows::row_chevron(if is_open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })),
                )
                .when(is_open, |group| {
                    group.children(self.render_tree_group(LineageGroup::Previous, placed, cx))
                })
                .into_any_element(),
        )
    }

    /// The rows not under a folded one, by their places in `placed`.
    fn unfolded_rows(&self, placed: &[Placed]) -> Vec<usize> {
        let mut folded_depth = None;
        (0..placed.len())
            .filter(|index| {
                let Placed { id, depth, .. } = placed[*index];
                if folded_depth.is_some_and(|folded| depth > folded) {
                    return false;
                }
                folded_depth = self.folded_subthreads.contains(&id).then_some(depth);
                true
            })
            .collect()
    }

    /// The row of the subthread at `index` in its group; `queue_place` is its place among those
    /// that wait their turn.
    fn tree_row(
        &self,
        placed: &[Placed],
        index: usize,
        queue_place: Option<usize>,
        cx: &App,
    ) -> Option<TreeRow> {
        let Placed {
            id, depth, state, ..
        } = placed[index];
        let descendants = descendant_count(placed, index);
        let hides_waiting = self.folded_subthreads.contains(&id)
            && placed[index + 1..=index + descendants]
                .iter()
                .any(|below| below.state == SubthreadState::NeedsYou);
        let thread = self.store.read(cx).thread(id)?;
        let task = thread.task.as_ref()?;
        let ran = state_time(state, thread);
        let time = ran.map(|ran| {
            if state.has_ended() {
                format_elapsed(ran)
            } else {
                super::compact_elapsed(ran.as_secs())
            }
        });
        let latest = self
            .followed
            .get(&id)
            .filter(|_| !state.has_ended())
            .and_then(|(thread, _)| latest_line(thread.read(cx).entries()));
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
            words: state.words(thread),
            elapsed: ran.map(format_elapsed),
            line: if state.has_ended() {
                result_line(task)
            } else {
                latest
            },
        };
        let mut word = state.row_word(state.words(thread), time);
        if let Some(place) = queue_place {
            word.text = match place {
                0 => "Next".into(),
                place => format!("#{}", place + 1).into(),
            };
        }
        Some(TreeRow {
            id,
            depth,
            title: thread.title.clone().into(),
            logo: thread_agent_icon(thread, cx),
            state,
            word,
            is_agents_own: task.is_agents_own(),
            can_stop: task.can_stop() && task.outcome.is_none(),
            descendants,
            hides_waiting,
            card,
        })
    }

    /// One line: the mark, the title and its marks, and its time or state; a running one's Stop
    /// takes the time's place on hover. A click opens it where the layout mode says, ⌘-click or a
    /// middle click in the thread's place.
    fn render_tree_row(
        &self,
        row: TreeRow,
        guides: &[usize],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let TreeRow {
            id,
            depth,
            title,
            logo,
            state,
            word,
            is_agents_own,
            can_stop,
            descendants,
            hides_waiting,
            card,
        } = row;
        let colors = cx.theme().colors();
        let (border, selected) = (colors.border, colors.element_selected);
        let hover = rows::row_hover(cx);
        let is_open = self.open_beside.contains(&id);
        let background = if is_open {
            colors.panel_background.blend(selected)
        } else {
            colors.panel_background
        };
        let indent = TREE_INDENT * depth.min(MAX_TREE_DEPTH) as f32;
        let group: SharedString = format!("lineage-row-{}", id.0).into();
        let card = (self.card_row == Some(id)).then(|| render_subthread_card(&card, cx));
        let kind = if is_agents_own {
            "Subagent"
        } else {
            "Subthread"
        };
        let word_selector = format!("inspector-trailing-{}-{}", id.0, word.text);
        let label = rows::row_label(title, cx).weight(gpui::FontWeight::NORMAL);
        let line = h_flex()
            .id(("inspector-lineage-row", id.0))
            .debug_selector(move || format!("inspector-subthread-{}", id.0))
            .group(group.clone())
            .relative()
            .flex_1()
            .min_w_0()
            .h(TREE_ROW_HEIGHT)
            .pl(MARK_PADDING)
            .pr(rows::ROW_PADDING)
            .gap(MARK_PADDING)
            .rounded_md()
            .cursor_pointer()
            .when(is_open, |row| row.bg(selected))
            .hover(move |style| style.bg(if is_open { selected } else { hover }))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                this.hover_lineage_row(id, *hovered, cx)
            }))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                this.clear_hover_card(cx);
                cx.emit(ThreadInspectorEvent::OpenSubthread {
                    thread: id,
                    other_place: wants_other_place(event, cx),
                })
            }))
            .on_aux_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                if event.is_middle_click() {
                    this.clear_hover_card(cx);
                    cx.emit(ThreadInspectorEvent::OpenSubthread {
                        thread: id,
                        other_place: true,
                    })
                }
            }))
            .children(card.map(render_card_beside))
            .child(
                SubthreadMark::new(state, logo, background)
                    .when(!is_open, |mark| mark.hovered(group.clone(), hover)),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1p5()
                    .child(
                        div()
                            .debug_selector(move || format!("inspector-title-{}", id.0))
                            .min_w_0()
                            .child(
                                label
                                    .when(state == SubthreadState::Stopped, |label| {
                                        label.color(Color::Muted)
                                    })
                                    .truncate(),
                            ),
                    )
                    .when(is_agents_own, |line| {
                        line.child(
                            div()
                                .debug_selector(move || format!("inspector-subagent-{}", id.0))
                                .flex_none()
                                .child(
                                    Label::new("Subagent")
                                        .size(LabelSize::XSmall)
                                        .color(Color::Placeholder),
                                ),
                        )
                    })
                    .when(descendants > 0, |line| {
                        line.child(self.render_fold(id, descendants, hides_waiting, cx))
                    }),
            )
            .child(
                div()
                    .debug_selector(move || word_selector)
                    .flex_none()
                    .when(can_stop, |word| {
                        word.group_hover(group.clone(), |style| style.invisible())
                    })
                    .child(word.render()),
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
            });
        h_flex()
            .relative()
            .flex_none()
            .w_full()
            .min_w_0()
            .pl(indent)
            // The lines that go on down to later rows of the same parents.
            .children(guides.iter().map(|level| {
                div()
                    .absolute()
                    .top(px(-2.))
                    .bottom_0()
                    .left(TREE_INDENT * (*level - 1) as f32 + MARK_MIDDLE)
                    .w(px(1.))
                    .bg(border)
            }))
            // The corner line from the parent's mark down to this row's, stopping short of it.
            .when(depth > 0, |row| {
                row.child(
                    div()
                        .absolute()
                        .top(px(-2.))
                        .h(TREE_ROW_HEIGHT / 2. + px(3.))
                        .left(indent - TREE_INDENT + MARK_MIDDLE)
                        .w(px(13.))
                        .border_l_1()
                        .border_b_1()
                        .border_color(border)
                        .rounded_bl(px(5.)),
                )
            })
            .child(line)
            .into_any_element()
    }

    /// The chevron of a subthread that started others, which folds them; folded, how many
    /// there are, in the warning's color while one of them waits for the user.
    fn render_fold(
        &self,
        id: ThreadId,
        descendants: usize,
        hides_waiting: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_folded = self.folded_subthreads.contains(&id);
        let hover = rows::row_hover(cx);
        h_flex()
            .id(("inspector-fold", id.0))
            .debug_selector(move || format!("inspector-fold-{}", id.0))
            .flex_none()
            .h(px(18.))
            .px_0p5()
            .gap_0p5()
            .rounded_sm()
            .hover(move |style| style.bg(hover))
            .child(
                Icon::new(if is_folded {
                    IconName::ChevronRight
                } else {
                    IconName::ChevronDown
                })
                .size(IconSize::XSmall)
                .color(Color::Muted),
            )
            .when(is_folded, |fold| {
                fold.child(
                    div()
                        .debug_selector(move || format!("inspector-folded-{}", id.0))
                        .child(
                            Label::new(descendants.to_string())
                                .size(LabelSize::XSmall)
                                .color(if hides_waiting {
                                    Color::Warning
                                } else {
                                    Color::Muted
                                }),
                        ),
                )
            })
            .tooltip(Tooltip::text(if is_folded {
                "Show Its Subthreads"
            } else {
                "Hide Its Subthreads"
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                // The row behind it opens the subthread.
                cx.stop_propagation();
                this.clear_hover_card(cx);
                if !this.folded_subthreads.remove(&id) {
                    this.folded_subthreads.insert(id);
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// The threads open beside this one, as tabs that show: their rows are lit.
    pub(crate) fn set_open_beside(&mut self, threads: HashSet<ThreadId>, cx: &mut Context<Self>) {
        if self.open_beside != threads {
            self.open_beside = threads;
            cx.notify();
        }
    }
}

/// The group's rows in the order `compare` gives, a subthread under its parent only while the
/// parent is in the group too: a running one whose child ended doesn't indent it there.
fn arrange_forest(rows: Vec<Placed>, compare: fn(&Placed, &Placed) -> Ordering) -> Vec<Placed> {
    let ids: HashSet<ThreadId> = rows.iter().map(|row| row.id).collect();
    let mut roots = Vec::new();
    let mut children: HashMap<ThreadId, Vec<Placed>> = HashMap::new();
    for row in rows {
        if ids.contains(&row.parent) {
            children.entry(row.parent).or_default().push(row);
        } else {
            roots.push(row);
        }
    }
    roots.sort_by(compare);
    let mut arranged = Vec::new();
    let mut stack: Vec<(Placed, usize)> = roots.into_iter().rev().map(|row| (row, 0)).collect();
    while let Some((mut row, depth)) = stack.pop() {
        row.depth = depth;
        let mut below = children.remove(&row.id).unwrap_or_default();
        below.sort_by(compare);
        arranged.push(row);
        // Reversed onto the stack, so the first comes off first.
        stack.extend(below.into_iter().rev().map(|child| (child, depth + 1)));
    }
    arranged
}

/// For each row shown, the levels whose corner line goes on past it, to a later row under the
/// same parent.
fn tree_guides(placed: &[Placed], shown: &[usize]) -> Vec<Vec<usize>> {
    let mut continues = [false; MAX_TREE_DEPTH + 1];
    let mut guides: Vec<Vec<usize>> = shown
        .iter()
        .rev()
        .map(|index| {
            let depth = placed[*index].depth.min(MAX_TREE_DEPTH);
            let levels = (1..=depth).filter(|level| continues[*level]).collect();
            continues[depth] = true;
            continues[depth + 1..].fill(false);
            levels
        })
        .collect();
    guides.reverse();
    guides
}

/// How many of the rows after `index` are under it.
fn descendant_count(placed: &[Placed], index: usize) -> usize {
    let depth = placed[index].depth;
    placed[index + 1..]
        .iter()
        .take_while(|below| below.depth > depth)
        .count()
}
