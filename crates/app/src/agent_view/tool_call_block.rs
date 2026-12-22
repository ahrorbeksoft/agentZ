//! What a tool call's row says at its end and opens to, the same for every agent
//! (`design/tool-calls-3` and `design/tool-calls-4`): its marks (an error's ✕, grep's exit 1,
//! a stop, no output, each saying itself on hover), a command's block (the command after a
//! `$`, or a script's lines numbered, then its output, then its exit code), the links a tool
//! gave back, what the agent sent of the call, and the row's menu.

use std::path::{Path, PathBuf};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{Entry, ToolCall, ToolLink};
use gpui::{AnyElement, App, Context, DismissEvent, Entity, Focusable as _, Point, Window};
use ui::{ContextMenu, ContextMenuEntry, CopyButton, Tooltip, prelude::*};

use crate::terminal_entity::Terminal;
use crate::tool_calls::commands::{self, Command, Joined};

use super::format::one_line;
use super::tool_call::tool_output_style;
use super::tool_call_details::{GUTTER_PADDING, gutter_width};
use super::{AgentView, SENT_PART};

/// What a command left running gave later: the output read from it, what was typed into it,
/// and whether the agent stopped it. Their calls make no rows of their own.
#[derive(Default)]
pub(super) struct LaterUse {
    pub outputs: Vec<String>,
    pub typed: Vec<String>,
    pub stopped: bool,
}

/// How a row ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    /// It failed, or exited with an error: a red ✕.
    Failed(Option<i32>),
    /// grep's, diff's or test's exit 1, which says "nothing found" or "different".
    SoftExit(i32),
    /// The agent or the turn's stop ended it.
    Stopped,
    /// A command that printed nothing.
    NoOutput,
}

impl Mark {
    fn words(self) -> String {
        match self {
            Self::Failed(Some(code)) | Self::SoftExit(code) => format!("Exit {code}"),
            Self::Failed(None) => "Failed".to_string(),
            Self::Stopped => "Stopped".to_string(),
            Self::NoOutput => "No output".to_string(),
        }
    }
}

impl AgentView {
    /// Fetches the bodies an opened call shows that a window left out: its own, and those
    /// of the calls after it that read a command it left running.
    pub(super) fn fetch_tool_call_bodies(&mut self, index: usize, cx: &mut Context<Self>) {
        let mut entries = vec![index];
        let thread = self.thread.read(cx);
        for (later, entry) in thread.entries().iter().enumerate().skip(index + 1) {
            let tool_call = match entry {
                Entry::ToolCall(tool_call) => tool_call,
                Entry::UserMessage(_) => break,
                _ => continue,
            };
            match commands::joined(tool_call) {
                Some(Joined::ShellRead) => entries.push(later),
                Some(_) => {}
                None if matches!(tool_call.kind, acp::ToolKind::Execute) => break,
                None => {}
            }
        }
        self.thread
            .update(cx, |thread, cx| thread.fetch_bodies(entries, cx));
    }

    /// What came of a command the agent left running, from the calls after it that read it,
    /// typed into it or stopped it, up to the next command or message.
    pub(super) fn later_use(&self, index: usize, cx: &App) -> LaterUse {
        let mut later = LaterUse::default();
        let thread = self.thread.read(cx);
        for entry in thread.entries().iter().skip(index + 1) {
            let tool_call = match entry {
                Entry::ToolCall(tool_call) => tool_call,
                Entry::UserMessage(_) => break,
                _ => continue,
            };
            match commands::joined(tool_call) {
                Some(Joined::ShellRead) => later.outputs.extend(
                    tool_call
                        .text
                        .iter()
                        .map(|text| commands::output(text))
                        .filter(|text| !text.is_empty()),
                ),
                Some(Joined::ShellWrite) => later.typed.extend(commands::typed_input(tool_call)),
                Some(Joined::ShellStop) => later.stopped = true,
                Some(Joined::Hook | Joined::Dropped) => {}
                None if matches!(tool_call.kind, acp::ToolKind::Execute) => break,
                None => {}
            }
        }
        later
    }

