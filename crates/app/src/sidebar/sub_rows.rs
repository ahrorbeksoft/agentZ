//! What Workspace mode's sidebar adds to the threads (`design/small-and-wide`, topic 19 A): the
//! subthreads and chats of a thread with a pane, a line each under its card, which the chevron
//! on the card folds and unfolds, as it does the others'; a mark on what has a pane; and the highlight only on what has
//! the focus. The shell says which have panes and the focus. A thread's lines are part of its
//! card's row in the list, so they slide and are dragged with it.

use std::rc::Rc;

use collections::HashSet;
use gpui::{AnyElement, App, Context, Entity, MouseButton, Point, Rems};
use projects::Thread;
use ui::{Tooltip, prelude::*};

use super::held_thread::DraggedThread;
use super::parts::{format_relative_time, listed_subthreads};
use super::{SUBTHREADS_INITIAL_COUNT, SUBTHREADS_PAGE_COUNT, Sidebar, SidebarEvent};
use crate::machines::ThreadKey;
use crate::project_store::{ProjectStore, ThreadStatus};
use crate::subthread_rows::thread_agent_icon;
use crate::subthread_state::{SubthreadMark, SubthreadState};

/// 28 px at the default text size.
const SUB_ROW_HEIGHT: Rems = rems(1.75);
/// Under the last line, before the next card.
const SUB_ROWS_GAP: Pixels = px(4.);
/// How much farther in a subthread's own subthreads start.
const NESTED_INDENT: Pixels = px(12.);

/// Which threads have panes, and the one whose pane has the focus.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ThreadsInPanes {
    pub(crate) focused: Option<ThreadKey>,
    pub(crate) open: HashSet<ThreadKey>,
}

/// A line under a card.
#[derive(Clone)]
pub(super) enum SubRow {
    Thread(Rc<SubThread>),
    ShowMore { hidden: usize },
}

pub(super) struct SubThread {
    /// Where it works: one delegated to another machine has its thread there.
    key: ThreadKey,
    title: SharedString,
    logo: Icon,
    /// How a subthread stands, and its words. None for a chat, which has a chat's icon.
    state: Option<(SubthreadState, &'static str)>,
    needs_user: bool,
    time: Option<String>,
    depth: usize,
}

/// A subthread or chat held by its line, which has no place of its own in the list: it's a
/// label from the start, and only the places outside take it.
pub(super) struct HeldSubRow {
    pub(super) dragged: DraggedThread,
    pub(super) pointer: Point<Pixels>,
    pub(super) is_outside: bool,
}

/// The height of a card's lines, with the space under them.
pub(super) fn sub_rows_height(count: usize, rem: Pixels) -> Pixels {
    if count == 0 {
        px(0.)
    } else {
        SUB_ROW_HEIGHT.to_pixels(rem) * count as f32 + SUB_ROWS_GAP
    }
}

impl Sidebar {
    /// What has panes in Workspace mode, or nothing in the others, whose sidebar marks the open
    /// thread ([`Self::set_active_thread`]).
    pub(crate) fn set_threads_in_panes(
        &mut self,
        threads: Option<ThreadsInPanes>,
        cx: &mut Context<Self>,
    ) {
        if let Some(threads) = &threads
            && self.active_thread != threads.focused
        {
            self.mark_active_thread(threads.focused, cx);
        }
        if self.threads_in_panes != threads {
            self.threads_in_panes = threads;
            cx.notify();
        }
    }

    pub(crate) fn is_in_workspace(&self) -> bool {
        self.threads_in_panes.is_some()
    }

    /// The thread highlighted.
    #[cfg(test)]
    pub(crate) fn marked_thread_for_test(&self) -> Option<ThreadKey> {
        self.active_thread
    }

    pub(super) fn has_pane(&self, thread: ThreadKey) -> bool {
        self.threads_in_panes
            .as_ref()
            .is_some_and(|threads| threads.open.contains(&thread))
    }

    /// The subthreads and chats of a thread, each followed by its own.
    fn sub_threads(
        &self,
        parent: ThreadKey,
        store: &ProjectStore,
        depth: usize,
        rows: &mut Vec<Rc<SubThread>>,
        cx: &App,
    ) {
        // Deeper than agents delegate, in case threads name each other as parents.
        if depth > 8 {
            return;
        }
        let chats = store
            .subchats(parent.thread)
            .filter(|chat| chat.archived_at.is_none());
        let children: Vec<&Thread> = listed_subthreads(store, parent.thread)
            .into_iter()
            .chain(chats)
            .collect();
        for thread in children {
            let own = ThreadKey {
                machine: parent.machine,
                thread: thread.id,
            };
            let machines = self.machines.read(cx);
            let key = machines.working_thread(own, cx);
            let is_chat = thread.subchat.is_some();
            rows.push(Rc::new(SubThread {
                key,
                title: thread.title.clone().into(),
                logo: thread_agent_icon(thread, cx),
                state: (!is_chat)
                    .then(|| SubthreadState::at_work(machines, own, cx))
                    .flatten(),
                needs_user: machines
                    .projects(key.machine, cx)
                    .and_then(|store| store.read(cx).thread_status(key.thread))
                    .is_some_and(ThreadStatus::needs_user),
                time: thread
                    .last_activity_at
                    .filter(|_| !is_chat)
                    .map(|time| format_relative_time(time, crate::clock::now())),
                depth,
            }));
            self.sub_threads(own, store, depth + 1, rows, cx);
        }
    }

