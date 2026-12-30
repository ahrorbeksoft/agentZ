//! A turn's work, folded under one line over its reply as t3code does: the turn's head, its
//! runs of tool calls and thoughts, the live line while it works, and their summaries.

use std::time::{Duration, SystemTime};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{ConnectionStatus, Entry, ToolCall, TurnOutcome};
use collections::HashSet;
use gpui::{Animation, AnimationExt as _, AnyElement, App, ClickEvent, Context, Hsla, Window};
use markdown::{MarkdownFont, MarkdownStyle};
use ui::{LOOPING_ANIMATION_FPS, prelude::*};
use util::ResultExt as _;

use crate::animated_height::animated_height;
use crate::controls::fold_arrow;
use crate::times::{format_duration, format_elapsed, format_moment};
use crate::tool_calls::{self, OwnTool, ToolCallKind};

use super::AgentView;
use super::format::one_line;
use super::timeline::{Group, HeadKind, TurnHead};
use super::tool_call::did_fail;
use super::tool_call_label::{LabelLook, render_action_label};

impl AgentView {
    /// A thought's or a tool call's own row; the plan's marker draws none.
    pub(super) fn render_work_row(
        &self,
        index: usize,
        entry: &Entry,
        is_last: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match entry {
            Entry::AgentThought(_) => self.render_thinking_block(index, is_last, window, cx),
            Entry::ToolCall(tool_call) => self.render_tool_call(index, tool_call, window, cx),
            // In Zed the plan lives in the activity bar above the message editor.
            _ => div().into_any_element(),
        }
    }

    /// Whether an opened run draws a row for `entry`: not for the plan's marker, nor for a
    /// thought while Show thinking is off.
    pub(super) fn draws_step(&self, entry: &Entry) -> bool {
        match entry {
            Entry::Plan => false,
            Entry::AgentThought(_) => self.shows_thoughts,
            _ => true,
        }
    }

    pub(super) fn awaits_confirmation(&self, index: usize, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        matches!(thread.entries().get(index), Some(Entry::ToolCall(tool_call))
            if thread.permission_request(&tool_call.id).is_some())
    }

    /// Opens or closes a run of work to its steps (t3code's work group).
    fn toggle_group(&mut self, start: usize, cx: &mut Context<Self>) {
        self.hold_scroll_for_toggle();
        let closing = self.opened_groups.remove(&start);
        if !closing {
            self.opened_groups.insert(start);
        }
        self.note_toggle(group_motion_key(start), closing, Some(start), cx);
        self.lay_out_rows(&[], cx);
        cx.notify();
    }

