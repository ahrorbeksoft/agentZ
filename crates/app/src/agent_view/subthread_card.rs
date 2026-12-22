//! The card of the subthreads a thread started together, agentZ's and the agent's own subagents
//! alike (`design/small-and-wide`, topics 38 A and 40 A): a line each, in the order they
//! started, for good, which says what it does now and then what came of it. A question or an
//! approval is answered in its line.

use std::ops::Range;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{Entry, PermissionRequest, ToolCall};
use gpui::{AnyElement, App, ClickEvent, Context, Entity, HighlightStyle, StyledText};
use projects::ThreadId;
use ui::{ContextMenu, PopoverMenu, Tooltip, prelude::*};

use crate::controls::{ActionButton, ActionSize, ActionStyle};
use crate::elicitation_card::ElicitationCard;
use crate::sidebar::{SUBTHREADS_INITIAL_COUNT, SUBTHREADS_PAGE_COUNT};
use crate::subthread_rows::{result_line, thread_agent_icon, wants_other_place};
use crate::subthread_state::{
    RowWord, SubthreadMark, SubthreadState, render_state_counts, state_time,
};
use crate::thread_entity::AgentThread;
use crate::tool_calls::{self, LabelPart};

use super::format::{diff_stat, format_duration, one_line};
use super::thread_panel::ChangeStat;
use super::tool_call::command_text;
use super::{AgentView, AllowOnce, RejectOnce};

/// The card's rows, and its header.
const ROW_HEIGHT: f32 = 36.;
const HEADER_HEIGHT: f32 = 32.;
const TITLE_SIZE: f32 = 13.;
/// The card's corners inside its border, for what is filled up to them: nothing clips it.
const INNER_RADIUS: Pixels = px(7.);
/// In a conversation narrower than this, what a subthread asks is under its title, or its
/// answers would leave no room to read it.
const NARROW_WIDTH: Pixels = px(600.);

/// A subthread's line in the card.
struct StartedRow {
    id: ThreadId,
    state: SubthreadState,
    title: SharedString,
    logo: Icon,
    is_agents_own: bool,
    word: RowWord,
    changes: Option<ChangeStat>,
    can_stop: bool,
    /// Its model and branch, as the title's tooltip.
    about: Option<SharedString>,
    line: Vec<LinePart>,
    ask: Option<Ask>,
}

/// A piece of a line: plain, or a command or path in the code font.
struct LinePart {
    text: SharedString,
    is_code: bool,
}

/// What a line's buttons answer.
enum Ask {
    /// The request, asked in `thread`: the subthread's own, or this one for one of its agent's
    /// subagents.
    Permission {
        thread: Entity<AgentThread>,
        request: PermissionRequest,
    },
    /// Its agent's question, whose card opens under the line.
    Question(Entity<ElicitationCard>),
}

impl LinePart {
    fn plain(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            is_code: false,
        }
    }

    fn code(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            is_code: true,
        }
    }
}

impl AgentView {
    /// The subthreads of the calls in `batch`, by each call's entry: one started again by a
    /// later call there has one row.
    fn batch_subthreads(&self, batch: Range<usize>) -> Vec<(usize, ThreadId)> {
        let mut subthreads: Vec<(usize, ThreadId)> = Vec::new();
        for (entry, started) in self.delegated_subthreads.range(batch) {
            for thread_id in started {
                match subthreads.iter_mut().find(|(_, id)| id == thread_id) {
                    // The later call says how its last run went.
                    Some(row) => row.0 = *entry,
                    None => subthreads.push((*entry, *thread_id)),
                }
            }
        }
        subthreads
    }

    /// Whether the calls in `batch` have a card: this machine knows one of their subthreads,
    /// or a call is the agent's own subagent, which tells enough by itself.
    pub(super) fn has_subthread_card(&self, batch: Range<usize>, cx: &App) -> bool {
        let store = self.store.read(cx);
        self.batch_subthreads(batch)
            .into_iter()
            .any(|(entry, thread_id)| {
                store.thread(thread_id).is_some() || self.subagent_call(entry, cx).is_some()
            })
    }

