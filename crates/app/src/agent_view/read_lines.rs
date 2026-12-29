//! What an opened read shows, right under its row: the file's lines with their numbers
//! (`design/tool-calls-4`, topic 4 B). When the agent sent only how much it read, they're read
//! from the file as the row opens. A read never opens the file in the panel: only a file named
//! in a message does (the user's word of December 22, 2026).

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::browser_files::{BrowserFilesRequest, BrowserFilesResponse};
use agentz_protocol::thread::{Entry, ToolCall};
use agentz_protocol::{Request, Response};
use anyhow::anyhow;
use gpui::{
    AnyElement, Context, ListHorizontalSizingBehavior, UniformListScrollHandle, Window,
    uniform_list,
};
use ui::{CopyButton, WithScrollbar as _, prelude::*};
use util::ResultExt as _;

use crate::file_viewer::file_text;
use crate::quick_loading::loading_line;
use crate::tool_calls::reads::{self, FileLines};
use crate::tool_calls::{self, commands};

use super::AgentView;
use super::tool_call_details::{GUTTER_PADDING, gutter_width};

const LINE_HEIGHT: Pixels = px(17.);
/// The lines shown at once; more scroll inside the block.
const LINES_IN_VIEW: usize = 18;

/// An opened read's lines.
pub(super) enum OpenedRead {
    /// Its body, which the conversation's window left out, or its file is on its way.
    Loading,
    Lines(ShownLines),
    /// The file couldn't be read, or has no text to show.
    Nothing(SharedString),
}

pub(super) struct ShownLines {
    file: Rc<FileLines>,
    /// They're from the file as it is now, since the agent didn't send what it read.
    from_file: bool,
    /// The longest line, which sets how far they scroll sideways.
    longest: Option<usize>,
    scroll: UniformListScrollHandle,
}

impl ShownLines {
    fn new(file: FileLines, from_file: bool) -> Self {
        Self {
            longest: file
                .lines
                .iter()
                .enumerate()
                .max_by_key(|(_, line)| line.len())
                .map(|(index, _)| index),
            file: Rc::new(file),
            from_file,
            scroll: UniformListScrollHandle::new(),
        }
    }
}

/// Whether the call reads a file: a read, or Devin's with sed.
pub(super) fn is_read(tool_call: &ToolCall) -> bool {
    matches!(tool_call.kind, acp::ToolKind::Read) || commands::read_lines(tool_call).is_some()
}

/// The file a read is of: its one place, the path in its input, or Devin's sed read's, from
/// the thread's folder.
pub(super) fn read_path(tool_call: &ToolCall, folder: Option<&Path>) -> Option<PathBuf> {
    let path = tool_calls::file_path(tool_call)
        .or_else(|| commands::read_lines(tool_call).map(|(path, _)| path.into()))?;
    Some(
        match (path.is_relative(), tool_call.folder.as_deref(), folder) {
            (true, Some(cwd), _) => Path::new(cwd).join(path),
            (true, None, Some(folder)) => folder.join(path),
            _ => path,
        },
    )
}

/// Whether a read opens to its file's lines, rather than to an error or an image as any other
/// call does.
pub(super) fn opens_to_lines(tool_call: &ToolCall, folder: Option<&Path>) -> bool {
    is_read(tool_call)
        && matches!(tool_call.status, acp::ToolCallStatus::Completed)
        && tool_call.images.is_empty()
        && read_path(tool_call, folder).is_some()
}

impl AgentView {
    /// Gets an opened read's lines, once its body is here. Called as it opens, and again as the
    /// thread changes while one still waits ([`Self::load_waiting_reads`]).
    pub(super) fn open_read(&mut self, index: usize, cx: &mut Context<Self>) {
        let folder = self.store.read(cx).thread_folder(self.thread_id);
        let thread = self.thread.read(cx);
        let Some(Entry::ToolCall(tool_call)) = thread.entries().get(index) else {
            return;
        };
        if !opens_to_lines(tool_call, folder.as_deref())
            || matches!(
                self.opened_reads.get(&tool_call.id),
                Some(OpenedRead::Lines(_))
            )
        {
            return;
        }
        let id = tool_call.id.clone();
        if thread.elided(index).is_some_and(|elided| !elided.complete) {
            self.opened_reads.insert(id.clone(), OpenedRead::Loading);
            self.waiting_reads.insert(id);
            return;
        }
        self.waiting_reads.remove(&id);
        if let Some(lines) = reads::sent_lines(tool_call) {
            self.opened_reads
                .insert(id, OpenedRead::Lines(ShownLines::new(lines, false)));
            return;
        }
        let Some(path) = read_path(tool_call, folder.as_deref()) else {
            return;
        };
        let tool_call = tool_call.clone();
        self.opened_reads.insert(id.clone(), OpenedRead::Loading);
        let read =
            self.client
                .read(cx)
                .request(Request::BrowserFiles(BrowserFilesRequest::ReadFile {
                    path: path.clone(),
                    known: None,
                }));
        cx.spawn(async move |this, cx| {
            let text = match read.await {
                Ok(Response::BrowserFiles(BrowserFilesResponse::File { data, .. })) => {
                    file_text(&data)
                }
                Ok(response) => Err(anyhow!("unexpected answer to reading a file: {response:?}")),
                Err(error) => Err(error),
            };
            let opened = match text {
                Ok(Some(text)) => {
                    let lines = reads::lines_of_file(&tool_call, &text);
                    if lines.lines.is_empty() {
                        OpenedRead::Nothing("The file no longer has these lines".into())
                    } else {
                        OpenedRead::Lines(ShownLines::new(lines, true))
                    }
                }
                Ok(None) => OpenedRead::Nothing("This file isn’t text".into()),
                Err(error) => {
                    log::error!("couldn't read {}: {error:#}", path.display());
                    OpenedRead::Nothing("Couldn’t read the file".into())
                }
            };
            this.update(cx, |this, cx| {
                this.opened_reads.insert(id, opened);
                this.remeasure_entry(index);
                cx.notify();
            })
            .log_err();
        })
        .detach();
    }