    /// The marks at a row's end, each with its words on hover.
    pub(super) fn render_marks(&self, index: usize, marks: &[Mark]) -> Vec<AnyElement> {
        marks
            .iter()
            .enumerate()
            .map(|(position, mark)| {
                let (icon, color) = match mark {
                    Mark::Failed(_) => (IconName::Close, Color::Error),
                    Mark::SoftExit(_) => (IconName::Warning, Color::Muted),
                    Mark::Stopped => (IconName::Stop, Color::Muted),
                    Mark::NoOutput => (IconName::Slash, Color::Muted),
                };
                let words = mark.words();
                div()
                    .id(SharedString::from(format!(
                        "tool-call-mark-{index}-{position}"
                    )))
                    .debug_selector(move || format!("tool-call-status-{index}"))
                    .flex_none()
                    .child(Icon::new(icon).size(IconSize::XSmall).color(color))
                    .tooltip(Tooltip::text(words))
                    .into_any_element()
            })
            .collect()
    }

    /// An opened command: the command after a `$`, or a script's lines numbered, then what it
    /// printed (live in agentZ's terminal while it runs there), what was typed into it, then
    /// its exit code at the foot (t3code's command block).
    pub(super) fn render_command_block(
        &self,
        index: usize,
        tool_call: &ToolCall,
        command: &Command,
        later: &LaterUse,
        terminals: &[Entity<Terminal>],
        exit: Option<i32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        // A command can give back images too (a screenshot it took).
        let images: Vec<AnyElement> = (0..tool_call.images.len())
            .map(|image_index| {
                div()
                    .px(px(10.))
                    .py(px(6.))
                    .child(self.render_tool_image(index, tool_call, image_index, window, cx))
                    .into_any_element()
            })
            .collect();
        let colors = cx.theme().colors();
        let border = Self::tool_card_border_color(cx);
        let typed: Vec<&str> = command.typed.trim_end().lines().collect();
        let script = if typed.len() > 1 {
            let digits = typed.len().to_string().len();
            v_flex()
                .children(typed.iter().enumerate().map(|(line, text)| {
                    // A long line wraps beside its number, which stays on its first row.
                    h_flex()
                        .min_w_0()
                        .items_start()
                        .child(
                            div()
                                .debug_selector(move || {
                                    format!("tool-call-line-number-{index}-{}", line + 1)
                                })
                                .w(gutter_width(digits))
                                .flex_none()
                                .pr(GUTTER_PADDING)
                                .whitespace_nowrap()
                                .text_right()
                                .text_color(colors.editor_line_number)
                                .child((line + 1).to_string()),
                        )
                        .child(div().min_w_0().child(text.to_string()))
                }))
                .into_any_element()
        } else {
            h_flex()
                .items_start()
                .gap_1()
                .child(
                    div()
                        .flex_none()
                        .text_color(colors.text_placeholder)
                        .child("$"),
                )
                .child(div().min_w_0().child(command.typed.trim().to_string()))
                .into_any_element()
        };
        let mut block = vec![
            div()
                .debug_selector(move || format!("tool-call-command-{index}"))
                .px(px(10.))
                .py(px(6.))
                .font_buffer(cx)
                .text_size(rems_from_px(12_f32))
                .line_height(rems_from_px(17_f32))
                .text_color(colors.text_muted)
                .border_b_1()
                .border_color(border)
                .child(script)
                .into_any_element(),
        ];
        let live: Vec<_> = tool_call
            .terminals
            .iter()
            .filter_map(|terminal_id| self.tool_terminals.get(terminal_id))
            .collect();
        for terminal in &live {
            block.push(
                div()
                    .w_full()
                    .py_1()
                    .child((*terminal).clone())
                    .into_any_element(),
            );
        }
        if live.is_empty() {
            for part in 0..tool_call.text.len() {
                block.extend(
                    self.markdown(
                        (index, part + 1),
                        super::tool_call::card_output_style(true, window, cx),
                        cx,
                    )
                    .map(|markdown| div().text_xs().child(markdown).into_any_element()),
                );
            }
        }
        let after: Vec<String> = later
            .outputs
            .iter()
            .cloned()
            .chain(later.typed.iter().map(|typed| format!("⏎ {typed}")))
            .collect();
        if !after.is_empty() {
            block.push(
                div()
                    .px(px(10.))
                    .py(px(6.))
                    .font_buffer(cx)
                    .text_size(rems_from_px(12_f32))
                    .line_height(rems_from_px(17_f32))
                    .text_color(colors.text_muted)
                    .children(after.into_iter().map(|text| div().child(text)))
                    .into_any_element(),
            );
        }
        block.extend(images);
        let is_running = tool_call.is_running();
        let stops = is_running
            && terminals
                .iter()
                .any(|terminal| !terminal.read(cx).has_exited());
        let bad_exit = exit.filter(|code| *code != 0);
        if bad_exit.is_some() || stops || later.stopped {
            let terminals = terminals.to_vec();
            block.push(
                h_flex()
                    .px(px(10.))
                    .h(px(24.))
                    .gap_2()
                    .border_t_1()
                    .border_color(border)
                    .text_size(rems_from_px(12_f32))
                    .children(bad_exit.map(|code| {
                        div()
                            .debug_selector(move || format!("tool-call-exit-{index}"))
                            .text_color(cx.theme().status().error)
                            .child(format!("Exit code {code}"))
                    }))
                    .when(later.stopped, |this| {
                        this.child(div().text_color(colors.text_placeholder).child("Stopped"))
                    })
                    .child(div().flex_1())
                    .when(stops, |this| {
                        this.child(
                            Button::new(("tool-call-stop", index), "Stop")
                                .label_size(LabelSize::Small)
                                .start_icon(Icon::new(IconName::Stop).size(IconSize::XSmall))
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    // Ctrl-C, as a terminal stops what runs in it.
                                    for terminal in &terminals {
                                        terminal.update(cx, |terminal, cx| {
                                            terminal.write(vec![0x03], cx)
                                        });
                                    }
                                }),
                        )
                    })
                    .into_any_element(),
            );
        }
        block
    }

    /// The files and pages a tool gave back, a line each after a thin rule, as Zed draws
    /// them: a file by its path, anything else by its address, which opens in the browser.
    pub(super) fn render_links(
        &self,
        index: usize,
        links: &[ToolLink],
        folder: Option<&Path>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if links.is_empty() {
            return None;
        }
        let colors = cx.theme().colors();
        let lines = links.iter().enumerate().map(|(position, link)| {
            let file = file_of(&link.uri);
            let label = match &file {
                Some(path) => crate::tool_calls::display_path(&path.to_string_lossy(), folder),
                None if link.name.trim().is_empty() => link.uri.clone(),
                None => link.name.clone(),
            };
            let uri = link.uri.clone();
            h_flex()
                .id(SharedString::from(format!(
                    "tool-call-link-{index}-{position}"
                )))
                .debug_selector(move || format!("tool-call-link-{index}-{position}"))
                .min_w_0()
                .gap_1p5()
                .h(px(22.))
                .px_1()
                .rounded_xs()
                .child(
                    Icon::new(if file.is_some() {
                        IconName::File
                    } else {
                        IconName::Link
                    })
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_buffer(cx)
                        .text_size(rems_from_px(12_f32))
                        .text_color(colors.text_muted)
                        .child(one_line(&label)),
                )
                .when(file.is_none(), |this| {
                    this.cursor_pointer()
                        .hover(|style| style.bg(colors.element_hover))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            cx.open_url(&uri);
                        })
                })
        });
        Some(
            v_flex()
                .debug_selector(move || format!("tool-call-links-{index}"))
                .mx(px(10.))
                .my(px(6.))
                .pl_1()
                .border_l_2()
                .border_color(Self::tool_card_border_color(cx))
                .children(lines)
                .into_any_element(),
        )
    }

    /// What the agent sent of the call, each message as JSON, with Copy.
    pub(super) fn render_sent(
        &self,
        index: usize,
        tool_call: &ToolCall,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.shown_sent.contains(&tool_call.id) {
            return None;
        }
        let colors = cx.theme().colors();
        let border = Self::tool_card_border_color(cx);
        // A call whose window left them out says how many there are while they come.
        let count = self
            .thread
            .read(cx)
            .elided(index)
            .map_or(tool_call.sent.len(), |elided| {
                elided.sent.max(tool_call.sent.len())
            });
        let heading = if count == 0 {
            "What the agent sent · its input (older calls kept only that)".to_string()
        } else if count == 1 {
            "What the agent sent · 1 message".to_string()
        } else {
            format!("What the agent sent · {count} messages")
        };
        let json = sent_json(tool_call);
        Some(
            v_flex()
                .debug_selector(move || format!("tool-call-sent-{index}"))
                .border_t_1()
                .border_color(border)
                .child(
                    h_flex()
                        .h(px(26.))
                        .px(px(10.))
                        .gap_1()
                        .text_size(rems_from_px(12_f32))
                        .text_color(colors.text_placeholder)
                        .child(div().flex_1().child(heading))
                        .child(
                            CopyButton::new(("tool-call-sent-copy", index), json)
                                .icon_size(IconSize::XSmall)
                                .tooltip_label("Copy"),
                        ),
                )
                .children(
                    self.markdown((index, SENT_PART), tool_output_style(true, window, cx), cx)
                        .map(|markdown| div().px(px(10.)).pb(px(6.)).text_xs().child(markdown)),
                )
                .into_any_element(),
        )
    }

    /// Shows or hides what the agent sent of a call, opening its row to it.
    pub(super) fn toggle_sent(
        &mut self,
        index: usize,
        tool_call_id: acp::ToolCallId,
        cx: &mut Context<Self>,
    ) {
        if self.shown_sent.remove(&tool_call_id) {
            cx.notify();
            return;
        }
        let json = self
            .thread
            .read(cx)
            .entries()
            .get(index)
            .and_then(|entry| match entry {
                Entry::ToolCall(tool_call) => {
                    Some(format!("```json\n{}\n```", sent_json(tool_call)))
                }
                _ => None,
            });
        if let Some(json) = json {
            self.sync_markdown((index, SENT_PART), &json, cx);
        }
        self.shown_sent.insert(tool_call_id.clone());
        self.fetch_tool_call_bodies(index, cx);
        self.open_read(index, cx);
        if self.toggled_tool_calls.insert(tool_call_id.clone()) {
            self.note_toggle(
                super::tool_call::tool_call_motion_key(&tool_call_id),
                false,
                Some(index),
                cx,
            );
        }
        self.remeasure_entry(index);
        cx.notify();
    }

    fn copy_answer(&self, index: usize, cx: &mut Context<Self>) {
        if let Some(Entry::ToolCall(tool_call)) = self.thread.read(cx).entries().get(index) {
            let answer = tool_call.text.join("\n\n");
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(answer));
        }
    }

    /// A tool call's menu, at the pointer: Copy Command for a command, Copy Answer for a call
    /// whose answer is shown in words, and What the Agent Sent.
    pub(super) fn deploy_tool_call_menu(
        &mut self,
        index: usize,
        tool_call_id: acp::ToolCallId,
        command: Option<String>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let showing = self.shown_sent.contains(&tool_call_id);
        let view = cx.weak_entity();
        // A long answer's body may still be with the server, so it comes with the menu.
        let has_answer = match self.thread.read(cx).entries().get(index) {
            Some(Entry::ToolCall(tool_call)) => {
                !tool_call.text.is_empty() && self.described_call(tool_call, cx).is_some()
            }
            _ => false,
        };
        if has_answer {
            self.thread
                .update(cx, |thread, cx| thread.fetch_bodies(vec![index], cx));
        }
        let answers = view.clone();
        let menu = ContextMenu::build(window, cx, move |menu, _, _| {
            let menu = menu.when_some(command, |menu, command| {
                menu.item(ContextMenuEntry::new("Copy Command").handler(move |_, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(command.clone()));
                }))
            });
            let menu = menu.when(has_answer, |menu| {
                menu.item(ContextMenuEntry::new("Copy Answer").handler(move |_, cx| {
                    answers
                        .update(cx, |this, cx| this.copy_answer(index, cx))
                        .ok();
                }))
            });
            menu.item(
                ContextMenuEntry::new(if showing {
                    "Hide What the Agent Sent"
                } else {
                    "What the Agent Sent"
                })
                .handler(move |_, cx| {
                    view.update(cx, |this, cx| {
                        this.toggle_sent(index, tool_call_id.clone(), cx)
                    })
                    .ok();
                }),
            )
        });
        let previous_focus = window.focused(cx);
        let subscription = cx.subscribe_in(
            &menu,
            window,
            move |this, dismissed, _: &DismissEvent, window, cx| {
                let Some((menu, ..)) = &this.message_menu else {
                    return;
                };
                if menu.entity_id() != dismissed.entity_id() {
                    return;
                }
                let menu_had_focus = dismissed.read(cx).focus_handle(cx).is_focused(window);
                this.message_menu = None;
                if menu_had_focus && let Some(focus) = &previous_focus {
                    window.focus(focus, cx);
                }
                cx.notify();
            },
        );
        window.focus(&menu.focus_handle(cx), cx);
        self.message_menu = Some((menu, position, false, subscription));
        cx.notify();
    }
}