    /// The entry whose card has the subthread's row, the last if it was started again.
    pub(super) fn subthread_card_entry(&self, thread_id: ThreadId, cx: &App) -> Option<usize> {
        let entry = self
            .delegated_subthreads
            .iter()
            .rev()
            .find(|(_, started)| started.contains(&thread_id))
            .map(|(entry, _)| *entry)?;
        let batch = self.delegation_batch(entry, cx)?;
        let start = batch.start;
        self.has_subthread_card(batch, cx).then_some(start)
    }

    /// The entry whose card has the line of one of the agent's own subagents, by its call.
    pub(super) fn subagent_card_entry(&self, call: &acp::ToolCallId, cx: &App) -> Option<usize> {
        let subthread =
            self.thread
                .read(cx)
                .entries()
                .iter()
                .rev()
                .find_map(|entry| match entry {
                    Entry::ToolCall(tool_call) if &tool_call.id == call => tool_call.subthread,
                    _ => None,
                })?;
        self.subthread_card_entry(subthread, cx)
    }

    /// The call at `entry` that is one of the agent's own subagents.
    fn subagent_call<'a>(&self, entry: usize, cx: &'a App) -> Option<&'a ToolCall> {
        match self.thread.read(cx).entries().get(entry)? {
            Entry::ToolCall(tool_call) if tool_calls::is_subagent(tool_call) => Some(tool_call),
            _ => None,
        }
    }

    /// The card, drawn at its first call: how many there are and how they stand, then a line
    /// each.
    pub(super) fn render_subthread_card(
        &self,
        batch: Range<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let start = batch.start;
        let rows: Vec<StartedRow> = self
            .batch_subthreads(batch)
            .into_iter()
            .filter_map(|(entry, thread_id)| self.started_row(start, entry, thread_id, cx))
            .collect();
        let count_of = |state: SubthreadState| {
            let count = rows.iter().filter(|row| row.state == state).count();
            (count, state)
        };
        let counts = [
            count_of(SubthreadState::NeedsYou),
            count_of(SubthreadState::Working),
            count_of(SubthreadState::Queued),
            count_of(SubthreadState::Done),
            count_of(SubthreadState::Failed),
            count_of(SubthreadState::Stopped),
        ];
        let title = if rows.len() == 1 {
            "1 subthread".to_string()
        } else {
            format!("{} subthreads", rows.len())
        };
        let colors = cx.theme().colors();
        let (border, panel, background, hover) = (
            colors.border,
            colors.panel_background,
            colors.editor_background,
            colors.ghost_element_hover,
        );
        // One that waits for the user is never behind "Show more".
        let last_waiting = rows
            .iter()
            .rposition(|row| row.state == SubthreadState::NeedsYou)
            .map_or(0, |place| place + 1);
        let shown = self
            .shown_subthreads
            .get(&start)
            .copied()
            .unwrap_or(SUBTHREADS_INITIAL_COUNT)
            .max(last_waiting);
        let count = rows.len();
        let hidden = count.saturating_sub(shown);
        let rows: Vec<AnyElement> = rows
            .into_iter()
            .take(shown)
            .enumerate()
            .map(|(place, row)| {
                let is_last = hidden == 0 && place + 1 == count;
                self.render_started_subthread(start, row, is_last, cx)
            })
            .collect();
        let show_more = (hidden > 0).then(|| {
            h_flex()
                .id(("subthread-batch-show-more", start))
                .debug_selector(move || format!("subthread-batch-show-more-{start}"))
                .h(px(28.))
                .px_3()
                .gap_2()
                .border_t_1()
                .border_color(border)
                .rounded_b(INNER_RADIUS)
                .cursor_pointer()
                .hover(|style| style.bg(hover))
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
                    this.show_more_subthreads(start, cx)
                }))
        });
        v_flex()
            .px_5()
            .py_1()
            .child(
                v_flex()
                    .debug_selector(move || format!("subthread-batch-{start}"))
                    .rounded_lg()
                    .border_1()
                    .border_color(border)
                    .bg(background)
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .debug_selector(move || format!("subthread-batch-header-{start}"))
                            .h(px(HEADER_HEIGHT))
                            .px_3()
                            .gap_2()
                            .bg(panel)
                            .rounded_t(INNER_RADIUS)
                            .child(
                                Label::new(title)
                                    .size(LabelSize::Custom(rems_from_px(TITLE_SIZE)))
                                    .weight(gpui::FontWeight::MEDIUM)
                                    .single_line(),
                            )
                            .child(div().flex_1())
                            .child(render_state_counts(&counts)),
                    )
                    .children(rows)
                    .children(show_more),
            )
            .into_any_element()
    }

    /// 12 more of the rows in the card, or of the results, whose entry is `entry`.
    pub(super) fn show_more_subthreads(&mut self, entry: usize, cx: &mut Context<Self>) {
        *self
            .shown_subthreads
            .entry(entry)
            .or_insert(SUBTHREADS_INITIAL_COUNT) += SUBTHREADS_PAGE_COUNT;
        self.remeasure_entry(entry);
        cx.notify();
    }

    /// The line of the subthread the call at `entry` started, in the card at `start`: as its
    /// thread stands now, or for one of the agent's own subagents this machine has no thread
    /// of, or whose later run has a card of its own, as its call tells.
    fn started_row(
        &self,
        start: usize,
        entry: usize,
        thread_id: ThreadId,
        cx: &App,
    ) -> Option<StartedRow> {
        let store = self.store.read(cx);
        let call = self.subagent_call(entry, cx);
        let thread = store
            .thread(thread_id)
            .filter(|thread| thread.task.is_some());
        let asks_here = self.subthread_card_entry(thread_id, cx) == Some(start);
        let Some(thread) = thread.filter(|_| call.is_none() || asks_here) else {
            let call = call?;
            let state = match call.status {
                acp::ToolCallStatus::Completed => SubthreadState::Done,
                acp::ToolCallStatus::Failed => SubthreadState::Failed,
                _ => SubthreadState::Working,
            };
            return Some(StartedRow {
                id: thread_id,
                state,
                title: one_line(&call.title).into(),
                logo: self.agent_icon(Color::Muted, cx),
                is_agents_own: true,
                word: state.row_word(state.word(), call.duration.map(format_duration)),
                changes: None,
                can_stop: false,
                about: None,
                line: first_line(&call.text).into_iter().collect(),
                ask: None,
            });
        };
        let task = thread.task.as_ref()?;
        let mut state = SubthreadState::of(store, thread)?;
        let ask = asks_here
            .then(|| self.subthread_ask(thread_id, call, cx))
            .flatten();
        if ask.is_some() {
            state = SubthreadState::NeedsYou;
        }
        let is_agents_own = task.is_agents_own();
        let line = match (&ask, state) {
            (Some(ask), _) => self.asked_line(thread_id, ask, cx),
            (None, SubthreadState::NeedsYou) => {
                vec![LinePart::plain(
                    if store.is_thread_asking_for_secret(thread_id) {
                        "Asks for a secret"
                    } else {
                        "Waits for your answer"
                    },
                )]
            }
            (None, SubthreadState::Working) => self.working_line(thread_id, cx),
            (None, SubthreadState::Queued) => {
                vec![LinePart::plain("Starts when another ends")]
            }
            (None, _) => result_line(task)
                .map(LinePart::plain)
                .or_else(|| first_line(&call?.text))
                .into_iter()
                .collect(),
        };
        let branch = store
            .thread_workspace(thread_id)
            .and_then(|workspace| workspace.branch.clone());
        let about: Vec<String> = thread.model.clone().into_iter().chain(branch).collect();
        Some(StartedRow {
            id: thread_id,
            state,
            title: thread.title.clone().into(),
            logo: thread_agent_icon(thread, cx),
            is_agents_own,
            word: state.row_word(
                state.words(thread),
                state_time(state, thread).map(format_duration),
            ),
            // The agent's own subagents change files in its thread, which counts them.
            changes: self
                .subthread_changes
                .get(&thread_id)
                .copied()
                .or_else(|| task.changes.map(ChangeStat::of_task))
                .filter(|changes| changes.files > 0 && !is_agents_own),
            // A queued one has nothing to stop yet.
            can_stop: task.can_stop() && !task.is_queued(),
            about: (!about.is_empty()).then(|| about.join(" · ").into()),
            line,
            ask,
        })
    }

    /// The first thing the subthread waits for the user to answer: a permission, or its
    /// agent's question. One of the agent's own subagents asks in this thread, at its call.
    fn subthread_ask(&self, thread_id: ThreadId, call: Option<&ToolCall>, cx: &App) -> Option<Ask> {
        if let Some(call) = call {
            let request = self.thread.read(cx).subagent_permission_request(&call.id)?;
            return Some(Ask::Permission {
                thread: self.thread.clone(),
                request: request.clone(),
            });
        }
        if let Some((thread, _)) = self.blocked_subthreads.get(&thread_id)
            && let Some(request) = thread.read(cx).state.permission_requests.first()
        {
            return Some(Ask::Permission {
                thread: thread.clone(),
                request: request.clone(),
            });
        }
        self.subthread_question(thread_id, cx).map(Ask::Question)
    }

    /// "Wants to run `npm audit`", or its agent's question.
    fn asked_line(&self, thread_id: ThreadId, ask: &Ask, cx: &App) -> Vec<LinePart> {
        match ask {
            Ask::Permission { thread, request } => {
                // One of the agent's own subagents' steps is in its thread, not the one asking.
                let steps = match self.subagent_threads.get(&thread_id) {
                    Some((steps, _)) => steps.read(cx),
                    None => thread.read(cx),
                };
                let tool_call = steps.entries().iter().rev().find_map(|entry| match entry {
                    Entry::ToolCall(tool_call) if tool_call.id == request.tool_call_id => {
                        Some(tool_call)
                    }
                    _ => None,
                });
                wanted_line(tool_call, &request.title)
            }
            Ask::Question(card) => vec![LinePart::plain(card.read(cx).asked())],
        }
    }

    /// What a subthread at work does now: the step it's on, or its agent's last line.
    fn working_line(&self, thread_id: ThreadId, cx: &App) -> Vec<LinePart> {
        let Some((thread, _)) = self.subagent_threads.get(&thread_id) else {
            return Vec::new();
        };
        let entries = thread.read(cx).entries();
        let latest = entries.iter().rev().find_map(|entry| match entry {
            Entry::ToolCall(step) => Some(Some(step)),
            Entry::AgentMessage(text) if !text.trim().is_empty() => Some(None),
            _ => None,
        });
        match latest {
            Some(Some(step)) => {
                let line = self.subthread_step_line(thread_id, step, cx);
                line.parts
                    .into_iter()
                    .map(|part| match part {
                        LabelPart::Code(text) => LinePart::code(one_line(&text)),
                        LabelPart::Words(text) | LabelPart::Name(text) | LabelPart::Title(text) => {
                            LinePart::plain(one_line(&text))
                        }
                    })
                    .collect()
            }
            Some(None) => crate::subthread_rows::latest_line(entries)
                .map(LinePart::plain)
                .into_iter()
                .collect(),
            None => Vec::new(),
        }
    }

    /// A line of the card: its mark, title and what it does now, and at the right the lines it
    /// changed and its time, which give way to Stop and Open under the pointer. One that asks
    /// has its answers there. A click opens it where the layout mode says, ⌘-click
    /// or a middle click in the thread's place.
    fn render_started_subthread(
        &self,
        start: usize,
        row: StartedRow,
        is_last: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let StartedRow {
            id: thread_id,
            state,
            title,
            logo,
            is_agents_own,
            word,
            changes,
            can_stop,
            about,
            line,
            ask,
        } = row;
        let id = thread_id.0 as usize;
        let colors = cx.theme().colors();
        let (border, background, hover) = (
            colors.border,
            colors.editor_background,
            colors.ghost_element_hover,
        );
        let group: SharedString = format!("subthread-batch-row-{start}-{id}").into();
        let open_question = match &ask {
            Some(Ask::Question(card)) if self.answering_subthreads.contains(&thread_id) => {
                Some(card.clone())
            }
            _ => None,
        };
        let kind = if is_agents_own {
            "Subagent"
        } else {
            "Subthread"
        };
        let stop = can_stop.then(|| {
            div()
                .debug_selector(move || format!("subthread-batch-stop-{id}"))
                .child(
                    IconButton::new(("subthread-batch-stop", id), IconName::Stop)
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Error)
                        .tooltip(Tooltip::text(format!("Stop {kind}")))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            // The row behind it opens it on a click.
                            cx.stop_propagation();
                            this.stop_subthread(thread_id, cx);
                        })),
                )
        });
        let is_stacked = ask.is_some() && self.conversation_width < NARROW_WIDTH;
        let has_answers =
            ask.is_some() && !self.is_phone() || matches!(&ask, Some(Ask::Question(_)));
        let end = if has_answers && let Some(ask) = ask {
            self.render_answers(start, thread_id, ask, cx)
        } else {
            let word_selector = format!("subthread-batch-ran-{id}");
            let rest = h_flex()
                .flex_none()
                .gap_2()
                .children(changes.map(|changes| {
                    div()
                        .debug_selector(move || format!("subthread-batch-changes-{id}"))
                        .child(diff_stat(changes.additions, changes.deletions))
                }))
                .child(
                    div()
                        .debug_selector(move || word_selector)
                        .child(word.render()),
                );
            // A finger has no pointer to rest on the row: Stop stays in view there, and a tap
            // opens it.
            if self.is_touch() {
                h_flex()
                    .flex_none()
                    .gap_2()
                    .child(rest)
                    .children(stop)
                    .into_any_element()
            } else {
                h_flex()
                    .flex_none()
                    .child(
                        div()
                            .group_hover(group.clone(), |style| style.invisible())
                            .child(rest),
                    )
                    .child(
                        // Over the end of the line, so nothing in it moves.
                        h_flex()
                            .absolute()
                            .right_0()
                            .top_0()
                            .h_full()
                            .pl_2()
                            .pr_3()
                            .gap_1()
                            .bg(background.blend(hover))
                            .visible_on_hover(group.clone())
                            .children(stop)
                            .child(self.render_open_subthread(
                                format!("subthread-batch-open-{id}"),
                                thread_id,
                                cx,
                            )),
                    )
                    .into_any_element()
            }
        };
        let line_color = if state == SubthreadState::Failed {
            Color::Error
        } else {
            Color::Placeholder
        };
        let title = div()
            .id(("subthread-batch-title", id))
            .debug_selector(move || format!("subthread-batch-title-{id}"))
            .min_w_0()
            .child(
                Label::new(title)
                    .size(LabelSize::Custom(rems_from_px(TITLE_SIZE)))
                    .weight(gpui::FontWeight::MEDIUM)
                    .truncate(),
            )
            .when_some(about, |title, about| title.tooltip(Tooltip::text(about)));
        let kind_mark = is_agents_own.then(|| {
            div()
                .debug_selector(move || format!("subthread-batch-subagent-{id}"))
                .flex_none()
                .child(
                    Label::new("Subagent")
                        .size(LabelSize::XSmall)
                        .color(Color::Placeholder),
                )
        });
        // Cut short, what it asks for is read whole in a tooltip.
        let line = render_line(id, line, line_color, has_answers, cx);
        let line = h_flex()
            .debug_selector(move || format!("subthread-batch-row-{id}"))
            .id(("subthread-batch-row", id))
            .group(group.clone())
            .relative()
            .min_h(px(ROW_HEIGHT))
            .px_3()
            .gap(px(9.))
            .cursor_pointer()
            .when(is_last && open_question.is_none(), |row| {
                row.rounded_b(INNER_RADIUS)
            })
            .hover(move |style| style.bg(hover))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                let other_place = wants_other_place(event, cx);
                this.open_subthread(thread_id, other_place, cx);
            }))
            .on_aux_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.is_middle_click() {
                    this.open_subthread(thread_id, true, cx);
                }
            }))
            .child(SubthreadMark::new(state, logo, background).hovered(group, hover))
            .map(|row| {
                if is_stacked {
                    row.child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            // The two lines are no taller than the one of a wide row.
                            .line_height(px(18.))
                            .child(h_flex().gap(px(9.)).child(title).children(kind_mark))
                            .child(h_flex().child(line)),
                    )
                } else {
                    row.child(title).children(kind_mark).child(line)
                }
            })
            .child(end);
        v_flex()
            .border_t_1()
            .border_color(border)
            .child(line)
            .children(open_question.map(|card| {
                div()
                    .debug_selector(move || format!("subthread-batch-question-{id}"))
                    .px_3()
                    .pb_3()
                    .child(card)
            }))
            .into_any_element()
    }

    /// Open, which a click takes where the layout mode says.
    pub(super) fn render_open_subthread(
        &self,
        selector: String,
        thread_id: ThreadId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex_none()
            .debug_selector({
                let selector = selector.clone();
                move || selector
            })
            .child(
                Button::new(gpui::ElementId::Name(selector.into()), "Open")
                    .label_size(LabelSize::Small)
                    .color(Color::Accent)
                    .end_icon(
                        Icon::new(IconName::ArrowUpRight)
                            .size(IconSize::XSmall)
                            .color(Color::Accent),
                    )
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        // What's behind it opens and closes on a click.
                        cx.stop_propagation();
                        let other_place = wants_other_place(event, cx);
                        this.open_subthread(thread_id, other_place, cx);
                    })),
            )
            .into_any_element()
    }

    /// A line's answers: Allow Once and Deny, with the request's other choices in a menu, or
    /// Answer, which opens the question under the line.
    fn render_answers(
        &self,
        start: usize,
        thread_id: ThreadId,
        ask: Ask,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = thread_id.0 as usize;
        let answers = h_flex()
            .debug_selector(move || format!("subthread-batch-answers-{id}"))
            .flex_none()
            .gap_1p5();
        let (thread, request) = match ask {
            Ask::Question(_) => {
                let is_open = self.answering_subthreads.contains(&thread_id);
                return answers
                    .child(
                        div()
                            .debug_selector(move || format!("subthread-batch-answer-{id}"))
                            .child(
                                ActionButton::new(
                                    ("subthread-batch-answer", id),
                                    if is_open { "Close" } else { "Answer" },
                                )
                                .size(ActionSize::Small)
                                .style(if is_open {
                                    ActionStyle::Outline
                                } else {
                                    ActionStyle::Primary
                                })
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.toggle_subthread_question(start, thread_id, cx);
                                    },
                                )),
                            ),
                    )
                    .into_any_element();
            }
            Ask::Permission { thread, request } => (thread, request),
        };
        let shows_keys =
            self.first_permission_request(cx)
                .is_some_and(|(first_thread, first_request)| {
                    first_thread == thread && first_request == request.tool_call_id
                });
        let place_of = |kind: acp::PermissionOptionKind| {
            request
                .options
                .iter()
                .position(|option| option.kind == kind)
        };
        let allow = place_of(acp::PermissionOptionKind::AllowOnce);
        let deny = place_of(acp::PermissionOptionKind::RejectOnce);
        // Without either, its first two choices by their names.
        let direct: Vec<(usize, SharedString, ActionStyle)> = if allow.is_none() && deny.is_none() {
            request
                .options
                .iter()
                .take(2)
                .enumerate()
                .map(|(place, option)| {
                    let style = if place == 0 {
                        ActionStyle::Primary
                    } else {
                        ActionStyle::Outline
                    };
                    (place, option.name.clone().into(), style)
                })
                .collect()
        } else {
            allow
                .map(|place| (place, "Allow Once".into(), ActionStyle::Primary))
                .into_iter()
                .chain(deny.map(|place| (place, "Deny".into(), ActionStyle::Outline)))
                .collect()
        };
        let others: Vec<(acp::PermissionOptionId, SharedString)> = request
            .options
            .iter()
            .enumerate()
            .filter(|(place, _)| !direct.iter().any(|(shown, _, _)| shown == place))
            .map(|(_, option)| (option.id.clone(), option.name.clone().into()))
            .collect();
        let view = cx.entity().downgrade();
        let choose = move |option_id: acp::PermissionOptionId, cx: &mut App| {
            view.update(cx, |this, cx| {
                this.answer_permission(&thread, &request.tool_call_id, option_id, cx)
            })
            .ok();
        };
        let focus_handle = self.focus_handle.clone();
        let buttons: Vec<AnyElement> = direct
            .into_iter()
            .map(|(place, label, style)| {
                let option = &request.options[place];
                let option_id = option.id.clone();
                let name: SharedString = option.name.clone().into();
                let kind = option.kind;
                let choose = choose.clone();
                let focus_handle = focus_handle.clone();
                let button =
                    ActionButton::new(("subthread-batch-choice", id * 8 + place.min(7)), label)
                        .size(ActionSize::Small)
                        .style(style)
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            choose(option_id.clone(), cx);
                        });
                div()
                    .id(("subthread-batch-choice-about", id * 8 + place.min(7)))
                    .debug_selector(move || format!("subthread-batch-{kind:?}-{id}"))
                    .child(button)
                    .tooltip(move |_, cx| match kind {
                        acp::PermissionOptionKind::AllowOnce if shows_keys => {
                            Tooltip::for_action_in(name.clone(), &AllowOnce, &focus_handle, cx)
                        }
                        acp::PermissionOptionKind::RejectOnce if shows_keys => {
                            Tooltip::for_action_in(name.clone(), &RejectOnce, &focus_handle, cx)
                        }
                        _ => Tooltip::simple(name.clone(), cx),
                    })
                    .into_any_element()
            })
            .collect();
        let menu = (!others.is_empty()).then(|| {
            div()
                .debug_selector(move || format!("subthread-batch-more-answers-{id}"))
                // The menu's button is over the row, which opens the subthread on a click.
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    PopoverMenu::new(("subthread-batch-more-answers", id))
                        .trigger_with_tooltip(
                            IconButton::new(
                                ("subthread-batch-more-button", id),
                                IconName::Ellipsis,
                            )
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Muted),
                            Tooltip::text("More Answers"),
                        )
                        .anchor(gpui::Anchor::TopRight)
                        .menu(move |window, cx| {
                            let others = others.clone();
                            let choose = choose.clone();
                            Some(ContextMenu::build(window, cx, move |menu, _, _| {
                                others.iter().fold(menu, |menu, (option_id, name)| {
                                    let option_id = option_id.clone();
                                    let choose = choose.clone();
                                    menu.entry(name.clone(), None, move |_, cx| {
                                        choose(option_id.clone(), cx)
                                    })
                                })
                            }))
                        }),
                )
        });
        answers.children(buttons).children(menu).into_any_element()
    }

    /// Answer, in the line of a subthread that asks a question: its card opens under the line,
    /// or closes.
    fn toggle_subthread_question(
        &mut self,
        start: usize,
        thread_id: ThreadId,
        cx: &mut Context<Self>,
    ) {
        self.hold_scroll_for_toggle();
        if !self.answering_subthreads.remove(&thread_id) {
            self.answering_subthreads.insert(thread_id);
        }
        self.remeasure_entry(start);
        cx.notify();
    }
}