    /// The line heading a turn, with a hairline under it: t3code's working row while it runs
    /// ("Working for 1m 56s"), then its turn fold ("Worked for 7m 0s ›", or "You stopped
    /// after 1m 12s ›"), which opens to everything the turn did before its reply. Below a
    /// message sent into the turn, the fold of what it did after ("Continued for 2m 0s ›").
    pub(super) fn render_turn_head(&self, head: &TurnHead, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let thread = self.thread.read(cx);
        let start = head.start;
        // The turn started with its message.
        let sent_at = start
            .checked_sub(1)
            .and_then(|message| thread.sent_time(message));
        let label: SharedString = if let HeadKind::Continued { next_steer } = head.kind {
            // From the message sent into the turn to the next one, or to the turn's end.
            let ended_at = match next_steer {
                Some(steer) => thread.sent_time(steer),
                None => thread.turn_record(start).and_then(|turn| turn.ended_at),
            };
            match sent_at.zip(ended_at) {
                Some((sent_at, ended_at)) => format!(
                    "Continued for {}",
                    format_duration(ended_at.duration_since(sent_at).unwrap_or_default())
                )
                .into(),
                None => "Continued".into(),
            }
        } else if head.is_running {
            let started_at = thread
                .turn_started_at()
                .or(sent_at)
                .unwrap_or_else(crate::clock::now);
            format!(
                "Working for {}",
                format_elapsed(crate::clock::elapsed(started_at))
            )
            .into()
        } else {
            match thread.turn_record(start) {
                Some(turn) if turn.outcome == TurnOutcome::Stopped => {
                    format!("You stopped after {}", format_duration(turn.duration)).into()
                }
                Some(turn) => format!("Worked for {}", format_duration(turn.duration)).into(),
                None if head.folds.is_empty() => "Worked".into(),
                // Turns from before they were recorded say what they did.
                None => summarize_work(&thread.entries()[head.folds.clone()]).into(),
            }
        };
        let row_group = SharedString::from(format!("turn-head-{start}"));
        let line = h_flex()
            .id(("turn-head", start))
            .debug_selector(move || format!("turn-head-{start}"))
            .group(row_group.clone())
            .min_h(self.work_row_height())
            .gap_1()
            .px_1()
            .text_size(self.work_text_size())
            .text_color(colors.text_muted)
            .child(div().min_w_0().truncate().child(label));
        let line = if head.is_running || head.folds.is_empty() {
            line
        } else {
            line.cursor_pointer()
                .hover(|style| style.text_color(colors.text))
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_turn(start, cx)),
                )
                .child(fold_arrow(head.is_open && !self.is_turn_closing(start)))
                .children((!self.is_touch()).then_some(sent_at).flatten().map(|time| {
                    div()
                        .ml_auto()
                        .flex_none()
                        .visible_on_hover(row_group)
                        .child(
                            Label::new(format_moment(time, crate::clock::now()))
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        )
                }))
        };
        div()
            .mx_5()
            .pt_1()
            .pb_2()
            .mb_1p5()
            .border_b_1()
            .border_color(colors.border)
            .child(line)
            .into_any_element()
    }

    /// A run of work between two messages (t3code's work group): one line saying what it did,
    /// which opens to its steps, then the images it viewed. The running turn's last run shows
    /// its latest step as a live line instead, and the thought before it.
    pub(super) fn render_group(
        &mut self,
        group: &Group,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let start = group.entries.start;
        let line = if group.is_live {
            self.render_live_line(group, cx)
        } else {
            self.render_group_line(group, cx)
        };
        // Closing, its steps stay while they shrink away.
        let motion_key = group_motion_key(start);
        let shows_steps = group.is_open || self.is_closing(&motion_key);
        let steps = shows_steps.then(|| {
            let steps: Vec<usize> = self.thread.read(cx).entries()[group.entries.clone()]
                .iter()
                .enumerate()
                .filter(|(_, entry)| self.draws_step(entry))
                .map(|(offset, _)| start + offset)
                .collect();
            self.render_group_steps(start, steps, window, cx)
        });
        let steps = animated_height(
            ("work-group-steps-motion", start),
            self.content_motion(&motion_key, group.is_open),
            v_flex().w_full().children(steps),
        );
        // Show viewed images as soon as a tool opens them, including during a live running
        // turn (t3code's `appendActiveWorkRows`): `viewed_work_images` marks running reads
        // pending so they don't wait for the turn to end or a steer to split the run.
        let images = self.render_viewed_images(group.entries.clone(), window, cx);
        v_flex()
            .w_full()
            .pb_1()
            .child(line)
            .child(steps)
            .children(images.map(|images| div().mx_5().child(images)))
            .into_any_element()
    }

    /// The arrow of a row of work that opens in place, after its words, under the pointer.
    /// Touch can't hover: there it's always shown.
    pub(super) fn render_row_arrow(
        &self,
        selector: String,
        is_open: bool,
        row_group: SharedString,
    ) -> impl IntoElement + use<> {
        div()
            .flex_none()
            .debug_selector(move || selector)
            .when(!self.is_touch(), |arrow| arrow.visible_on_hover(row_group))
            .child(fold_arrow(is_open))
    }

    /// A finished run's line: the icon of what it mostly did and t3code's words for it.
    fn render_group_line(&self, group: &Group, cx: &mut Context<Self>) -> AnyElement {
        let start = group.entries.start;
        let thread = self.thread.read(cx);
        let steps = &thread.entries()[group.entries.clone()];
        let summary = summarize_work(steps);
        let icon = group_icon(steps);
        // t3code tints the line when its latest call failed.
        let failed = steps
            .iter()
            .rev()
            .find_map(|entry| match entry {
                Entry::ToolCall(tool_call) => Some(did_fail(tool_call)),
                _ => None,
            })
            .unwrap_or(false);
        let started_at = steps.iter().find_map(|entry| match entry {
            Entry::ToolCall(tool_call) => tool_call.started_at,
            _ => None,
        });
        let color = work_row_color(cx);
        let row_group = SharedString::from(format!("work-group-{start}"));
        h_flex()
            .id(("work-group", start))
            .debug_selector(move || format!("work-group-{start}"))
            .group(row_group.clone())
            .mx_5()
            .min_h(self.work_row_height())
            .gap_1p5()
            .px_0p5()
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(cx.theme().colors().ghost_element_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_group(start, cx)))
            .child(h_flex().w(px(24.)).flex_none().justify_center().child(
                Icon::new(icon).size(IconSize::Small).color(if failed {
                    Color::Error
                } else {
                    Color::Custom(color)
                }),
            ))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(self.work_text_size())
                    .text_color(color)
                    .child(summary),
            )
            .child(self.render_row_arrow(
                format!("work-group-arrow-{start}"),
                group.is_open,
                row_group.clone(),
            ))
            .children(
                (!self.is_touch())
                    .then_some(started_at)
                    .flatten()
                    .map(|time| row_time(time, row_group)),
            )
            .into_any_element()
    }

    /// The running turn's latest thought since its last message, as its live line (t3code's
    /// `liveAnswerPreview`): what the agent says it's doing, read even while Show thinking hides
    /// thoughts' rows, and so draws none for them in the run. None before the turn has a
    /// thought with words in it.
    pub(super) fn live_thought(&self, cx: &App) -> Option<String> {
        self.thread
            .read(cx)
            .entries()
            .iter()
            .rev()
            .take_while(|entry| !matches!(entry, Entry::UserMessage(_) | Entry::AgentMessage(_)))
            .find_map(|entry| match entry {
                Entry::AgentThought(text) => {
                    Some(live_thought_line(text)).filter(|line| !line.is_empty())
                }
                _ => None,
            })
    }

    /// The call a running turn's live line names: the latest one running. An agent reports the
    /// calls it sends together as running at once, though each may wait for the one before, and a
    /// read, a search or a call that only loads something ends almost as it starts, so one still
    /// running beside another call waits for it and gives way (t3code's `latestRunningWork`,
    /// #63300): "Loading tools" stood for minutes over the command it waited on. Nothing waits
    /// for a command left running in the background.
    pub(super) fn running_step<'a>(&self, group: &Group, cx: &'a App) -> Option<&'a ToolCall> {
        let thread = self.thread.read(cx);
        let in_background = |tool_call: &ToolCall| {
            thread
                .state
                .background_tasks
                .iter()
                .any(|task| task.tool_call_id.as_ref() == Some(&tool_call.id))
        };
        let mut waiting = None;
        for entry in thread.entries()[group.entries.clone()].iter().rev() {
            let Entry::ToolCall(tool_call) = entry else {
                continue;
            };
            if !self.draws_step(entry) || !tool_call.is_running() {
                continue;
            }
            let ends_at_once = matches!(
                WorkAction::of(tool_call),
                WorkAction::Read | WorkAction::CodeSearch
            ) || self
                .described_call(tool_call, cx)
                .is_some_and(|call| call.is_quiet);
            if !ends_at_once && (waiting.is_none() || !in_background(tool_call)) {
                return Some(tool_call);
            }
            waiting.get_or_insert(tool_call);
        }
        waiting
    }

    /// The running turn's last run, folded to a single live line (t3code's `work-live` row): the
    /// tool call running now, or else the agent's latest thought while it thinks between
    /// steps. Keeping it to one row avoids height jumps as thoughts and tool calls alternate. A
    /// click opens the run to all its steps, under what they did so far where the line would only
    /// repeat one of them.
    fn render_live_line(&self, group: &Group, cx: &mut Context<Self>) -> AnyElement {
        let start = group.entries.start;
        let thread = self.thread.read(cx);
        let running = self.running_step(group, cx);
        let running_line = running.map(|tool_call| {
            let (kind, sentence) = self.tool_call_kind(tool_call, cx);
            let line = self.tool_call_live_line(tool_call, &kind, sentence.as_ref(), cx);
            let row = group
                .is_open
                .then(|| self.tool_call_line(tool_call, &kind, sentence.as_ref(), cx));
            let repeats_its_row = row.is_some_and(|row| row.plain_text() == line.plain_text());
            (tool_call, kind, line, repeats_its_row)
        });
        let repeats_a_row = matches!(running_line, Some((.., true)));
        // The line under it follows whichever call the words name, and goes with the last.
        let mut calls: Vec<&acp::ToolCallId> = thread.entries()[group.entries.clone()]
            .iter()
            .filter_map(|entry| match entry {
                Entry::ToolCall(tool_call)
                    if !running.is_some_and(|call| call.id == tool_call.id) =>
                {
                    Some(&tool_call.id)
                }
                _ => None,
            })
            .collect();
        calls.extend(running.map(|call| &call.id));
        let last_line = self.render_live_last_line(
            "work-live-last-line",
            start,
            &calls,
            running.is_some() && !repeats_a_row,
            cx,
        );
        let row_group = SharedString::from(format!("work-live-{start}"));
        let arrow = self.render_row_arrow(
            format!("work-live-arrow-{start}"),
            group.is_open,
            row_group.clone(),
        );
        let color = work_row_color(cx);
        let muted = cx.theme().colors().text_muted;
        let line = if let Some((tool_call, kind, line, false)) = running_line {
            let label = render_action_label(
                h_flex()
                    .debug_selector(move || format!("work-live-step-{start}"))
                    .min_w_0()
                    .gap_1(),
                line,
                LabelLook::Shining(start),
                &|_| Vec::new(),
                cx,
            );
            let icon = self.row_icon(tool_call, &kind, cx);
            let tool_call = tool_call.clone();
            let marks = self.render_live_marks(start, &tool_call, row_group.clone(), cx);
            h_flex()
                .min_h(self.work_row_height())
                .gap_1p5()
                .child(h_flex().w(px(24.)).flex_none().justify_center().child(icon))
                .child(label)
                .children(marks)
                .child(arrow)
                .into_any_element()
        } else {
            let (icon, text) = if repeats_a_row {
                let steps = &self.thread.read(cx).entries()[group.entries.clone()];
                (group_icon(steps), summarize_work(steps).into())
            } else {
                self.waiting_or_thinking(cx)
            };
            h_flex()
                .min_h(self.work_row_height())
                .gap_1p5()
                .child(
                    h_flex().w(px(24.)).flex_none().justify_center().child(
                        Icon::new(icon)
                            .size(IconSize::Small)
                            .color(Color::Custom(color)),
                    ),
                )
                .child(
                    div()
                        .debug_selector(move || format!("work-live-label-{start}"))
                        .min_w_0()
                        .truncate()
                        .child(shimmering_label(("live-thinking", start), text, muted, cx)),
                )
                .child(arrow)
                .into_any_element()
        };
        v_flex()
            .id(("work-live", start))
            .debug_selector(move || format!("work-live-{start}"))
            .group(row_group)
            .mx_5()
            .px_0p5()
            .rounded_md()
            .cursor_pointer()
            .text_size(self.work_text_size())
            .text_color(color)
            .hover(|style| style.bg(cx.theme().colors().ghost_element_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_group(start, cx)))
            .child(line)
            .children(last_line)
            .into_any_element()
    }

    /// What a running turn does with no step to show: the subthreads it waits on, with their
    /// robot, or the agent's latest thought, or "Thinking", with the brain.
    fn waiting_or_thinking(&self, cx: &App) -> (IconName, SharedString) {
        let running = self
            .subthreads_at_work(cx)
            .map_or(0, |(_, running)| running);
        match running {
            0 => (
                IconName::Brain,
                self.live_thought(cx)
                    .map_or_else(|| "Thinking".into(), SharedString::from),
            ),
            1 => (IconName::Bot, "Waiting on 1 subthread".into()),
            _ => (
                IconName::Bot,
                format!("Waiting on {running} subthreads").into(),
            ),
        }
    }

    /// "Thinking" at the end of a running turn with nothing else to show (t3code's thinking
    /// row), or the agent's latest thought: what the agent is starting, or the subthreads it
    /// waits on, in its place.
    pub(super) fn render_thinking_row(&self, cx: &App) -> AnyElement {
        let thread = self.thread.read(cx);
        let (icon, label) = if thread.status() == &ConnectionStatus::Connecting {
            let starting = format!("Starting {}…", self.agent_name(cx));
            (IconName::Brain, starting.into())
        } else {
            self.waiting_or_thinking(cx)
        };
        let color = work_row_color(cx);
        h_flex()
            .debug_selector(|| "thinking-live".into())
            .mx_5()
            .px_0p5()
            .min_h(self.work_row_height())
            .gap_1p5()
            .text_size(self.work_text_size())
            .child(
                h_flex().w(px(24.)).flex_none().justify_center().child(
                    Icon::new(icon)
                        .size(IconSize::Small)
                        .color(Color::Custom(color)),
                ),
            )
            .child(
                div()
                    .debug_selector(|| "thinking-live-label".into())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(shimmering_label("thinking-live", label, color, cx)),
            )
            .into_any_element()
    }

    /// A thought, as a row among the tool calls: the brain and its heading or first sentence
    /// (t3code's thinking row), or "Thinking" while the agent thinks and "Thought" after when
    /// it has no words yet, in the tool calls' gray, opening to the text on click. It holds
    /// still, as Zed's does: the Working line under it shimmers while the turn runs.
    fn render_thinking_block(
        &self,
        index: usize,
        is_last: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_thinking = is_last && self.thread.read(cx).is_working();
        let is_open = self.toggled_thoughts.contains(&index);
        let colors = cx.theme().colors();
        let color = work_row_color(cx);
        // Opened, switch the header to "Thinking" / "Thought" (matching t3code's
        // `ReasoningTraceEntry`) so a thought's bold heading or first sentence isn't repeated
        // right above the expanded body.
        let label: SharedString = if is_open {
            if is_thinking { "Thinking" } else { "Thought" }.into()
        } else {
            let line = match self.thread.read(cx).entries().get(index) {
                Some(Entry::AgentThought(text)) => live_thought_line(text),
                _ => String::new(),
            };
            if !line.is_empty() {
                line.into()
            } else if is_thinking {
                "Thinking".into()
            } else {
                "Thought".into()
            }
        };
        let row_group = SharedString::from(format!("thinking-row-{index}"));
        let row = h_flex()
            .id(("thinking-block", index))
            .debug_selector(|| format!("thinking-row-{index}"))
            .group(row_group.clone())
            .min_h(self.work_row_height())
            .gap_1p5()
            .px_0p5()
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(colors.ghost_element_hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.hold_scroll_for_toggle();
                let closing = this.toggled_thoughts.remove(&index);
                if !closing {
                    this.toggled_thoughts.insert(index);
                }
                this.note_toggle(thought_motion_key(index), closing, Some(index), cx);
                this.remeasure_entry(index);
                cx.notify();
            }))
            .child(
                h_flex().w(px(24.)).flex_none().justify_center().child(
                    Icon::new(IconName::Brain)
                        .size(IconSize::Small)
                        .color(Color::Custom(color)),
                ),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(self.work_text_size())
                    .text_color(color)
                    .child(label),
            )
            .child(self.render_row_arrow(format!("thinking-arrow-{index}"), is_open, row_group));
        let style = MarkdownStyle::themed(MarkdownFont::Agent, window, cx).with_muted_text(cx);
        // Opened, the whole thought under the row, its left border under its icon, its text
        // where a tool call's output starts. Closing, it stays while it shrinks away.
        let motion_key = thought_motion_key(index);
        let shows_thoughts = is_open || self.is_closing(&motion_key);
        let thoughts = shows_thoughts.then(|| {
            div()
                .id(("thinking-content", index))
                .debug_selector(|| format!("thinking-content-{index}"))
                .ml(px(13.))
                .pl(px(16.))
                .py_1()
                .border_l_1()
                .border_color(Self::tool_card_border_color(cx))
                .children(self.markdown((index, 0), style, cx))
        });
        v_flex()
            .mx_5()
            .child(row)
            .child(animated_height(
                ("thinking-motion", index),
                self.content_motion(&motion_key, is_open),
                v_flex().children(thoughts),
            ))
            .into_any_element()
    }
}

