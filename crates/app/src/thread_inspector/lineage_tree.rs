//! The lineage's subthreads as a tree that never moves (`design/small-and-wide`, topic 41 B):
//! one line each, in the order they were started, for good, an agent's own subagents among
//! them (topic 40 A). A subthread's own are under it, joined by a corner line, and fold; how
//! each stands is only in its mark and the word at its end. Hovering a row shows its card, with
//! the model, what it does now and its result.

use std::collections::{HashMap, HashSet};

use gpui::{AnyElement, App, Context, Entity, Pixels, Subscription, px};
use projects::ThreadId;
use ui::{Tooltip, prelude::*};

use super::lineage::{SubthreadCard, render_card_beside, render_subthread_card};
use super::{LINEAGE_PAGE_ROWS, ThreadInspector, ThreadInspectorEvent, rows};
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

/// A subthread's row in the tree.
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
    /// The shown thread's own subthreads, each after its parent with its depth, in the order
    /// they were started: their ids', which a wait in the queue doesn't change. Inside a
    /// subthread these are only its descendants: not its siblings or its parent's other
    /// children.
    fn tree_threads(&self, store: &ProjectStore) -> Vec<(ThreadId, usize)> {
        let mut threads = Vec::new();
        let mut stack = vec![(self.thread_id, 0)];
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
                .filter(|thread| thread.task.is_some())
                .collect();
            children.sort_by_key(|thread| thread.id);
            // Reversed onto the stack, so the first comes off first.
            stack.extend(children.iter().rev().map(|child| (child.id, depth + 1)));
        }
        threads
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
            .filter_map(|(id, _)| {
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

    /// The tree under its counts: "8 subthreads", and how many need the user or work.
    pub(super) fn render_subthread_tree(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let project_store = self.store.read(cx);
        let threads = self.tree_threads(project_store);
        if threads.is_empty() {
            return None;
        }
        let states: Vec<Option<SubthreadState>> = threads
            .iter()
            .map(|(id, _)| SubthreadState::of(project_store, project_store.thread(*id)?))
            .collect();
        let count_of = |wanted: SubthreadState| {
            states
                .iter()
                .filter(|state| **state == Some(wanted))
                .count()
        };
        let (waiting, working) = (
            count_of(SubthreadState::NeedsYou),
            count_of(SubthreadState::Working),
        );
        let heading = render_tree_heading(threads.len(), waiting, working);

        let shown = self.shown_tree_rows(&threads, &states);
        let hidden_earlier = self.earlier_rows(threads.len());
        let guides = tree_guides(&threads, &shown);
        let mut elements = Vec::with_capacity(shown.len());
        for (index, guides) in shown.into_iter().zip(guides) {
            let (id, depth) = threads[index];
            let descendants = descendant_count(&threads, index);
            let hides_waiting = self.folded_subthreads.contains(&id)
                && states[index + 1..=index + descendants]
                    .contains(&Some(SubthreadState::NeedsYou));
            if let Some(state) = states[index]
                && let Some(row) = self.tree_row(id, depth, state, descendants, hides_waiting, cx)
            {
                elements.push(self.render_tree_row(row, &guides, cx));
            }
        }
        Some(
            v_flex()
                .child(heading)
                .when(hidden_earlier > 0, |tree| {
                    tree.child(
                        Self::render_row("inspector-subthreads-earlier", cx)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.earlier_subthreads += LINEAGE_PAGE_ROWS;
                                cx.notify();
                            }))
                            .child(rows::row_chevron(IconName::ChevronUp))
                            .child(
                                rows::row_label(
                                    format!(
                                        "Show {} earlier",
                                        hidden_earlier.min(LINEAGE_PAGE_ROWS)
                                    ),
                                    cx,
                                )
                                .color(Color::Muted),
                            ),
                    )
                })
                .child(v_flex().id("inspector-subthread-tree").children(elements))
                .into_any_element(),
        )
    }

    /// How many of a long tree's first rows wait behind "Show 12 earlier": whole pages, so
    /// that a new subthread seldom moves the rows over it.
    fn earlier_rows(&self, count: usize) -> usize {
        (count.saturating_sub(LINEAGE_PAGE_ROWS) / LINEAGE_PAGE_ROWS * LINEAGE_PAGE_ROWS)
            .saturating_sub(self.earlier_subthreads)
    }

    /// The rows that show, by their places in `threads`: not those under a folded one, nor the
    /// earlier ones of a long tree, unless they're live or open, and then with those they're
    /// under.
    fn shown_tree_rows(
        &self,
        threads: &[(ThreadId, usize)],
        states: &[Option<SubthreadState>],
    ) -> Vec<usize> {
        let earlier = self.earlier_rows(threads.len());
        let mut shown = vec![false; threads.len()];
        let mut above: Vec<usize> = Vec::new();
        let mut folded_depth = None;
        for (index, (id, depth)) in threads.iter().enumerate() {
            if folded_depth.is_some_and(|folded| *depth > folded) {
                continue;
            }
            folded_depth = self.folded_subthreads.contains(id).then_some(*depth);
            above.truncate(*depth);
            let is_live = states[index].is_some_and(SubthreadState::is_live);
            if index >= earlier || is_live || self.open_beside.contains(id) {
                shown[index] = true;
                for parent in &above {
                    shown[*parent] = true;
                }
            }
            above.push(index);
        }
        (0..threads.len()).filter(|index| shown[*index]).collect()
    }

    fn tree_row(
        &self,
        id: ThreadId,
        depth: usize,
        state: SubthreadState,
        descendants: usize,
        hides_waiting: bool,
        cx: &App,
    ) -> Option<TreeRow> {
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
        Some(TreeRow {
            id,
            depth,
            title: thread.title.clone().into(),
            logo: thread_agent_icon(thread, cx),
            state,
            word: state.row_word(state.words(thread), time),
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

/// For each row shown, the levels whose corner line goes on past it, to a later row under the
/// same parent.
fn tree_guides(threads: &[(ThreadId, usize)], shown: &[usize]) -> Vec<Vec<usize>> {
    let mut continues = [false; MAX_TREE_DEPTH + 1];
    let mut guides: Vec<Vec<usize>> = shown
        .iter()
        .rev()
        .map(|index| {
            let depth = threads[*index].1.min(MAX_TREE_DEPTH);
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
fn descendant_count(threads: &[(ThreadId, usize)], index: usize) -> usize {
    let depth = threads[index].1;
    threads[index + 1..]
        .iter()
        .take_while(|(_, below)| *below > depth)
        .count()
}

/// "8 subthreads", and at the right "1 needs you · 3 working".
fn render_tree_heading(count: usize, waiting: usize, working: usize) -> impl IntoElement {
    let title = if count == 1 {
        "1 subthread".to_string()
    } else {
        format!("{count} subthreads")
    };
    let selector = format!("inspector-heading-{title}");
    h_flex()
        .debug_selector(move || selector)
        .h(px(28.))
        .px(rows::ROW_PADDING)
        .gap_1p5()
        .child(
            Label::new(title)
                .size(LabelSize::XSmall)
                .weight(gpui::FontWeight::MEDIUM)
                .color(Color::Muted),
        )
        .child(div().flex_1())
        .child(render_state_counts(&[
            (waiting, SubthreadState::NeedsYou),
            (working, SubthreadState::Working),
        ]))
}