/// What a line says, cut short where it ends, and whole in a tooltip if `has_tooltip`.
fn render_line(
    id: usize,
    parts: Vec<LinePart>,
    color: Color,
    has_tooltip: bool,
    cx: &App,
) -> impl IntoElement {
    let mut text = String::new();
    let mut code = Vec::new();
    // All between the commands, spaces too: a font goes to a whole run of the text or none.
    let mut words = Vec::new();
    let mut words_start = 0;
    for part in parts {
        if !text.is_empty() {
            text.push(' ');
        }
        let start = text.len();
        text.push_str(&part.text);
        if part.is_code {
            if words_start < start {
                words.push(words_start..start);
            }
            words_start = text.len();
            code.push(start..text.len());
        }
    }
    if words_start < text.len() {
        words.push(words_start..text.len());
    }
    let has_code = !code.is_empty();
    let code_style = HighlightStyle::color(cx.theme().colors().text_muted);
    let words_font = theme::theme_settings(cx).ui_font(cx).family.clone();
    let text = SharedString::from(text);
    div()
        .id(("subthread-batch-line", id))
        .when(!text.is_empty(), |line| {
            line.debug_selector(move || format!("subthread-batch-line-{id}"))
        })
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(rems_from_px(12_f32))
        .line_height(px(17.))
        .text_color(color.color(cx))
        .when(has_tooltip && !text.is_empty(), |line| {
            line.tooltip(Tooltip::text(text.clone()))
        })
        // One text, so that it's cut short once, at its end. Where to is measured in the
        // line's own font: a command's, the wider, or its end would be past the line's.
        .when(has_code, |line| line.font_buffer(cx))
        .child(
            StyledText::new(text)
                .with_highlights(code.into_iter().map(|range| (range, code_style)))
                .with_font_family_overrides(
                    words.into_iter().map(|range| (range, words_font.clone())),
                ),
        )
}