/// The marks a row ends in.
pub(super) fn marks(
    tool_call: &ToolCall,
    command: Option<&Command>,
    exit: Option<i32>,
    failed: bool,
    stopped: bool,
    no_output: bool,
) -> Vec<Mark> {
    let mut marks = Vec::new();
    match exit.filter(|code| *code != 0) {
        Some(code) if command.is_some_and(|command| command.is_soft_exit(code)) => {
            marks.push(Mark::SoftExit(code))
        }
        Some(code) if command.is_some() => marks.push(Mark::Failed(Some(code))),
        _ if failed && !stopped => marks.push(Mark::Failed(None)),
        _ => {}
    }
    if stopped && !tool_call.is_running() {
        marks.push(Mark::Stopped);
    }
    if no_output && marks.is_empty() {
        marks.push(Mark::NoOutput);
    }
    marks
}

/// The messages the agent sent of a call, pretty-printed, one after another; a call from
/// before agentZ kept them has only its input.
pub(super) fn sent_json(tool_call: &ToolCall) -> String {
    if tool_call.sent.is_empty() {
        let input = tool_call.raw_input.as_deref().unwrap_or_default();
        return input
            .trim()
            .trim_start_matches("```json")
            .trim_start_matches("```")
            .trim_end_matches("```")
            .trim()
            .to_string();
    }
    tool_call
        .sent
        .iter()
        .map(|message| {
            serde_json::from_str::<serde_json::Value>(message)
                .ok()
                .and_then(|value| serde_json::to_string_pretty(&value).ok())
                .unwrap_or_else(|| message.clone())
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The file a link names, when it's one.
fn file_of(uri: &str) -> Option<PathBuf> {
    if let Some(path) = uri.strip_prefix("file://") {
        let path = path.split('#').next().unwrap_or(path);
        // A browser has no file paths of its own to decode one into; the path is the
        // machine's, as written.
        #[cfg(not(target_family = "wasm"))]
        let decoded = url::Url::parse(uri)
            .ok()
            .and_then(|url| url.to_file_path().ok());
        #[cfg(target_family = "wasm")]
        let decoded = None;
        return decoded.or_else(|| Some(PathBuf::from(path)));
    }
    uri.starts_with('/').then(|| PathBuf::from(uri))
}
