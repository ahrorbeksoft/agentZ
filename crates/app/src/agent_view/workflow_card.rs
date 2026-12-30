//! The card of a workflow the agent runs (Claude's Workflow tool, "ultracode"), as the card of
//! subthreads is (`subthread_card.rs`) and with t3code's phases (`ThreadLineageWorkflowRow`): a
//! line for each of its agents, which says what it does now and opens its conversation, under
//! the phase it works in. A phase folds once all of its agents are done.

use std::rc::Rc;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::ToolCall;
use gpui::{AnyElement, App, ClickEvent, Context};
use projects::ThreadId;
use ui::{Tooltip, prelude::*};

use crate::controls::fold_arrow;
use crate::show_more::show_more_parts;
use crate::sidebar::{SUBTHREADS_INITIAL_COUNT, SUBTHREADS_PAGE_COUNT};
use crate::subthread_state::{SubthreadState, render_state_counts};
use crate::tool_calls::{Workflow, WorkflowPhase};

use super::AgentView;
use super::subthread_card::{HEADER_HEIGHT, INNER_RADIUS, TITLE_SIZE};

/// A workflow the agent ran: its script is read as its call changes, not as it's drawn.
pub(super) struct ShownWorkflow {
    pub call: acp::ToolCallId,
    pub workflow: Rc<Workflow>,
    /// Its agents', in the order they started.
    pub subthreads: Vec<ThreadId>,
}

/// How the user left a phase of a workflow's card.
#[derive(Clone, Copy, Default)]
pub(super) struct PhaseView {
    /// Opened or folded by hand, in place of by whether its agents work.
    is_open: Option<bool>,
    /// The rows it shows over the first ones.
    more: usize,
}

/// A phase's agents: their subthreads, or, on a machine or in a conversation that has none, as
/// the agent told of them.
struct PhaseRows {
    title: String,
    subthreads: Vec<ThreadId>,
    states: Vec<SubthreadState>,
    /// Its place in the workflow as it's told, for what it says of its agents.
    told: Option<usize>,
}

impl AgentView {
    /// The subthreads of the agents of the workflow `call` runs, in the order they started.
    pub(super) fn workflow_subthreads(&self, call: &acp::ToolCallId, cx: &App) -> Vec<ThreadId> {
        let store = self.store.read(cx);
        let mut subthreads: Vec<ThreadId> = store
            .subthreads(self.thread_id)
            .into_iter()
            .filter(|thread| {
                thread
                    .task
                    .as_ref()
                    .and_then(|task| task.workflow.as_ref())
                    .is_some_and(|workflow| *workflow.call == *call.0)
            })
            .map(|thread| thread.id)
            .collect();
        subthreads.sort();
        subthreads
    }

    fn workflow_phases(
        &self,
        index: usize,
        call: &ToolCall,
        workflow: &Workflow,
        cx: &App,
    ) -> Vec<PhaseRows> {
        let empty = |title: &str, told| PhaseRows {
            title: title.to_string(),
            subthreads: Vec::new(),
            states: Vec::new(),
            told,
        };
        let mut phases: Vec<PhaseRows> = workflow
            .phases
            .iter()
            .enumerate()
            .map(|(place, phase)| empty(&phase.title, Some(place)))
            .collect();
        let store = self.store.read(cx);
        let subthreads = self
            .workflows
            .get(&index)
            .map(|shown| shown.subthreads.as_slice())
            .unwrap_or_default();
        if subthreads.is_empty() {
            for (phase, told) in phases.iter_mut().zip(&workflow.phases) {
                phase.states = told
                    .agents
                    .iter()
                    .map(|agent| agent.state(call.is_running()))
                    .collect();
            }
        }
        for thread_id in subthreads {
            let Some(thread) = store.thread(*thread_id) else {
                continue;
            };
            let title = thread
                .task
                .as_ref()
                .and_then(|task| task.workflow.as_ref())
                .map_or("", |workflow| &workflow.phase);
            let place = match phases.iter().position(|phase| phase.title == title) {
                Some(place) => place,
                None => {
                    phases.push(empty(title, None));
                    phases.len() - 1
                }
            };
            phases[place].subthreads.push(*thread_id);
            phases[place]
                .states
                .extend(SubthreadState::of(store, thread));
        }
        // One that hasn't begun has nothing to show, as in t3code.
        phases.retain(|phase| !phase.states.is_empty());
        phases
    }