/// "Wants to run `npm audit`", "Wants to edit .env": the call a request asks for, or its title.
fn wanted_line(tool_call: Option<&ToolCall>, title: &str) -> Vec<LinePart> {
    // An MCP server's tool that its agent reports as a command is named by the request's title.
    if let Some(tool_call) = tool_call.filter(|tool_call| {
        tool_call.kind == acp::ToolKind::Execute && !crate::tool_calls::is_mcp_command(tool_call)
    }) {
        let command = one_line(&command_text(tool_call));
        let command = command
            .strip_prefix("Run ")
            .or_else(|| command.strip_prefix("Running "))
            .unwrap_or(&command)
            .trim_matches('`')
            .to_string();
        return vec![LinePart::plain("Wants to run"), LinePart::code(command)];
    }
    let title = one_line(title);
    // An agent titles a step by what it does: "Edit .env" is wanted as "edit .env".
    let verb = title.split_once(' ').filter(|(verb, _)| {
        matches!(
            *verb,
            "Edit"
                | "Write"
                | "Read"
                | "Delete"
                | "Move"
                | "Create"
                | "Run"
                | "Fetch"
                | "Search"
                | "Open"
                | "Use"
                | "Update"
        )
    });
    match verb {
        Some((verb, what)) => vec![
            LinePart::plain(format!("Wants to {}", verb.to_lowercase())),
            LinePart::code(what.trim_matches('`').to_string()),
        ],
        None => vec![LinePart::plain("Wants to:"), LinePart::code(title)],
    }
}

/// The first line of a finished subagent's report.
fn first_line(report: &[String]) -> Option<LinePart> {
    let text = crate::markdown_text::markdown_text(report.first()?);
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| LinePart::plain(line.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(parts: Vec<LinePart>) -> Vec<(String, bool)> {
        parts
            .into_iter()
            .map(|part| (part.text.to_string(), part.is_code))
            .collect()
    }

    #[test]
    fn a_request_says_what_it_wants() {
        let command = ToolCall::new(
            acp::ToolCallId::new("1"),
            "`npm audit --omit=dev`".into(),
            acp::ToolKind::Execute,
            acp::ToolCallStatus::Pending,
        );
        assert_eq!(
            words(wanted_line(Some(&command), "anything")),
            [
                ("Wants to run".to_string(), false),
                ("npm audit --omit=dev".to_string(), true)
            ]
        );
        assert_eq!(
            words(wanted_line(None, "Edit .env")),
            [
                ("Wants to edit".to_string(), false),
                (".env".to_string(), true)
            ]
        );
        assert_eq!(
            words(wanted_line(None, "mcp__github__create_issue")),
            [
                ("Wants to:".to_string(), false),
                ("mcp__github__create_issue".to_string(), true)
            ]
        );
    }
}