/// The gray of a tool call's row: t3code's secondary label, dimmer than the agent's messages. It's
/// a quarter of the way from the quietest words, which its results are in, to the muted ones, so
/// it reads on every surface and still comes before its result.
pub(super) fn work_row_color(cx: &App) -> Hsla {
    let colors = cx.theme().colors();
    // Opaque, since a text highlight keeps its text's alpha and the shimmer's band would only
    // reach a part of the text color.
    mix(colors.text_placeholder, colors.text_muted, 0.25)
}

/// Half the shimmer's band, in characters: t3code's band is a little wider than "Thinking".
const SHIMMER_HALF_BAND: f32 = 4.;
/// How fast the band moves, in characters a second. t3code sweeps the whole label in 2.2 s,
/// so on a long command the band raced ahead several characters a frame and each glyph lit
/// up whole; at a steady pace it glides, and a short label still takes about those 2.2 s.
const SHIMMER_CHARACTERS_PER_SECOND: f32 = 20.;
/// The characters a sweep covers: a row shows about this many before it truncates, and a
/// sweep through the hidden rest would leave the row dark for seconds.
const SHIMMER_MAX_CHARACTERS: usize = 120;

/// t3code's `live-tool-shine`: a band of the text color sweeps across a label in its gray,
/// at a steady pace, while the work it names goes on.
pub(super) fn shimmering_label(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    color: Hsla,
    cx: &App,
) -> impl IntoElement {
    let text = text.into();
    let total = text.chars().count();
    shimmering_piece(id, text, color, ShimmerPart { offset: 0, total }, cx)
}