    /// Goes on with the opened reads whose bodies have come since.
    pub(super) fn load_waiting_reads(&mut self, cx: &mut Context<Self>) {
        if self.waiting_reads.is_empty() {
            return;
        }
        let waiting: Vec<usize> = self
            .thread
            .read(cx)
            .entries()
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                matches!(entry, Entry::ToolCall(call) if self.waiting_reads.contains(&call.id))
            })
            .map(|(index, _)| index)
            .collect();
        for index in waiting {
            self.open_read(index, cx);
            self.remeasure_entry(index);
        }
    }

    pub(super) fn render_opened_read(
        &self,
        index: usize,
        tool_call: &ToolCall,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown = match self.opened_reads.get(&tool_call.id) {
            Some(OpenedRead::Lines(shown)) => shown,
            Some(OpenedRead::Nothing(why)) => {
                return read_note(index, read_words(why.clone()).into_any_element());
            }
            Some(OpenedRead::Loading) | None => {
                let loading = crate::quick_loading::shown_once_slow(
                    ("read-loading", index),
                    "read-loading-label",
                    loading_line("Loading…").label_size(LabelSize::XSmall),
                );
                return read_note(index, loading);
            }
        };
        let colors = cx.theme().colors();
        let file = shown.file.clone();
        let count = file.lines.len();
        let last = file.first as usize + count.saturating_sub(1);
        let gutter = gutter_width(last.to_string().len());
        let number_color = colors.editor_line_number;
        let text_color = colors.text_muted;
        let note_color = colors.text_placeholder;
        let border = Self::tool_card_border_color(cx);
        let render_lines = {
            let file = file.clone();
            move |range: Range<usize>, _: &mut Window, _: &mut gpui::App| {
                range
                    .map(|line| {
                        h_flex()
                            .debug_selector(move || format!("read-line-{index}-{line}"))
                            .h(LINE_HEIGHT)
                            .min_w_full()
                            .whitespace_nowrap()
                            .child(
                                div()
                                    .w(gutter)
                                    .flex_none()
                                    .pr(GUTTER_PADDING)
                                    .text_right()
                                    .text_color(number_color)
                                    .child((file.first as usize + line).to_string()),
                            )
                            .child(
                                div()
                                    .pl_1()
                                    .pr(px(10.))
                                    .child(file.lines[line].replace('\t', "    ")),
                            )
                    })
                    .collect::<Vec<_>>()
            }
        };
        let group = SharedString::from(format!("read-lines-{index}"));
        let copied = file.lines.join("\n");
        v_flex()
            .debug_selector(move || format!("read-lines-{index}"))
            .group(group.clone())
            .relative()
            .font_buffer(cx)
            .text_size(rems_from_px(12_f32))
            .line_height(LINE_HEIGHT)
            .text_color(text_color)
            .child(
                div()
                    .id(("read-lines-scroll", index))
                    .h(LINE_HEIGHT * count.min(LINES_IN_VIEW) as f32 + px(12.))
                    .child(
                        uniform_list(("read-lines", index), count, render_lines)
                            .size_full()
                            .py(px(6.))
                            .with_horizontal_sizing_behavior(
                                ListHorizontalSizingBehavior::Unconstrained,
                            )
                            .with_width_from_item(shown.longest)
                            .track_scroll(&shown.scroll),
                    )
                    .vertical_scrollbar_for(&shown.scroll, window, cx),
            )
            .child(
                div()
                    .absolute()
                    .top(px(4.))
                    .right(px(10.))
                    .visible_on_hover(group)
                    .child(
                        CopyButton::new(("read-lines-copy", index), copied)
                            .icon_size(IconSize::XSmall)
                            .tooltip_label("Copy"),
                    ),
            )
            .when(shown.from_file, |this| {
                this.child(
                    div()
                        .debug_selector(move || format!("read-from-file-{index}"))
                        .px(px(10.))
                        .py(px(4.))
                        .border_t_1()
                        .border_color(border)
                        .text_color(note_color)
                        .font_ui(cx)
                        .child("From the file as it is now; the agent didn’t send what it read"),
                )
            })
            .into_any_element()
    }
}

fn read_words(words: SharedString) -> Label {
    Label::new(words)
        .size(LabelSize::XSmall)
        .color(Color::Muted)
}

fn read_note(index: usize, words: AnyElement) -> AnyElement {
    h_flex()
        .debug_selector(move || format!("read-note-{index}"))
        .px(px(10.))
        .py_1()
        .child(words)
        .into_any_element()
}
