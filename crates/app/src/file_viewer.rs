//! A file in a tab of the tabbed panel (`design/panels`, topics 6 E and 15 B): read-only, its
//! lines numbered, found with ⌘F and jumped to with ⌃G, and opened in the editor Open in picked
//! at the line in view. Lines selected (click, drag, shift-click) copy with ⌘C and go to the
//! composer with ⌘L as a mention of the file and lines (pay.ts:12–16), as Zed's "add selection
//! to thread" and t3code's quote selection do. A Markdown file opens as its preview, which a
//! toggle turns back to its lines. While it shows, it reads the file again as each of the
//! thread's turns ends, so it shows what the agent wrote; hidden, it does as it's shown again,
//! in the same place. `file_viewer/render.rs` draws it; `file_viewer/find.rs` finds in it.

mod find;
mod render;
#[cfg(test)]
mod tests;

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use agentz_protocol::Response;
use agentz_protocol::browser_files::{BrowserFilesRequest, BrowserFilesResponse};
use anyhow::{Context as _, anyhow};
use base64::Engine as _;
use gpui::{
    App, AppContext as _, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Focusable,
    KeyBinding, ScrollHandle, ScrollStrategy, Subscription, Task, UniformListScrollHandle, Window,
};
use markdown::Markdown;
use projects::ThreadId;
use ui::prelude::*;
use util::ResultExt as _;

use crate::server_client::ServerClient;
use find::FindBar;

const KEY_CONTEXT: &str = "FileViewer";
/// Spaces a tab shows as (copying keeps the tab).
const TAB: &str = "    ";

gpui::actions!(
    file_viewer,
    [
        /// Mentions the selected lines in the thread's composer.
        AddToPrompt,
        /// Copies the selected lines.
        CopyLines,
        /// Selects every line.
        SelectAllLines,
        /// Finds text in the file.
        Find,
        /// Jumps to a line.
        GoToLine,
        /// Shows a Markdown file's preview or its lines.
        TogglePreview,
    ]
);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(text_input::secondary!("l"), AddToPrompt, Some(KEY_CONTEXT)),
        KeyBinding::new(text_input::secondary!("c"), CopyLines, Some(KEY_CONTEXT)),
        KeyBinding::new(
            text_input::secondary!("a"),
            SelectAllLines,
            Some(KEY_CONTEXT),
        ),
        KeyBinding::new(text_input::secondary!("f"), Find, Some(KEY_CONTEXT)),
        KeyBinding::new("ctrl-g", GoToLine, Some(KEY_CONTEXT)),
        KeyBinding::new(
            text_input::secondary!("shift-v"),
            TogglePreview,
            Some(KEY_CONTEXT),
        ),
    ]);
    find::init(cx);
}