/// Where a piece of a line is in it, in characters, so one light goes over the line's pieces,
/// each in a font of its own.
#[derive(Clone, Copy, Debug)]
pub(super) struct ShimmerPart {
    pub offset: usize,
    pub total: usize,
}

pub(super) fn shimmering_piece(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    color: Hsla,
    part: ShimmerPart,
    cx: &App,
) -> impl IntoElement {
    let text = text.into();
    let bright = cx.theme().colors().text;
    let (distance, period) = shimmer_sweep(part.total);
    div().with_animation(
        id,
        Animation::new(period)
            .repeat()
            .with_max_fps(LOOPING_ANIMATION_FPS),
        move |label, delta| {
            let center = -SHIMMER_HALF_BAND + delta * distance - part.offset as f32;
            let mut highlights = Vec::new();
            for (position, (byte, character)) in text.char_indices().enumerate() {
                let distance = (position as f32 + 0.5 - center).abs();
                let strength = (1. - distance / SHIMMER_HALF_BAND).max(0.);
                let style = gpui::HighlightStyle {
                    color: Some(mix(color, bright, strength)),
                    ..Default::default()
                };
                highlights.push((byte..byte + character.len_utf8(), style));
            }
            label.child(gpui::StyledText::new(text.clone()).with_highlights(highlights))
        },
    )
}