    /// Whether a thread's lines show: as the user left them with its chevron, and until then
    /// while it, or one of them, has a pane.
    fn shows_sub_rows(
        &self,
        thread: ThreadKey,
        lines: &[Rc<SubThread>],
        store: &ProjectStore,
    ) -> bool {
        store
            .thread(thread.thread)
            .and_then(|thread| thread.shows_children)
            .unwrap_or_else(|| {
                self.has_pane(thread) || lines.iter().any(|line| self.has_pane(line.key))
            })
    }

    /// The lines under a thread's card, none while they're folded.
    pub(super) fn sub_rows(
        &self,
        thread: ThreadKey,
        store: &Entity<ProjectStore>,
        cx: &App,
    ) -> Vec<SubRow> {
        if self.threads_in_panes.is_none() {
            return Vec::new();
        }
        let store = store.read(cx);
        let mut threads = Vec::new();
        self.sub_threads(thread, store, 0, &mut threads, cx);
        if !self.shows_sub_rows(thread, &threads, store) {
            return Vec::new();
        }
        let limit = self
            .sub_row_limits
            .get(&thread)
            .copied()
            .unwrap_or(SUBTHREADS_INITIAL_COUNT);
        let listed = threads.len();
        let mut rows: Vec<SubRow> = threads
            .into_iter()
            .enumerate()
            .filter(|(index, thread)| {
                *index < limit || self.has_pane(thread.key) || thread.needs_user
            })
            .map(|(_, thread)| SubRow::Thread(thread))
            .collect();
        let hidden = listed - rows.len();
        if hidden > 0 {
            rows.push(SubRow::ShowMore { hidden });
        }
        rows
    }

    /// The chevron on the card of a thread with subthreads or chats, and how many there are,
    /// which folds and unfolds their lines as a shelf's header does its own. Folded, the count
    /// is in the warning's color while one of them waits for the user.
    pub(super) fn render_sub_rows_fold(
        &self,
        thread: ThreadKey,
        store: &Entity<ProjectStore>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.threads_in_panes.as_ref()?;
        let mut lines = Vec::new();
        self.sub_threads(thread, store.read(cx), 0, &mut lines, cx);
        if lines.is_empty() {
            return None;
        }
        let shows = self.shows_sub_rows(thread, &lines, store.read(cx));
        let hides_waiting = !shows && lines.iter().any(|line| line.needs_user);
        let chats = lines.iter().filter(|line| line.state.is_none()).count();
        let what = if chats == 0 {
            "Subthreads"
        } else if chats == lines.len() {
            "Chats"
        } else {
            "Subthreads and Chats"
        };
        let tooltip = format!("{} {what}", if shows { "Hide" } else { "Show" });
        let hover = cx.theme().colors().ghost_element_hover;
        let store = store.clone();
        Some(
            h_flex()
                .id(super::thread_element_id("sub-rows-fold", thread))
                .debug_selector(|| format!("sub-rows-fold-{}", thread.thread.0))
                .flex_none()
                .h(px(18.))
                .px_0p5()
                .gap_0p5()
                .rounded_sm()
                .cursor_pointer()
                .hover(move |fold| fold.bg(hover))
                .tooltip(Tooltip::text(tooltip))
                // The card would take it as the start of a drag.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    // Kept by the thread's server, as the lasting shelves are by theirs.
                    store.update(cx, |store, cx| {
                        store.show_children(thread.thread, !shows, cx)
                    });
                    // As a shelf opens: at once.
                    this.card_motion_scope = None;
                    cx.notify();
                }))
                .child(
                    Icon::new(if shows {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
                )
                .child(
                    div()
                        .when(hides_waiting, |count| {
                            count.debug_selector(|| {
                                format!("sub-rows-fold-waiting-{}", thread.thread.0)
                            })
                        })
                        .child(
                            Label::new(lines.len().to_string())
                                .size(LabelSize::XSmall)
                                .color(if hides_waiting {
                                    Color::Warning
                                } else {
                                    Color::Muted
                                }),
                        ),
                )
                .into_any_element(),
        )
    }

    /// How many lines the list last had under a thread's card.
    pub(super) fn sub_rows_height_of(&self, thread: ThreadKey, rem: Pixels) -> Pixels {
        sub_rows_height(
            self.sub_row_counts
                .get(&thread)
                .copied()
                .unwrap_or_default(),
            rem,
        )
    }

