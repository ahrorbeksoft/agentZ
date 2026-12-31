//! The card of the subthreads a thread started together, agentZ's and the agent's own subagents
//! alike (`design/small-and-wide`, topics 38 A and 40 A): a line each, in the order they
//! started, for good, which says what it does now and then what came of it, or what it needs
//! from the user, which is asked and answered at the conversation's end
//! (`subthread_requests.rs`).

use std::ops::Range;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{Entry, ToolCall};
use gpui::{AnyElement, App, ClickEvent, Context, HighlightStyle, StyledText};
use projects::ThreadId;
use ui::{Tooltip, prelude::*};

use crate::controls::stop_icon_button;
use crate::show_more::show_more_parts;
use crate::sidebar::{SUBTHREADS_INITIAL_COUNT, SUBTHREADS_PAGE_COUNT};
use crate::subthread_rows::{result_line, thread_agent_icon, wants_other_place};
use crate::subthread_state::{
    RowWord, SubthreadMark, SubthreadState, render_state_counts, state_time,
};
use crate::times::format_duration;
use crate::tool_calls::{self, LabelPart};

use super::AgentView;
use super::format::{diff_stat, one_line};
use super::subthread_requests::requested_call;
use super::thread_panel::ChangeStat;
use super::tool_call::{command_text, is_plan};

/// The card's rows, and its header.
const ROW_HEIGHT: Rems = rems(2.25);
pub(super) const HEADER_HEIGHT: Rems = rems(2.);
pub(super) const TITLE_SIZE: f32 = 13.;
/// The card's corners inside its border, for what is filled up to them: nothing clips it.
pub(super) const INNER_RADIUS: Pixels = px(7.);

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
    line: StartedLine,
}

/// What a row says under its title. An agent's message or a report is read for it only as the
/// row is drawn, which one behind "Show more" isn't.
enum StartedLine {
    Known(Vec<LinePart>),
    /// The step it's on, or its agent's last line.
    Working,
    /// The first line of what came of it, or of what the call at this entry tells.
    Result(usize),
    /// Only as the call at this entry tells.
    CallResult(usize),
}

