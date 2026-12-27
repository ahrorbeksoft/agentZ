//! What the subthreads a thread started bring back, in its conversation, each a small quoted
//! card where the thread heard of it (`design/small-and-wide`, topic 39 B), and since when
//! its subthreads keep it at work.

use std::time::SystemTime;

use agentz_protocol::thread::Entry;
use gpui::{AnyElement, App, ClickEvent, Context, SharedString};
use projects::{TaskEnd, ThreadId};
use ui::prelude::*;

use crate::sidebar::{SUBTHREADS_INITIAL_COUNT, SUBTHREADS_PAGE_COUNT};
use crate::subthread_rows::{result_line, subthread_ran, thread_agent_icon, wants_other_place};
use crate::subthread_state::{SubthreadMark, SubthreadState};

use super::AgentView;
use super::format::format_duration;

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
    pub(super) fn render_task_results(&self, notice: usize, cx: &mut Context<Self>) -> AnyElement {
        let tasks = self.thread.read(cx).announced_tasks(notice).to_vec();
        let shown = self
            .shown_subthreads
            .get(&notice)
            .copied()
            .unwrap_or(SUBTHREADS_INITIAL_COUNT);
        let hidden = tasks.len().saturating_sub(shown);
        let cards: Vec<AnyElement> = tasks
            .iter()
            .take(shown)
            .filter_map(|task| self.render_task_result(notice, *task, cx))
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
    /// took, then one line of the result and Open. A click opens the subthread, whose last
    /// message is the whole of it, as a click on its line in the card does.
    fn render_task_result(
        &self,
        notice: usize,
        thread_id: ThreadId,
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
                    .child(
                        Label::new(line)
                            .size(LabelSize::Custom(rems_from_px(13_f32)))
                            .color(line_color)
                            .truncate(),
                    ),
            )
            .child(open);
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
                                .cursor_pointer()
                                .hover(move |style| style.bg(hover))
                                .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                                    let other_place = wants_other_place(event, cx);
                                    this.open_subthread(thread_id, other_place, cx);
                                }))
                                .on_aux_click(cx.listener(
                                    move |this, event: &ClickEvent, _, cx| {
                                        if event.is_middle_click() {
                                            this.open_subthread(thread_id, true, cx);
                                        }
                                    },
                                ))
                                .child(first)
                                .child(second),
                        ),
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