/// A short label's sweep: t3code's 2.2 s.
const SHIMMER_MIN_PERIOD: Duration = Duration::from_millis(2200);

/// How far the band's center goes in a sweep, in characters, and how long the sweep takes,
/// for a label of `characters`.
pub(super) fn shimmer_sweep(characters: usize) -> (f32, Duration) {
    let swept = characters.min(SHIMMER_MAX_CHARACTERS) as f32;
    let distance = swept + 2. * SHIMMER_HALF_BAND;
    let seconds = (distance / SHIMMER_CHARACTERS_PER_SECOND).max(SHIMMER_MIN_PERIOD.as_secs_f32());
    (distance, Duration::from_secs_f32(seconds))
}

/// The color `amount` of the way from `from` to `to`, alpha included: the row's gray is
/// translucent, so blending over it would leave the band translucent too.
fn mix(from: Hsla, to: Hsla, amount: f32) -> Hsla {
    let (from, to) = (gpui::Rgba::from(from), gpui::Rgba::from(to));
    let channel = |from: f32, to: f32| from + (to - from) * amount;
    Hsla::from(gpui::Rgba {
        r: channel(from.r, to.r),
        g: channel(from.g, to.g),
        b: channel(from.b, to.b),
        a: channel(from.a, to.a),
    })
}

