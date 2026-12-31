//! A tool call while it runs (`design/small-and-wide`, topic 33 A): how long it has run and
//! Stop after its shining words, on its one line.

use std::time::Duration;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::ToolCall;
use gpui::{AnyElement, App, Context, Entity, SharedString};
use ui::prelude::*;

use crate::controls::stop_button;
use crate::terminal_entity::Terminal;
use crate::times::format_elapsed;

use super::AgentView;

/// A call this short doesn't say its time, which would only flash by.
const SHORT: Duration = Duration::from_secs(1);
/// The longest last line kept of a terminal; a row shows fewer.
const LINE_CHARACTERS: usize = 400;

/// What ends one running call without its turn.
#[derive(Clone)]
enum Stop {
    /// Ctrl-C, as a terminal stops what runs in it.
    Terminals(Vec<Entity<Terminal>>),
    /// The agent's own way to stop a single call.
    Cancel(acp::ToolCallId),
}

impl AgentView {
    pub(super) fn ran_for(&self, tool_call: &ToolCall, cx: &App) -> Option<Duration> {
        self.store
            .read(cx)
            .now_there()
            .duration_since(tool_call.started_at?)
            .ok()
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
        if let Some(ran) = self.ran_for(tool_call, cx).filter(|ran| *ran >= SHORT) {
            marks.push(
                div()
                    .flex_none()
                    .debug_selector(move || format!("tool-call-clock-{index}"))
                    .text_size(rems_from_px(12_f32))
                    .text_color(cx.theme().colors().text_placeholder)
                    .child(format!("· {}", format_elapsed(ran)))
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
                    .child(stop_button(("tool-call-live-stop", index), false).on_click(
                        cx.listener(move |this, _, _, cx| {
                            // The row behind it opens and closes on a click.
                            cx.stop_propagation();
                            this.stop_call(&stop, cx);
                        }),
                    ))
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

fn cut(line: &str) -> String {
    line.chars().take(LINE_CHARACTERS).collect()
}