    /// The lines, on a rule under the card's icon.
    pub(super) fn render_sub_rows(
        &self,
        parent: ThreadKey,
        rows: &[SubRow],
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if rows.is_empty() {
            return None;
        }
        let rows: Vec<AnyElement> = rows
            .iter()
            .map(|row| match row {
                SubRow::Thread(thread) => self.render_sub_thread(thread, cx),
                SubRow::ShowMore { hidden } => self.render_show_more_sub_rows(parent, *hidden, cx),
            })
            .collect();
        Some(
            div()
                .pb(SUB_ROWS_GAP)
                .child(
                    v_flex()
                        .debug_selector(|| format!("sub-rows-{}", parent.thread.0))
                        .ml(px(17.))
                        .mr_1()
                        .pl(px(7.))
                        .border_l_1()
                        .border_color(cx.theme().colors().border)
                        .children(rows),
                )
                .into_any_element(),
        )
    }

    fn render_sub_thread(&self, thread: &Rc<SubThread>, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let key = thread.key;
        let is_focused = self.active_thread == Some(key);
        let is_dragging = self.thread_drag.is_some();
        let hover = colors.ghost_element_hover;
        let selected = colors.ghost_element_selected;
        let background = if is_focused {
            colors.panel_background.blend(selected)
        } else {
            colors.panel_background
        };
        let group = SharedString::from(format!("sub-row-{}-{}", key.machine.slug(), key.thread.0));
        let (icon, word) = match thread.state {
            Some((state, words)) => (
                SubthreadMark::new(state, thread.logo.clone(), background)
                    .when(!is_dragging && !is_focused, |mark| {
                        mark.hovered(group.clone(), hover)
                    })
                    .into_any_element(),
                Some(state.row_word(words, thread.time.clone()).render()),
            ),
            None => (
                // As wide as the marks, so the titles line up.
                h_flex()
                    .size(rems_from_px(22_f32))
                    .flex_none()
                    .justify_center()
                    .child(super::render_chat_icon())
                    .into_any_element(),
                thread.needs_user.then(|| {
                    Label::new("Needs you")
                        .size(LabelSize::Small)
                        .color(Color::Warning)
                }),
            ),
        };
        h_flex()
            .id(super::thread_element_id("sub-row", key))
            .group(group)
            .debug_selector(|| format!("sub-row-{}", key.thread.0))
            .relative()
            .h(SUB_ROW_HEIGHT)
            .pl(px(5.) + NESTED_INDENT * thread.depth as f32)
            .pr_2()
            .gap(px(7.))
            .rounded_md()
            .cursor_pointer()
            .when(is_focused, |row| row.bg(selected))
            .when(!is_dragging && !is_focused, |row| {
                row.hover(move |row| row.bg(hover))
            })
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(SidebarEvent::OpenThread(key))))
            .on_drag(DraggedThread::new(key), {
                let this = cx.entity().downgrade();
                move |dragged, _, window, cx| {
                    let held = HeldSubRow {
                        dragged: dragged.clone(),
                        pointer: window.mouse_position(),
                        is_outside: false,
                    };
                    this.update(cx, |this, cx| {
                        this.hide_details(cx);
                        this.fading_label = None;
                        this.held_sub_row = Some(held);
                        cx.notify();
                    })
                    .ok();
                    cx.new(|_| dragged.clone())
                }
            })
            .children(
                self.has_pane(key)
                    .then(|| render_pane_mark(px(-8.), px(14.), cx)),
            )
            .child(icon)
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(thread.title.clone())
                        .size(LabelSize::Custom(rems_from_px(13_f32)))
                        .truncate(),
                ),
            )
            .children(word)
            .into_any_element()
    }

    fn render_show_more_sub_rows(
        &self,
        parent: ThreadKey,
        hidden: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hover = cx.theme().colors().ghost_element_hover;
        h_flex()
            .id(super::thread_element_id("show-more-sub-rows", parent))
            .debug_selector(|| format!("show-more-sub-rows-{}", parent.thread.0))
            .h(SUB_ROW_HEIGHT)
            .px_2()
            .rounded_md()
            .cursor_pointer()
            .hover(move |row| row.bg(hover))
            .child(
                Label::new(format!("Show {} more", hidden.min(SUBTHREADS_PAGE_COUNT)))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                *this
                    .sub_row_limits
                    .entry(parent)
                    .or_insert(SUBTHREADS_INITIAL_COUNT) += SUBTHREADS_PAGE_COUNT;
                this.card_motion_scope = None;
                cx.notify();
            }))
            .into_any_element()
    }
}

/// The mark at the left of what has a pane.
pub(super) fn render_pane_mark(left: Pixels, height: Pixels, cx: &App) -> AnyElement {
    v_flex()
        .debug_selector(|| "pane-mark".into())
        .absolute()
        .left(left)
        .top_0()
        .bottom_0()
        .justify_center()
        .child(
            div()
                .w(px(3.))
                .h(height)
                .rounded_r(px(2.))
                .bg(cx.theme().colors().text_muted),
        )
        .into_any_element()
}