/// The patterns t3code's `liveThoughtLine` reads a thought with.
pub(super) struct ThoughtPatterns {
    heading: regex::Regex,
    link: regex::Regex,
    block_marker: regex::Regex,
    bold: regex::Regex,
    unclosed_bold: regex::Regex,
    code_or_strikethrough: regex::Regex,
    star_italic: regex::Regex,
    underscore_italic: regex::Regex,
    sentence_end: regex::Regex,
}

static THOUGHT_PATTERNS: std::sync::LazyLock<Option<ThoughtPatterns>> =
    std::sync::LazyLock::new(|| thought_patterns().log_err());

pub(super) fn thought_patterns() -> anyhow::Result<ThoughtPatterns> {
    Ok(ThoughtPatterns {
        heading: regex::Regex::new(r"^\s*\*\*([^*\r\n]+)\*\*[ \t]*\r?(?:\n|$)")?,
        link: regex::Regex::new(r"!?\[([^\]]*)\]\([^)]*\)")?,
        block_marker: regex::Regex::new(r"(?m)^[ \t]*(?:#{1,6}|[-*+]|\d+\.)[ \t]+")?,
        bold: regex::Regex::new(r"\*\*\*?([^*\s](?:[^*\n]*[^*\s])?)\*\*\*?")?,
        unclosed_bold: regex::Regex::new(r"(^|\s)\*\*\*?([\p{L}\p{N}`])")?,
        code_or_strikethrough: regex::Regex::new(r"`+|~~")?,
        star_italic: regex::Regex::new(r"(^|[^\w*])\*([^*\s](?:[^*\n]*[^*\s])?)\*([^\w*]|$)")?,
        underscore_italic: regex::Regex::new(r"(^|\W)_([^\s_](?:[^_\n]*[^\s_])?)_(\W|$)")?,
        sentence_end: regex::Regex::new(r#"[.?!]["'”’)]?\s|[。！？]["'”’）」』]?"#)?,
    })
}

/// Maximum prefix of a reasoning trace scanned for its one-line preview (t3code's
/// `THOUGHT_PREVIEW_SOURCE_MAX_LENGTH`).
const THOUGHT_PREVIEW_SOURCE_MAX_BYTES: usize = 8_192;

/// A thought as one plain line, as t3code's `liveThoughtLine` reads it for the live row: its
/// bold heading when it opens with one (as Claude and Codex title their thoughts), or else its
/// first sentence, without markdown's markers. A thought still streaming may have bold that
/// hasn't closed yet, and that is read as bold too.
pub(super) fn live_thought_line(markdown: &str) -> String {
    let markdown = if markdown.len() > THOUGHT_PREVIEW_SOURCE_MAX_BYTES {
        let mut end = THOUGHT_PREVIEW_SOURCE_MAX_BYTES;
        while !markdown.is_char_boundary(end) {
            end -= 1;
        }
        &markdown[..end]
    } else {
        markdown
    };
    let Some(patterns) = THOUGHT_PATTERNS.as_ref() else {
        return one_line(markdown);
    };
    let heading = patterns
        .heading
        .captures(markdown)
        .and_then(|captures| captures.get(1))
        .map(|heading| heading.as_str());
    let text = patterns.link.replace_all(heading.unwrap_or(markdown), "$1");
    let text = patterns.block_marker.replace_all(&text, "");
    let text = patterns.bold.replace_all(&text, "$1");
    let text = patterns.unclosed_bold.replace_all(&text, "$1$2");
    let text = patterns.code_or_strikethrough.replace_all(&text, "");
    let text = patterns.star_italic.replace_all(&text, "$1$2$3");
    let text = patterns.underscore_italic.replace_all(&text, "$1$2$3");
    let text = one_line(&text);
    if heading.is_some() {
        return text;
    }
    // CJK sentences end in full-width marks with no space after them.
    match patterns.sentence_end.find(&text) {
        Some(end) => text[..end.end()].trim_end().to_string(),
        None => text,
    }
}

/// Whether an entry is the agent's work between messages, which t3code groups: tool calls and
/// thoughts. The plan's marker draws nothing, so it doesn't split a run. A subagent's row stands
/// on its own, so several at once show side by side, and so do a workflow's card and a tool call
/// that changed the agent's mode, with the line marking the change under it.
pub(super) fn is_work(entry: &Entry) -> bool {
    match entry {
        Entry::ToolCall(tool_call) => {
            !tool_calls::is_subagent(tool_call)
                && tool_call.mode_switch.is_none()
                && tool_calls::published_artifact(tool_call).is_none()
                && !tool_calls::is_delegation(tool_call)
                && !tool_calls::is_workflow(tool_call)
        }
        Entry::AgentThought(_) | Entry::Plan => true,
        Entry::UserMessage(_) | Entry::AgentMessage(_) | Entry::Compaction(_) | Entry::Unloaded => {
            false
        }
    }
}

/// Names a run of work opening or closing ([`AgentView::note_toggle`]).
fn group_motion_key(start: usize) -> SharedString {
    format!("work-group-{start}").into()
}

/// Names a thought opening or closing ([`AgentView::note_toggle`]).
pub(super) fn thought_motion_key(index: usize) -> SharedString {
    format!("thought-{index}").into()
}

/// The icon of what a run of work mostly did, as t3code's `toolGroupSummaryIconName`: a run
/// of thoughts gets the brain, one of mixed tools the hammer.
fn group_icon(steps: &[Entry]) -> IconName {
    let mut actions = steps.iter().filter_map(|entry| match entry {
        Entry::ToolCall(tool_call) => Some(WorkAction::of(tool_call)),
        _ => None,
    });
    let Some(first) = actions.next() else {
        return IconName::Brain;
    };
    if actions.any(|action| action != first) {
        return IconName::ToolHammer;
    }
    match first {
        WorkAction::Read => IconName::Eye,
        WorkAction::Edit => IconName::SquarePen,
        WorkAction::Command => IconName::ToolTerminal,
        WorkAction::CodeSearch => IconName::MagnifyingGlass,
        WorkAction::Web => IconName::ToolWeb,
        WorkAction::Computer => IconName::Screen,
        WorkAction::Own(_) => IconName::AgentZ,
        WorkAction::Other => IconName::Wrench,
    }
}

/// When a row's step started, at its end on hover (t3code's `TimelineRowTimestamp`).
pub(super) fn row_time(time: SystemTime, row_group: SharedString) -> impl IntoElement {
    div()
        .ml_auto()
        .flex_none()
        .visible_on_hover(row_group)
        .child(
            Label::new(format_moment(time, crate::clock::now()))
                .size(LabelSize::Small)
                .color(Color::Muted),
        )
}

/// What a kind of tool call did, as t3code names it in a work group's summary.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WorkAction {
    Read,
    Edit,
    Command,
    CodeSearch,
    Web,
    /// Clicking, typing and looking at the screen.
    Computer,
    /// One of agentZ's tools, by the group it counts in.
    Own(OwnTool),
    Other,
}