/// A piece of a line: plain, or a command or path in the code font.
pub(super) struct LinePart {
    text: SharedString,
    is_code: bool,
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
    fn subthread_card_entry(&self, thread_id: ThreadId, cx: &App) -> Option<usize> {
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
        let states: Vec<_> = rows.iter().map(|row| row.state).collect();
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
            .rposition(|row| row.state.needs_user())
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
                .h(rems(1.75))
                .px_3()
                .gap_2()
                .border_t_1()
                .border_color(border)
                .rounded_b(INNER_RADIUS)
                .cursor_pointer()
                .hover(|style| style.bg(hover))
                .children(show_more_parts(
                    hidden,
                    SUBTHREADS_PAGE_COUNT,
                    IconSize::XSmall,
                    LabelSize::Small,
                ))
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
                            .h(HEADER_HEIGHT)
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
                            .child(render_state_counts(&states)),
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
                acp::ToolCallStatus::Completed => SubthreadState::Completed,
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
                line: StartedLine::CallResult(entry),
            });
        };
        let task = thread.task.as_ref()?;
        let asked = asks_here
            .then(|| self.asked_line(thread_id, call, cx))
            .flatten();
        let (state, asked) = match asked {
            Some((state, line)) => (state, Some(line)),
            None => (SubthreadState::of(store, thread)?, None),
        };
        let is_agents_own = task.is_agents_own();
        let line = match (asked, state) {
            (Some(asked), _) => StartedLine::Known(asked),
            (None, SubthreadState::PendingApproval) => {
                StartedLine::Known(vec![LinePart::plain("Waits for your approval")])
            }
            (None, SubthreadState::AwaitingInput) => StartedLine::Known(vec![LinePart::plain(
                if store.is_thread_asking_for_secret(thread_id) {
                    "Asks for a secret"
                } else {
                    "Waits for your answer"
                },
            )]),
            (None, SubthreadState::Working) => StartedLine::Working,
            (None, _) => StartedLine::Result(entry),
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
            word: state.row_word(state.words(thread), state_time(state, thread, store)),
            // The agent's own subagents change files in its thread, which counts them.
            changes: self
                .subthread_changes
                .get(&thread_id)
                .copied()
                .or_else(|| task.changes.map(ChangeStat::of_task))
                .filter(|changes| changes.files > 0 && !is_agents_own),
            can_stop: task.can_stop(),
            about: (!about.is_empty()).then(|| about.join(" · ").into()),
            line,
        })
    }

    /// The line of one of a workflow's agents, in the workflow's card.
    pub(super) fn render_workflow_agent(
        &self,
        index: usize,
        thread_id: ThreadId,
        is_last: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let row = StartedRow {
            // The card says what they are.
            is_agents_own: false,
            ..self.started_row(index, index, thread_id, cx)?
        };
        Some(self.render_started_subthread(index, row, is_last, cx))
    }

    /// The line of a workflow's agent this machine has no thread of, as its agent told of it.
    pub(super) fn render_told_agent(
        &self,
        agent: &tool_calls::WorkflowAgent,
        state: SubthreadState,
        cx: &App,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let line = agent.now.clone().map(LinePart::plain);
        h_flex()
            .min_h(ROW_HEIGHT)
            .px_3()
            .gap(px(9.))
            .border_t_1()
            .border_color(colors.border)
            .child(SubthreadMark::new(
                state,
                self.agent_icon(Color::Muted, cx),
                colors.editor_background,
            ))
            .child(
                Label::new(agent.name.clone())
                    .size(LabelSize::Custom(rems_from_px(TITLE_SIZE)))
                    .weight(gpui::FontWeight::MEDIUM)
                    .truncate(),
            )
            .child(render_line(
                format!("workflow-told-{}", agent.name),
                line.into_iter().collect(),
                Color::Placeholder,
                false,
                cx,
            ))
            .child(
                state
                    .row_word(state.word(), agent.time.map(format_duration))
                    .render(),
            )
            .into_any_element()
    }

    /// The first thing the subthread waits for the user to answer, and how it stands by it:
    /// "Wants to run `npm audit`", or its agent's question. One of the agent's own subagents
    /// asks in this thread, at its call, for a step in its own.
    fn asked_line(
        &self,
        thread_id: ThreadId,
        call: Option<&ToolCall>,
        cx: &App,
    ) -> Option<(SubthreadState, Vec<LinePart>)> {
        let asking = self.asking_subthreads.get(&thread_id);
        let request = match call {
            Some(call) => self.thread.read(cx).subagent_permission_request(&call.id),
            None => asking?.thread().read(cx).state.permission_requests.first(),
        };
        let Some(request) = request else {
            let question = asking?.waiting_questions(cx).next()?;
            return Some((
                SubthreadState::AwaitingInput,
                vec![LinePart::plain(question.read(cx).asked())],
            ));
        };
        let tool_call = asking.and_then(|asking| requested_call(asking.thread().read(cx), request));
        Some((
            SubthreadState::PendingApproval,
            wanted_line(tool_call.map(|(_, tool_call)| tool_call), &request.title),
        ))
    }

    /// A row's line, read as it's drawn.
    fn started_line(&self, thread_id: ThreadId, line: StartedLine, cx: &App) -> Vec<LinePart> {
        let told = |entry| first_line(&self.subagent_call(entry, cx)?.text);
        match line {
            StartedLine::Known(line) => line,
            StartedLine::Working => self.working_line(thread_id, cx),
            StartedLine::Result(entry) => self
                .store
                .read(cx)
                .thread(thread_id)
                .and_then(|thread| result_line(thread.task.as_ref()?))
                .map(LinePart::plain)
                .or_else(|| told(entry))
                .into_iter()
                .collect(),
            StartedLine::CallResult(entry) => told(entry).into_iter().collect(),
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
    /// changed and its time, which give way to Stop and Open under the pointer. A click opens
    /// it where the shell opens things, ⌘-click or a middle click in the thread's place.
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
        } = row;
        let line = self.started_line(thread_id, line, cx);
        let id = thread_id.0 as usize;
        let colors = cx.theme().colors();
        let (border, background, hover) = (
            colors.border,
            colors.editor_background,
            colors.ghost_element_hover,
        );
        let group: SharedString = format!("subthread-batch-row-{start}-{id}").into();
        let kind = if is_agents_own {
            "Subagent"
        } else {
            "Subthread"
        };
        let stop = can_stop.then(|| {
            div()
                .debug_selector(move || format!("subthread-batch-stop-{id}"))
                .child(
                    stop_icon_button(("subthread-batch-stop", id), false)
                        .tooltip(Tooltip::text(format!("Stop {kind}")))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            // The row behind it opens it on a click.
                            cx.stop_propagation();
                            this.stop_subthread(thread_id, cx);
                        })),
                )
        });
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
        let end = if self.is_touch() {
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
        let line = render_line(
            format!("subthread-batch-line-{id}"),
            line,
            line_color,
            state.needs_user(),
            cx,
        );
        let row = h_flex()
            .debug_selector(move || format!("subthread-batch-row-{id}"))
            .id(("subthread-batch-row", id))
            .group(group.clone())
            .relative()
            .min_h(ROW_HEIGHT)
            .when(ui::utils::has_touch_sizes(cx), |row| {
                row.min_h(ui::utils::TOUCH_HEIGHT)
            })
            .px_3()
            .gap(px(9.))
            .cursor_pointer()
            .when(is_last, |row| row.rounded_b(INNER_RADIUS))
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
            .child(title)
            .children(kind_mark)
            .child(line)
            .child(end);
        div()
            .border_t_1()
            .border_color(border)
            .child(row)
            .into_any_element()
    }

    /// Open, which a click takes where the shell opens things.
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
                        // What's behind it opens it on a click too.
                        cx.stop_propagation();
                        let other_place = wants_other_place(event, cx);
                        this.open_subthread(thread_id, other_place, cx);
                    })),
            )
            .into_any_element()
    }
}

/// What a line says, cut short where it ends, and whole in a tooltip if `has_tooltip`.
pub(super) fn render_line(
    selector: String,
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
        .id(gpui::ElementId::Name(selector.clone().into()))
        .when(!text.is_empty(), |line| {
            line.debug_selector(move || selector)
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
pub(super) fn wanted_line(tool_call: Option<&ToolCall>, title: &str) -> Vec<LinePart> {
    // An agent titles it as its own question ("Ready to code?").
    if tool_call.is_some_and(is_plan) {
        return vec![LinePart::plain("Wants you to approve its plan")];
    }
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
    crate::markdown_text::first_line(report.first()?).map(LinePart::plain)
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