    pub(super) fn render_workflow_card(
        &self,
        index: usize,
        call: &ToolCall,
        workflow: &Workflow,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let phases = self.workflow_phases(index, call, workflow, cx);
        let states: Vec<_> = phases
            .iter()
            .flat_map(|phase| phase.states.iter().copied())
            .collect();
        let count = phases.len();
        let body: Vec<AnyElement> = phases
            .into_iter()
            .enumerate()
            .map(|(place, phase)| {
                self.render_workflow_phase(index, phase, workflow, place + 1 == count, cx)
            })
            .collect();
        let colors = cx.theme().colors();
        let (border, panel, background) = (
            colors.border,
            colors.panel_background,
            colors.editor_background,
        );
        let about = [workflow.description.clone(), workflow.used()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n");
        let end = if states.is_empty() {
            let word = match call.is_running() {
                true => "Starting…",
                false => "Started",
            };
            Label::new(word)
                .size(LabelSize::XSmall)
                .color(Color::Placeholder)
                .into_any_element()
        } else {
            render_state_counts(&states).into_any_element()
        };
        let header = h_flex()
            .id(("workflow-header", index))
            .debug_selector(move || format!("workflow-header-{index}"))
            .h(HEADER_HEIGHT)
            .px_3()
            .gap_2()
            .bg(panel)
            .map(|header| match body.is_empty() {
                true => header.rounded(INNER_RADIUS),
                false => header.rounded_t(INNER_RADIUS),
            })
            .child(
                Icon::new(IconName::Network)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(
                div().flex_none().child(
                    Label::new(workflow.title())
                        .size(LabelSize::Custom(rems_from_px(TITLE_SIZE)))
                        .weight(gpui::FontWeight::MEDIUM)
                        .single_line(),
                ),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .children(workflow.description.clone().map(|description| {
                        Label::new(description)
                            .size(LabelSize::Small)
                            .color(Color::Placeholder)
                            .truncate()
                    })),
            )
            .child(end)
            .when(!about.is_empty(), |header| {
                header.tooltip(Tooltip::text(about))
            });
        v_flex()
            .px_5()
            .py_1()
            .child(
                v_flex()
                    .debug_selector(move || format!("workflow-{index}"))
                    .rounded_lg()
                    .border_1()
                    .border_color(border)
                    .bg(background)
                    .overflow_hidden()
                    .child(header)
                    .children(body),
            )
            .into_any_element()
    }

    /// A phase's line, which folds its agents, and theirs.
    fn render_workflow_phase(
        &self,
        index: usize,
        phase: PhaseRows,
        workflow: &Workflow,
        is_last: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let PhaseRows {
            title,
            subthreads,
            states,
            told,
        } = phase;
        let key = (index, title.clone());
        let view = self.workflow_phases.get(&key).copied().unwrap_or_default();
        // Without a title there's no line to open it by.
        let is_open = title.is_empty()
            || view
                .is_open
                .unwrap_or_else(|| states.iter().any(|state| state.is_live()));
        let colors = cx.theme().colors();
        let (border, hover) = (colors.border, colors.ghost_element_hover);
        let count = states.len();
        let shown = count.min(SUBTHREADS_INITIAL_COUNT + view.more);
        let hidden = count - shown;
        let selector = format!("workflow-phase-{index}-{title}");
        let line = (!title.is_empty()).then(|| {
            let key = key.clone();
            h_flex()
                .id(gpui::ElementId::Name(selector.clone().into()))
                .debug_selector(move || selector)
                .h(rems(1.75))
                .px_3()
                .gap_2()
                .border_t_1()
                .border_color(border)
                .when(is_last && !is_open, |line| line.rounded_b(INNER_RADIUS))
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .child(fold_arrow(is_open))
                .child(
                    Label::new(title)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                )
                .child(div().flex_1())
                .child(render_state_counts(&states))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.workflow_phases.entry(key.clone()).or_default().is_open = Some(!is_open);
                    this.remeasure_entry(index);
                    cx.notify();
                }))
        });
        let ends_card = |place: usize| is_last && hidden == 0 && place + 1 == shown;
        let mut rows: Vec<AnyElement> = Vec::new();
        if is_open {
            for (place, thread_id) in subthreads.iter().take(shown).enumerate() {
                rows.extend(self.render_workflow_agent(index, *thread_id, ends_card(place), cx));
            }
            if subthreads.is_empty() {
                let agents = told
                    .and_then(|told| workflow.phases.get(told))
                    .map(|phase: &WorkflowPhase| phase.agents.as_slice())
                    .unwrap_or_default();
                for (agent, state) in agents.iter().zip(&states).take(shown) {
                    rows.push(self.render_told_agent(agent, *state, cx));
                }
            }
        }
        let show_more = (is_open && hidden > 0).then(|| {
            h_flex()
                .id(gpui::ElementId::Name(
                    format!("workflow-more-{index}-{}", key.1).into(),
                ))
                .h(rems(1.75))
                .px_3()
                .gap_2()
                .border_t_1()
                .border_color(border)
                .when(is_last, |line| line.rounded_b(INNER_RADIUS))
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .children(show_more_parts(
                    hidden,
                    SUBTHREADS_PAGE_COUNT,
                    IconSize::XSmall,
                    LabelSize::Small,
                ))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.workflow_phases.entry(key.clone()).or_default().more +=
                        SUBTHREADS_PAGE_COUNT;
                    this.remeasure_entry(index);
                    cx.notify();
                }))
        });
        v_flex()
            .children(line)
            .children(rows)
            .children(show_more)
            .into_any_element()
    }
}