impl WorkAction {
    /// t3code's `toolGroupAction` for ACP's tool kinds, with agentZ's tools by what they did,
    /// as t3code counts its own.
    fn of(tool_call: &ToolCall) -> Self {
        match ToolCallKind::of(tool_call) {
            ToolCallKind::Own { tool, .. } => return Self::Own(tool.fold_group()),
            ToolCallKind::Subagent(_) => return Self::Other,
            ToolCallKind::Plain => {}
        }
        if tool_calls::uses_computer(tool_call) {
            return Self::Computer;
        }
        match tool_call.kind {
            acp::ToolKind::Read => Self::Read,
            acp::ToolKind::Edit | acp::ToolKind::Delete | acp::ToolKind::Move => Self::Edit,
            acp::ToolKind::Execute if tool_calls::is_mcp_command(tool_call) => Self::Other,
            acp::ToolKind::Execute => Self::Command,
            acp::ToolKind::Search => Self::CodeSearch,
            acp::ToolKind::Fetch => Self::Web,
            _ if !tool_call.diffs.is_empty() => Self::Edit,
            _ => Self::Other,
        }
    }

    /// Commands and edits lead the summary; tools it can't name come last.
    fn priority(self) -> u8 {
        match self {
            Self::Command | Self::Edit => 0,
            Self::Own(tool) if tool.leads_summary() => 0,
            Self::Read | Self::CodeSearch | Self::Web | Self::Computer => 1,
            Self::Own(_) | Self::Other => 2,
        }
    }

