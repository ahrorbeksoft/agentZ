//! What the subthreads a thread started bring back, in its conversation, each a small quoted
//! card where the thread heard of it (`design/small-and-wide`, topic 39 B), and since when
//! its subthreads keep it at work.

use std::time::SystemTime;

use agentz_protocol::thread::Entry;
use gpui::{AnyElement, App, ClickEvent, Context, SharedString, Window};
use markdown::{MarkdownFont, MarkdownStyle};
use projects::{TaskEnd, ThreadId};
use ui::prelude::*;

use crate::animated_height::animated_height;
use crate::sidebar::{SUBTHREADS_INITIAL_COUNT, SUBTHREADS_PAGE_COUNT};
use crate::subthread_rows::{result_line, subthread_ran, thread_agent_icon};
use crate::subthread_state::{SubthreadMark, SubthreadState};

use super::format::format_duration;
use super::{AgentView, summary_part};

/// The strip in the state's color down a result's side.
const RESULT_STRIP_WIDTH: Pixels = px(3.);
const RESULT_RADIUS: Pixels = px(8.);

/// What a result says when its subthread left none.
fn no_result_line(state: SubthreadState) -> SharedString {
    match state {
        SubthreadState::Failed => "It failed without saying why.",
        SubthreadState::Stopped => "It was stopped before it finished.",
        _ => "It finished without a message.",
    }
    .into()
}