pub enum FileViewerEvent {
    /// Lines to mention in the composer of the thread whose panel shows the file: the file,
    /// its lines counted from 1, and their text.
    AddToPrompt {
        path: PathBuf,
        lines: RangeInclusive<usize>,
        text: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
enum Content {
    Loading,
    Text(Vec<SharedString>),
    Binary,
    Error(SharedString),
}

/// Lines selected, from where the selection started to where it reaches, counted from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LineSelection {
    pub anchor: usize,
    pub head: usize,
}

impl LineSelection {
    pub(crate) fn range(&self) -> RangeInclusive<usize> {
        self.anchor.min(self.head)..=self.anchor.max(self.head)
    }
}

pub struct FileViewer {
    client: Entity<ServerClient>,
    /// The thread whose turns end with what its agent wrote: the panel's.
    thread_id: Option<ThreadId>,
    path: PathBuf,
    focus_handle: FocusHandle,
    content: Content,
    /// The longest line, which sets how far the lines scroll sideways.
    longest_line: Option<usize>,
    markdown: Option<Entity<Markdown>>,
    is_preview: bool,
    selection: Option<LineSelection>,
    /// A mouse button is down on a line: moving over others reaches them.
    is_selecting: bool,
    find: Option<FindBar>,
    scroll: UniformListScrollHandle,
    /// The preview's own, which outlasts its being drawn: other tabs show in between.
    preview_scroll: ScrollHandle,
    /// The file is being read.
    is_loading: bool,
    /// A line asked for while the file was being read, shown once it has.
    pending_line: Option<usize>,
    /// Its tab is drawn. A hidden one doesn't read the file until it's shown again.
    is_shown: bool,
    /// In the thread's place in Full Screen, where the header over it names the file and has
    /// its tools.
    is_in_place: bool,
    /// Whether the machine was connected when last heard of, to read again once it's back.
    is_online: bool,
    /// When the thread last finished a turn, to read the file again after the next one.
    completed_at: Option<SystemTime>,
    _load: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<FileViewerEvent> for FileViewer {}

impl Focusable for FileViewer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl FileViewer {
    /// A viewer of `path` on `client`'s machine, read again as `thread_id`'s turns end.
    pub fn new(
        client: Entity<ServerClient>,
        thread_id: Option<ThreadId>,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> Self {
        let store = client.read(cx).projects().clone();
        let completed_at = thread_id
            .and_then(|thread_id| store.read(cx).thread(thread_id))
            .and_then(|thread| thread.completed_at);
        let subscriptions = vec![
            cx.observe(&store, |this, store, cx| {
                let completed_at = this
                    .thread_id
                    .and_then(|thread_id| store.read(cx).thread(thread_id))
                    .and_then(|thread| thread.completed_at);
                if completed_at != this.completed_at {
                    this.completed_at = completed_at;
                    if this.is_shown {
                        this.reload(cx);
                    }
                }
            }),
            // A read fails at once while the machine is away.
            cx.observe(&client, |this, client, cx| {
                let was_online =
                    std::mem::replace(&mut this.is_online, client.read(cx).is_online());
                if this.is_online && !was_online && this.is_shown {
                    this.reload(cx);
                }
            }),
        ];
        let mut this = Self {
            is_online: client.read(cx).is_online(),
            client,
            thread_id,
            is_preview: is_markdown(&path),
            path,
            focus_handle: cx.focus_handle(),
            content: Content::Loading,
            longest_line: None,
            markdown: None,
            selection: None,
            is_selecting: false,
            find: None,
            scroll: UniformListScrollHandle::new(),
            preview_scroll: ScrollHandle::new(),
            is_loading: false,
            pending_line: None,
            is_shown: true,
            is_in_place: false,
            completed_at,
            _load: Task::ready(()),
            _subscriptions: subscriptions,
        };
        this.reload(cx);
        this
    }

    /// Its tab is drawn or not. Shown again, it reads the file: something may have written it.
    pub fn set_shown(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        if self.is_shown != is_shown {
            self.is_shown = is_shown;
            if is_shown {
                self.reload(cx);
            }
        }
    }

    pub fn set_in_place(&mut self, is_in_place: bool, cx: &mut Context<Self>) {
        if self.is_in_place != is_in_place {
            self.is_in_place = is_in_place;
            cx.notify();
        }
    }

    pub fn is_shown(&self) -> bool {
        self.is_shown
    }

    /// Reads the file again through its machine's server.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.is_loading = true;
        let read = self
            .client
            .read(cx)
            .request(agentz_protocol::Request::BrowserFiles(
                BrowserFilesRequest::ReadFile(self.path.clone()),
            ));
        self._load = cx.spawn(async move |this, cx| {
            let content = match read.await {
                Ok(Response::BrowserFiles(BrowserFilesResponse::File { data, .. })) => {
                    decode(&data)
                }
                Ok(response) => Err(anyhow!("unexpected answer to reading a file: {response:?}")),
                Err(error) => Err(error),
            };
            this.update(cx, |this, cx| {
                let content = content.unwrap_or_else(|error| {
                    log::error!("couldn't read {}: {error:#}", this.path.display());
                    Content::Error(format!("Couldn't read the file: {error:#}").into())
                });
                this.set_content(content, cx);
            })
            .log_err();
        });
    }

    fn set_content(&mut self, content: Content, cx: &mut Context<Self>) {
        if let Content::Text(lines) = &content {
            self.longest_line = lines
                .iter()
                .enumerate()
                .max_by_key(|(_, line)| line.len())
                .map(|(index, _)| index);
            if is_markdown(&self.path) {
                let source: SharedString = lines.join("\n").into();
                match &self.markdown {
                    Some(markdown) => {
                        markdown.update(cx, |markdown, cx| markdown.replace(source, cx))
                    }
                    None => {
                        self.markdown = Some(cx.new(|cx| Markdown::new(source, None, None, cx)))
                    }
                }
            }
            let count = lines.len();
            if let Some(selection) = &mut self.selection {
                if count == 0 {
                    self.selection = None;
                } else {
                    selection.anchor = selection.anchor.min(count - 1);
                    selection.head = selection.head.min(count - 1);
                }
            }
        } else {
            self.selection = None;
        }
        self.content = content;
        self.is_loading = false;
        self.refresh_matches(cx);
        if let Some(line) = self.pending_line.take() {
            self.go_to_line(line, cx);
        }
        cx.notify();
    }

    pub(crate) fn lines(&self) -> &[SharedString] {
        match &self.content {
            Content::Text(lines) => lines,
            _ => &[],
        }
    }