    fn label(self, tool_calls: &[&ToolCall]) -> String {
        let plural = |count: usize, one: &str, many: &str| {
            format!("{count} {}", if count == 1 { one } else { many })
        };
        // One that a count says nothing of says what it did, as its row does.
        if let (Self::Other | Self::Own(OwnTool::ToolCall), [tool_call]) = (self, tool_calls)
            && let Some(words) = tool_calls::done_words(tool_call)
        {
            return words;
        }
        match self {
            Self::Read => format!("Read {}", plural(tool_calls.len(), "file", "files")),
            Self::Edit => {
                // Each file once, and an edit that names none as one.
                let mut paths = HashSet::default();
                let mut unnamed = 0;
                for tool_call in tool_calls {
                    if tool_call.diffs.is_empty() {
                        unnamed += 1;
                    }
                    paths.extend(tool_call.diffs.iter().map(|diff| diff.path.clone()));
                }
                format!("Changed {}", plural(paths.len() + unnamed, "file", "files"))
            }
            Self::Command => format!("Ran {}", plural(tool_calls.len(), "command", "commands")),
            Self::CodeSearch => {
                format!(
                    "Searched code {}",
                    plural(tool_calls.len(), "time", "times")
                )
            }
            Self::Web => format!(
                "Searched the web {}",
                plural(tool_calls.len(), "time", "times")
            ),
            Self::Computer => "Used the computer".to_string(),
            Self::Own(tool) => {
                let count = tool_calls
                    .iter()
                    .map(|tool_call| match ToolCallKind::of(tool_call) {
                        ToolCallKind::Own {
                            tool, arguments, ..
                        } => tool.fold_count(&arguments),
                        _ => 1,
                    })
                    .sum();
                tool.fold_label(count)
            }
            Self::Other => format!("Used {}", plural(tool_calls.len(), "tool", "tools")),
        }
    }
}

/// What a run of work did, in t3code's words (`summarizeToolGroup`): at most two kinds of tool
/// call, commands and edits first, in the order they came, and a count of the rest ("Read 2
/// files, changed 2 files, and performed 2 other actions"). Thoughts count only when there's
/// nothing else.
pub(super) fn summarize_work(entries: &[Entry]) -> String {
    let mut groups: Vec<(WorkAction, Vec<&ToolCall>)> = Vec::new();
    let mut thoughts = 0;
    for entry in entries {
        match entry {
            Entry::ToolCall(tool_call) => {
                let action = WorkAction::of(tool_call);
                match groups.iter_mut().find(|(other, _)| *other == action) {
                    Some((_, tool_calls)) => tool_calls.push(tool_call),
                    None => groups.push((action, vec![tool_call])),
                }
            }
            Entry::AgentThought(_) => thoughts += 1,
            _ => {}
        }
    }
    if groups.is_empty() {
        return if thoughts == 1 {
            "Thought".to_string()
        } else {
            format!("Thought (×{thoughts})")
        };
    }
    let mut selected: Vec<usize> = (0..groups.len()).collect();
    selected.sort_by_key(|&index| (groups[index].0.priority(), index));
    selected.truncate(2);
    selected.sort();
    let mut labels: Vec<String> = selected
        .iter()
        .map(|&index| groups[index].0.label(&groups[index].1))
        .collect();
    let total: usize = groups.iter().map(|(_, tool_calls)| tool_calls.len()).sum();
    let summarized: usize = selected.iter().map(|&index| groups[index].1.len()).sum();
    let remaining = total - summarized;
    if remaining > 0 {
        labels.push(format!(
            "Performed {remaining} other {}",
            if remaining == 1 { "action" } else { "actions" }
        ));
    }
    for label in labels.iter_mut().skip(1) {
        if let Some(first) = label.get(..1) {
            let lowered = first.to_lowercase();
            label.replace_range(..1, &lowered);
        }
    }
    match labels.as_slice() {
        [first, second] => format!("{first} and {second}"),
        [rest @ .., last] if !rest.is_empty() => format!("{}, and {last}", rest.join(", ")),
        _ => labels.concat(),
    }
}