impl AgentView {
    /// Where this thread heard its subthreads ended, in place of the notice its agent got: a
    /// card for each result, one under another when several came together, the first 6 and
    /// then 12 more a click. A notice that names none shows nothing.
    pub(super) fn render_task_results(
        &self,
        notice: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tasks = self.thread.read(cx).announced_tasks(notice).to_vec();
        let style = MarkdownStyle::themed(MarkdownFont::Agent, window, cx);
        let shown = self
            .shown_subthreads
            .get(&notice)
            .copied()
            .unwrap_or(SUBTHREADS_INITIAL_COUNT);
        let hidden = tasks.len().saturating_sub(shown);
        let cards: Vec<AnyElement> = tasks
            .iter()
            .take(shown)
            .enumerate()
            .filter_map(|(position, task)| {
                self.render_task_result(notice, position, *task, &style, cx)
            })
            .collect();
        let hover = cx.theme().colors().ghost_element_hover;
        let show_more = (hidden > 0).then(|| {
            h_flex()
                .id(("task-results-show-more", notice))
                .debug_selector(move || format!("task-results-show-more-{notice}"))
                .h(px(28.))
                .px_3()
                .gap_2()
                .rounded_md()
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .child(
                    Icon::new(IconName::Plus)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                )
                .child(
                    Label::new(format!("Show {} more", hidden.min(SUBTHREADS_PAGE_COUNT)))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.show_more_subthreads(notice, cx)
                }))
        });
        if cards.is_empty() {
            return div().into_any_element();
        }
        v_flex()
            .debug_selector(move || format!("task-results-{notice}"))
            .px_5()
            .py_1()
            .gap_1p5()
            .children(cards)
            .children(show_more)
            .into_any_element()
    }

    /// A result, never taller however long it is: its subthread's mark, title and how long it
    /// took, then one line of the result and Open. A click unfolds the whole result under it.
    fn render_task_result(
        &self,
        notice: usize,
        position: usize,
        thread_id: ThreadId,
        style: &MarkdownStyle,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let end = self
            .notice_end(notice, thread_id, cx)
            .unwrap_or(TaskEnd::Completed);
        let state = SubthreadState::ended(end);
        let store = self.store.read(cx);
        let thread = store.thread(thread_id)?;
        let task = thread.task.as_ref()?;
        let title = thread.title.clone();
        let logo = thread_agent_icon(thread, cx);
        let ran = task
            .outcome
            .as_ref()
            .and_then(|_| subthread_ran(thread, crate::clock::now()))
            .map(format_duration);
        let word = state.row_word(state.words(thread), ran);
        let (line, is_told) = match result_line(task) {
            Some(line) => (line, true),
            None => (no_result_line(state), false),
        };
        let key = (notice, thread_id);
        let is_open = is_told && self.opened_results.contains(&key);
        let motion_key = result_motion_key(notice, thread_id);
        let shows_body = is_open || (is_told && self.is_closing(&motion_key));
        let summary = shows_body
            .then(|| self.markdown((notice, summary_part(position)), style.clone(), cx))
            .flatten();
        let colors = cx.theme().colors();
        let (background, border, hover) = (
            colors.panel_background,
            colors.border,
            colors.ghost_element_hover,
        );
        let strip = state.color().color(cx);
        let line_color = match state {
            SubthreadState::Failed => Color::Error,
            _ if is_told => Color::Default,
            _ => Color::Muted,
        };
        let selector = format!("task-result-{notice}-{}", thread_id.0);
        let group = SharedString::from(selector.clone());
        let selector_of = |part: &str| {
            let selector = format!("{selector}-{part}");
            move || selector
        };
        let open = self.render_open_subthread(format!("{selector}-open"), thread_id, cx);
        let first = h_flex()
            .h(px(22.))
            .gap(px(9.))
            .child(
                div()
                    .debug_selector(selector_of(&format!("{state:?}")))
                    .child(
                        SubthreadMark::new(state, logo, background).hovered(group.clone(), hover),
                    ),
            )
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(title)
                        .size(LabelSize::Custom(rems_from_px(13_f32)))
                        .weight(gpui::FontWeight::MEDIUM)
                        .truncate(),
                ),
            )
            .child(
                div()
                    .debug_selector(selector_of("ran"))
                    .flex_none()
                    .child(word.render()),
            );
        let second = h_flex()
            .h(px(22.))
            .gap_2()
            .child(
                div()
                    .debug_selector(selector_of("line"))
                    .flex_1()
                    .min_w_0()
                    // Open, the whole result says it.
                    .when(is_open, |line| line.invisible())
                    .child(
                        Label::new(line)
                            .size(LabelSize::Custom(rems_from_px(13_f32)))
                            .color(line_color)
                            .truncate(),
                    ),
            )
            .when(is_told, |second| {
                second.child(
                    div().flex_none().visible_on_hover(group.clone()).child(
                        Icon::new(if is_open {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        })
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                    ),
                )
            })
            .child(open);
        let body = animated_height(
            gpui::ElementId::Name(format!("{selector}-motion").into()),
            self.content_motion(&motion_key, is_open),
            div().children(summary.map(|summary| {
                div()
                    .debug_selector(selector_of("summary"))
                    .border_t_1()
                    .border_color(border)
                    .px_3()
                    .py_2()
                    .text_ui(cx)
                    .child(summary)
            })),
        );
        Some(
            div()
                .debug_selector(selector_of("card"))
                .relative()
                .pl(RESULT_STRIP_WIDTH)
                // The strip follows the card's corners: it goes on under the card, whose own
                // corners are inside it.
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .h_full()
                        .w(RESULT_RADIUS * 2.)
                        .rounded_l(RESULT_RADIUS)
                        .bg(strip),
                )
                .child(
                    v_flex()
                        .relative()
                        .min_w_0()
                        .border_1()
                        .border_l_0()
                        .border_color(border)
                        .rounded_r(RESULT_RADIUS)
                        .rounded_l(RESULT_RADIUS - RESULT_STRIP_WIDTH)
                        .bg(background)
                        .child(
                            v_flex()
                                .id(gpui::ElementId::Name(selector.clone().into()))
                                .debug_selector({
                                    let selector = selector.clone();
                                    move || selector
                                })
                                .group(group)
                                .px_3()
                                .py_2()
                                .rounded(RESULT_RADIUS - RESULT_STRIP_WIDTH)
                                .when(is_told, |card| {
                                    card.cursor_pointer()
                                        .hover(move |style| style.bg(hover))
                                        .on_click(cx.listener(
                                            move |this, _: &ClickEvent, _, cx| {
                                                this.toggle_result(notice, thread_id, cx);
                                            },
                                        ))
                                })
                                .child(first)
                                .child(second),
                        )
                        .child(body),
                )
                .into_any_element(),
        )
    }

    /// How `task` had ended when the notice at `notice` told this thread, as the notice says:
    /// one sent more work since runs again, or ended otherwise, and its row there still says
    /// how it ended then. A notice that doesn't say goes by how it ended last.
    fn notice_end(&self, notice: usize, task: ThreadId, cx: &App) -> Option<TaskEnd> {
        let announced = match self.thread.read(cx).entries().get(notice) {
            Some(Entry::UserMessage(text)) => projects::announced_end(text, task),
            _ => None,
        };
        announced.or_else(|| {
            let outcome = self
                .store
                .read(cx)
                .thread(task)?
                .task
                .as_ref()?
                .outcome
                .as_ref()?;
            Some(outcome.end)
        })
    }

    fn toggle_result(&mut self, notice: usize, task: ThreadId, cx: &mut Context<Self>) {
        self.hold_scroll_for_toggle();
        let closing = self.opened_results.remove(&(notice, task));
        if !closing {
            self.opened_results.insert((notice, task));
        }
        self.note_toggle(result_motion_key(notice, task), closing, Some(notice), cx);
        self.remeasure_entry(notice);
        cx.notify();
    }

    /// The parent's work that its subthreads keep going (`design/subthreads-3/decisions.md`,
    /// topic 1 B): since when it's been at it, from the start of the turn that started them
    /// until the turn that takes the last result ends, and how many are still at work, queued
    /// ones too. `None` when it has started none since it was last idle.
    pub(super) fn subthreads_at_work(&self, cx: &App) -> Option<(SystemTime, usize)> {
        let store = self.store.read(cx);
        let subthreads: Vec<&projects::Thread> = store
            .subthreads(self.thread_id)
            .into_iter()
            .filter(|thread| {
                thread
                    .task
                    .as_ref()
                    .is_some_and(|task| !task.is_agents_own())
            })
            .collect();
        let running: Vec<&projects::Thread> = subthreads
            .iter()
            .copied()
            .filter(|thread| {
                thread
                    .task
                    .as_ref()
                    .is_some_and(|task| task.outcome.is_none())
            })
            .collect();
        let since = store
            .busy_since(self.thread_id)
            .or_else(|| running.iter().filter_map(|thread| thread.created_at).min())?;
        let started_any = subthreads
            .iter()
            .any(|thread| thread.created_at.is_some_and(|created| created >= since));
        // Once the turn that took the last result has ended, its subthreads' work is over,
        // though the thread may stay busy, waiting on a command it left running.
        let in_turn = self.thread.read(cx).is_working();
        (!running.is_empty() || (started_any && in_turn)).then_some((since, running.len()))
    }
}

/// Names a result's opening and closing ([`AgentView::note_toggle`]).
fn result_motion_key(notice: usize, task: ThreadId) -> SharedString {
    format!("task-result-{notice}-{}", task.0).into()
}
