//! A tool call while it runs (`design/small-and-wide`, topic 33 B): how long it has run and
//! Stop after its shining words, and under it one dim line with the last thing it printed,
//! changing in place and going as the call ends. The line comes and goes by its height, a row
//! at a time, so nothing in the conversation jumps.

use std::time::Duration;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{Entry, ToolCall};
use collections::HashMap;
use gpui::{AnyElement, App, Context, Entity, SharedString};
use ui::prelude::*;

use crate::animated_height::{HEIGHT_DURATION, Motion, animated_height};
use crate::terminal_entity::Terminal;
use crate::tool_calls::{ToolCallKind, commands, duration_words};

use super::AgentView;

/// A call this short says neither its time nor its last line, which would only flash by.
const SHORT: Duration = Duration::from_secs(1);
/// The longest last line kept; a row shows fewer.
const LINE_CHARACTERS: usize = 400;
/// How far from its end a text is searched for its last line.
const TAIL_BYTES: usize = 4_096;

#[derive(Default)]
pub(super) struct LiveLines {
    /// What each running call printed last.
    lines: HashMap<acp::ToolCallId, LiveLine>,
    /// The calls whose line is coming or going, by the time it began to.
    moving: HashMap<acp::ToolCallId, web_time::Instant>,
}

#[derive(Clone, PartialEq)]
struct LiveLine {
    entry: usize,
    text: SharedString,
    /// Printed by a command, not told by a tool.
    is_code: bool,
}

/// What ends one running call without its turn.
#[derive(Clone)]
enum Stop {
    /// Ctrl-C, as a terminal stops what runs in it.
    Terminals(Vec<Entity<Terminal>>),
    /// The agent's own way to stop a single call.
    Cancel(acp::ToolCallId),
}