    /// Shows a line, counted from 1, selected: a link to `pay.ts:12` lands there.
    pub fn go_to_line(&mut self, line: usize, cx: &mut Context<Self>) {
        // Read again, the file may have grown to a line it doesn't have yet.
        if self.is_loading {
            self.pending_line = Some(line);
        }
        let count = self.lines().len();
        if count == 0 {
            return;
        }
        let index = line.saturating_sub(1).min(count - 1);
        self.is_preview = false;
        self.selection = Some(LineSelection {
            anchor: index,
            head: index,
        });
        self.scroll.scroll_to_item(index, ScrollStrategy::Center);
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn selection(&self) -> Option<LineSelection> {
        self.selection
    }

    /// The selected lines' text, joined as they are in the file.
    fn selected_text(&self) -> Option<(RangeInclusive<usize>, String)> {
        let range = self.selection?.range();
        let lines = self.lines().get(range.clone())?;
        let text = lines
            .iter()
            .map(|line| line.as_ref())
            .collect::<Vec<&str>>()
            .join("\n");
        Some((range, text))
    }

    pub(crate) fn start_selection(&mut self, line: usize, extend: bool, cx: &mut Context<Self>) {
        self.selection = Some(match self.selection {
            Some(selection) if extend => LineSelection {
                anchor: selection.anchor,
                head: line,
            },
            _ => LineSelection {
                anchor: line,
                head: line,
            },
        });
        self.is_selecting = true;
        cx.notify();
    }

    pub(crate) fn extend_selection(&mut self, line: usize, cx: &mut Context<Self>) {
        if !self.is_selecting {
            return;
        }
        if let Some(selection) = &mut self.selection
            && selection.head != line
        {
            selection.head = line;
            cx.notify();
        }
    }

    pub(crate) fn end_selection(&mut self) {
        self.is_selecting = false;
    }

    fn add_to_prompt(&mut self, _: &AddToPrompt, _: &mut Window, cx: &mut Context<Self>) {
        let Some((range, text)) = self.selected_text() else {
            return;
        };
        cx.emit(FileViewerEvent::AddToPrompt {
            path: self.path.clone(),
            lines: range.start() + 1..=range.end() + 1,
            text,
        });
    }

    fn copy_lines(&mut self, _: &CopyLines, _: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, text)) = self.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn select_all_lines(&mut self, _: &SelectAllLines, _: &mut Window, cx: &mut Context<Self>) {
        let count = self.lines().len();
        if count > 0 {
            self.selection = Some(LineSelection {
                anchor: 0,
                head: count - 1,
            });
            cx.notify();
        }
    }

    fn toggle_preview(&mut self, _: &TogglePreview, _: &mut Window, cx: &mut Context<Self>) {
        if self.markdown.is_some() {
            self.is_preview = !self.is_preview;
            cx.notify();
        }
    }

    /// The first line in view, counted from 1, for Open in.
    fn line_in_view(&self, window: &Window) -> u32 {
        if let Some(selection) = self.selection {
            return *selection.range().start() as u32 + 1;
        }
        let offset = self.scroll.0.borrow().base_handle.offset().y;
        (-offset / render::line_height(window)).max(0.) as u32 + 1
    }

    fn open_in_editor(&self, window: &Window, cx: &mut App) {
        let machine = self.client.read(cx).machine();
        let choices = crate::open_in_editor::Choices::of(machine, cx);
        let Some(editor) = choices.preferred() else {
            return;
        };
        let line = (!self.is_preview).then(|| self.line_in_view(window));
        crate::open_in_editor::open_and_log(machine, &self.path, editor, line, cx);
    }

    pub(crate) fn is_preview(&self) -> bool {
        self.is_preview && self.markdown.is_some()
    }
}

/// A Markdown file opens as its preview (`design/panels`, topic 15, the user's comment).
fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "md" | "markdown" | "mdx"
            )
        })
}

/// The file's lines, or that it isn't text: a NUL early on, or bytes that aren't UTF-8.
fn decode(data: &str) -> anyhow::Result<Content> {
    Ok(match file_text(data)? {
        Some(text) => Content::Text(split_lines(&text)),
        None => Content::Binary,
    })
}

/// A file's text as the server sent it, or `None` when it isn't text.
pub(crate) fn file_text(data: &str) -> anyhow::Result<Option<String>> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .context("decoding the file")?;
    if bytes[..bytes.len().min(8000)].contains(&0) {
        return Ok(None);
    }
    Ok(String::from_utf8(bytes).ok())
}

fn split_lines(text: &str) -> Vec<SharedString> {
    let text = text.strip_suffix('\n').unwrap_or(text);
    text.split('\n')
        .map(|line| SharedString::from(line.strip_suffix('\r').unwrap_or(line).to_string()))
        .collect()
}