impl AgentView {
    /// Reads the running calls' last lines again, and moves the rows whose line came or went.
    /// Called as the thread changes, and every second for what terminals print.
    pub(super) fn sync_live_lines(&mut self, cx: &mut Context<Self>) {
        let mut lines = HashMap::default();
        for (entry, tool_call) in self.running_calls(cx) {
            if self.ran_for(tool_call).is_none_or(|ran| ran < SHORT) {
                continue;
            }
            if let Some((text, is_code)) = self.last_line(tool_call, cx) {
                lines.insert(
                    tool_call.id.clone(),
                    LiveLine {
                        entry,
                        text,
                        is_code,
                    },
                );
            }
        }
        let live = &mut self.described_calls.live;
        if live.lines == lines {
            return;
        }
        let old = std::mem::replace(&mut live.lines, lines);
        let lines = &live.lines;
        let moved: Vec<(acp::ToolCallId, usize)> = old
            .iter()
            .filter(|(id, _)| !lines.contains_key(*id))
            .chain(lines.iter().filter(|(id, _)| !old.contains_key(*id)))
            .map(|(id, line)| (id.clone(), line.entry))
            .collect();
        cx.notify();
        if moved.is_empty() {
            return;
        }
        for (_, entry) in &moved {
            self.remeasure_entry(*entry);
        }
        if cx.reduce_motion() {
            return;
        }
        let started = cx.background_executor().now();
        let live = &mut self.described_calls.live;
        live.moving
            .extend(moved.iter().map(|(id, _)| (id.clone(), started)));
        // A row that left the view meanwhile keeps the height it was measured at mid-way.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HEIGHT_DURATION).await;
            this.update(cx, |this, cx| {
                for (id, entry) in moved {
                    let moving = &mut this.described_calls.live.moving;
                    if moving.get(&id) == Some(&started) {
                        moving.remove(&id);
                    }
                    this.remeasure_entry(entry);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The calls running now that have rows of their own words, with their entries.
    fn running_calls<'a>(&self, cx: &'a App) -> impl Iterator<Item = (usize, &'a ToolCall)> {
        let thread = self.thread.read(cx);
        thread
            .entries()
            .iter()
            .enumerate()
            .filter_map(|(entry, value)| match value {
                Entry::ToolCall(tool_call)
                    if tool_call.is_running()
                        && thread.permission_request(&tool_call.id).is_none() =>
                {
                    Some((entry, tool_call))
                }
                _ => None,
            })
    }

    pub(super) fn ran_for(&self, tool_call: &ToolCall) -> Option<Duration> {
        crate::clock::now()
            .duration_since(tool_call.started_at?)
            .ok()
    }

    /// The last thing a running call printed, and whether a command did.
    fn last_line(&self, tool_call: &ToolCall, cx: &App) -> Option<(SharedString, bool)> {
        if let Some(line) = self.terminal_last_line(tool_call, cx) {
            return Some((line, true));
        }
        let folder = self.store.read(cx).thread_folder(self.thread_id);
        if let Some(command) = commands::command(tool_call, folder.as_deref()) {
            let line = tool_call
                .text
                .iter()
                .rev()
                .find_map(|text| last_line_of(text))?;
            // Some agents send a command's description as its first output.
            return (command.description.as_deref().map(str::trim) != Some(line.as_str()))
                .then(|| (line.into(), true));
        }
        if !matches!(ToolCallKind::of(tool_call), ToolCallKind::Plain) {
            return None;
        }
        let tells_progress = self
            .described_call(tool_call, cx)
            .is_some_and(|call| call.tells_progress);
        let line = tool_call
            .text
            .iter()
            .rev()
            .find_map(|text| last_line_of(text))?;
        // An answer coming in pieces isn't progress.
        (tells_progress && !line.starts_with(['{', '[', '}', ']'])).then(|| (line.into(), false))
    }

    /// The last line on the screen of the terminal a call runs in.
    pub(super) fn terminal_last_line(
        &self,
        tool_call: &ToolCall,
        cx: &App,
    ) -> Option<SharedString> {
        tool_call.terminals.iter().rev().find_map(|id| {
            let terminal = self.tool_terminals.get(id)?.read(cx).terminal().read(cx);
            terminal.frame()?.lines.iter().rev().find_map(|(_, line)| {
                // Blank cells between runs are left out of them.
                let mut text = String::new();
                for run in &line.runs {
                    if !text.is_empty() && text.chars().count() < usize::from(run.column) {
                        text.push(' ');
                    }
                    text.push_str(&run.text);
                }
                let text = text.trim();
                (!text.is_empty()).then(|| cut(text).into())
            })
        })
    }

    /// The line under a running call's row; nothing for a call that neither has one nor just
    /// lost it. `id` names the row, of the call itself or of the run folded to it.
    pub(super) fn render_live_last_line(
        &self,
        id: &'static str,
        index: usize,
        tool_call_ids: &[&acp::ToolCallId],
        is_running: bool,
        cx: &App,
    ) -> Option<AnyElement> {
        let live = &self.described_calls.live;
        // A run's line follows the call its words name, the last of them that runs.
        let line = tool_call_ids
            .last()
            .filter(|_| is_running)
            .and_then(|id| live.lines.get(*id));
        let is_moving = tool_call_ids.iter().any(|id| live.moving.contains_key(*id));
        if line.is_none() && !is_moving {
            return None;
        }
        let is_shown = line.is_some();
        let motion = if is_moving {
            Motion::Toggle(is_shown)
        } else {
            Motion::Held(is_shown)
        };
        let element = div()
            .debug_selector(move || format!("{id}-{index}"))
            .h(px(18.))
            .pl(px(32.))
            .pr_1()
            .min_w_0()
            .truncate()
            .text_size(rems_from_px(12_f32))
            .line_height(px(18.))
            .text_color(cx.theme().colors().text_placeholder)
            .when(line.is_some_and(|line| line.is_code), |this| {
                this.font_buffer(cx).text_size(rems_from_px(11.5_f32))
            })
            .children(line.map(|line| line.text.clone()));
        Some(animated_height((id, index), motion, element).into_any_element())
    }

    /// Whether a row's line is there or on its way, so the row is taller than a closed one's.
    pub(super) fn has_live_line(&self, tool_call_id: &acp::ToolCallId) -> bool {
        let live = &self.described_calls.live;
        live.lines.contains_key(tool_call_id) || live.moving.contains_key(tool_call_id)
    }

    /// What follows a running call's words: how long it has run, and Stop on hover where the
    /// call can be stopped by itself.
    pub(super) fn render_live_marks(
        &self,
        index: usize,
        tool_call: &ToolCall,
        row_group: SharedString,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut marks = Vec::new();
        if let Some(ran) = self.ran_for(tool_call).filter(|ran| *ran >= SHORT) {
            marks.push(
                div()
                    .flex_none()
                    .debug_selector(move || format!("tool-call-clock-{index}"))
                    .text_size(rems_from_px(12_f32))
                    .text_color(cx.theme().colors().text_placeholder)
                    .child(format!("· {}", duration_words(ran)))
                    .into_any_element(),
            );
        }
        if let Some(stop) = self.stop_of(tool_call, cx) {
            marks.push(
                div()
                    .flex_none()
                    .debug_selector(move || format!("tool-call-live-stop-{index}"))
                    // Touch can't hover: Stop is always there.
                    .when(!self.is_touch(), |this| this.visible_on_hover(row_group))
                    .child(
                        Button::new(("tool-call-live-stop", index), "Stop")
                            .style(ButtonStyle::Filled)
                            .size(ButtonSize::Compact)
                            .label_size(LabelSize::Small)
                            .start_icon(
                                Icon::new(IconName::Stop)
                                    .size(IconSize::XSmall)
                                    .color(Color::Error),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                // The row behind it opens and closes on a click.
                                cx.stop_propagation();
                                this.stop_call(&stop, cx);
                            })),
                    )
                    .into_any_element(),
            );
        }
        marks
    }

    fn stop_of(&self, tool_call: &ToolCall, cx: &App) -> Option<Stop> {
        let running: Vec<Entity<Terminal>> = tool_call
            .terminals
            .iter()
            .filter_map(|id| self.tool_terminals.get(id))
            .map(|view| view.read(cx).terminal().clone())
            .filter(|terminal| !terminal.read(cx).has_exited())
            .collect();
        if !running.is_empty() {
            return Some(Stop::Terminals(running));
        }
        tool_call
            .can_cancel
            .then(|| Stop::Cancel(tool_call.id.clone()))
    }

    fn stop_call(&mut self, stop: &Stop, cx: &mut Context<Self>) {
        match stop {
            Stop::Terminals(terminals) => {
                for terminal in terminals {
                    terminal.update(cx, |terminal, cx| terminal.write(vec![0x03], cx));
                }
            }
            Stop::Cancel(id) => self
                .thread
                .update(cx, |thread, cx| thread.cancel_tool_call(id.clone(), cx)),
        }
    }
}

/// The last line with something on it: of a line drawn over itself with `\r`, as progress is,
/// what it shows now, and without its colors.
fn last_line_of(text: &str) -> Option<String> {
    let mut start = text.len().saturating_sub(TAIL_BYTES);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text[start..].lines().rev().find_map(|line| {
        let line = line
            .trim_end_matches('\r')
            .rsplit('\r')
            .map(without_escapes)
            .find(|line| !line.trim().is_empty())?;
        let line = line.trim();
        (!line.starts_with("```")).then(|| cut(line))
    })
}

fn cut(line: &str) -> String {
    line.chars().take(LINE_CHARACTERS).collect()
}

/// The text without its terminal escapes (colors, moves).
fn without_escapes(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '\u{1b}' {
            if !character.is_control() || character == '\t' {
                plain.push(character);
            }
            continue;
        }
        if characters.next_if_eq(&'[').is_some() {
            for character in characters.by_ref() {
                if ('@'..='~').contains(&character) {
                    break;
                }
            }
        } else {
            characters.next();
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::last_line_of;

    #[test]
    fn a_last_line_is_what_a_terminal_would_show() {
        assert_eq!(last_line_of("one\ntwo\n\n"), Some("two".to_string()));
        assert_eq!(
            last_line_of("Building 1/9\rBuilding 4/9\r"),
            Some("Building 4/9".to_string())
        );
        assert_eq!(
            last_line_of("a\n\u{1b}[32m✓\u{1b}[0m 12 tests\n"),
            Some("✓ 12 tests".to_string())
        );
        assert_eq!(last_line_of("```\nok\n```"), Some("ok".to_string()));
        assert_eq!(last_line_of(" \n"), None);
        assert_eq!(
            last_line_of(&"é".repeat(5_000)).map(|line| line.chars().count()),
            Some(400)
        );
    }
}
