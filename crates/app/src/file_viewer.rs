//! A file in a tab of the tabbed panel (`design/small-and-wide`, topics 6 C, 7 A and 17 B;
//! `design/panels`, topics 6 E and 15 B): read-only, its name first, its lines numbered, wrapped
//! to the panel and in the theme's colors, with a bar beside those the thread added or changed.
//! It's found in with ⌘F, jumped in with ⌃G, and opened in the editor Open in picked at the
//! line in view. Lines selected (click, drag, shift-click) copy with ⌘C and go to the composer
//! with ⌘L as a mention of the file and lines (pay.ts:12–16), as Zed's "add selection to
//! thread" and t3code's quote selection do. A Markdown file opens as its preview, and a picture
//! or video as itself, over the thread's others. While it shows, it reads the file again as
//! each of the thread's turns ends, so it shows what the agent wrote; hidden, it does as it's
//! shown again, in the same place.
//!
//! `text.rs` holds the file's text and wraps it, `colors.rs` colors it, `lines.rs` draws it,
//! `render.rs` draws the header and what isn't lines, `context_menu.rs` has its right-click
//! menu, `find.rs` finds in it, and `media.rs` has the pictures and videos.

mod colors;
mod context_menu;
pub(crate) mod find;
mod lines;
pub(crate) mod media;
#[cfg(test)]
mod page_tests;
mod render;
#[cfg(test)]
mod tests;
mod text;

pub(crate) use media::{is_picture, is_video};
pub(crate) use render::{file_icon, file_name, shown_folder};

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use agentz_protocol::browser_files::{BrowserFilesRequest, BrowserFilesResponse, content_hash};
use agentz_protocol::diff::FileChanges;
use agentz_protocol::{Request, Response};
use anyhow::{Context as _, Result, anyhow};
use base64::Engine as _;
use futures::future::{Either, select};
use gpui::{
    App, AppContext as _, BackgroundExecutor, ClipboardItem, Context, Entity, EventEmitter,
    FocusHandle, Focusable, KeyBinding, ScrollHandle, Subscription, Task, UniformListScrollHandle,
    WeakEntity, Window,
};
use markdown::Markdown;
use projects::ThreadId;
use ui::prelude::*;
use util::ResultExt as _;

use crate::agent_view::AgentView;
use crate::attachment_image::{CopyNote, copy_image};
use crate::server_client::ServerClient;
use colors::Colors;
use find::FindBar;
use lines::Layout;
use media::Media;
use text::FileText;

/// How long a file just opened waits for its colors and changes, to show with them at once
/// rather than get them a moment later. Most have them sooner.
const COLORS_WAIT: Duration = Duration::from_millis(150);
/// The same for a file read again, which shows as it was meanwhile.
const COLORS_WAIT_AGAIN: Duration = Duration::from_secs(1);

pub(crate) const KEY_CONTEXT: &str = "FileViewer";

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
        /// Shows a Markdown file's preview or its lines, or an SVG as its picture or its lines.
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
    media::init(cx);
}

pub enum FileViewerEvent {
    /// Lines to mention in the composer of the thread whose panel shows the file: the file,
    /// its lines counted from 1, and their text.
    AddToPrompt {
        path: PathBuf,
        lines: RangeInclusive<usize>,
        text: String,
    },
    /// Another of the thread's pictures shows: its tab is named after it.
    ShownChanged,
}

#[derive(Clone, Debug, PartialEq)]
enum Content {
    Loading,
    Text(FileText),
    Binary,
    Error(SharedString),
    /// A picture or video, which [`Media`] has.
    Media,
}

/// What a read of the file gave, and what goes with it.
struct Loaded {
    content: Content,
    /// The content's [`content_hash`], for text.
    hash: Option<String>,
    /// The text is as it was, so its rows and colors stay.
    is_unchanged: bool,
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
    /// What `content` was read from, by its [`content_hash`]: the server sends the file again
    /// only when it's another.
    hash: Option<String>,
    colors: Option<Colors>,
    /// What the thread added and changed in it.
    changes: Option<FileChanges>,
    /// Its rows, once drawn.
    layout: Option<Layout>,
    /// A place in a line to scroll to as it's next drawn, whose rows are known then.
    reveal: Option<(usize, usize)>,
    /// A picture or video, and the thread's others.
    media: Option<Media>,
    /// Says that ⌘C copied the picture shown.
    copy_note: Option<CopyNote>,
    markdown: Option<Entity<Markdown>>,
    is_preview: bool,
    selection: Option<LineSelection>,
    /// The menu a right click or a long press opened.
    menu: Option<context_menu::OpenMenu>,
    /// The thread whose panel shows the file has a composer to add its lines to.
    has_composer: bool,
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
    /// In the thread's place, where the header over it names the file and has its tools.
    is_in_place: bool,
    /// Whether the machine was connected when last heard of, to read again once it's back.
    is_online: bool,
    /// When the thread last finished a turn, to read the file again after the next one.
    completed_at: Option<SystemTime>,
    _load: Task<()>,
    _colors: Task<()>,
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
    /// `view` is that thread's, whose other pictures and videos show under one of them.
    pub fn new(
        client: Entity<ServerClient>,
        thread_id: Option<ThreadId>,
        path: PathBuf,
        view: Option<WeakEntity<AgentView>>,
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
        cx.on_release(|this, cx| {
            if let Some(media) = &mut this.media {
                media.release(cx);
            }
        })
        .detach();
        let mut this = Self {
            is_online: client.read(cx).is_online(),
            client,
            thread_id,
            is_preview: is_markdown(&path) || is_picture(&path),
            media: Media::of(&path, view),
            copy_note: None,
            path,
            focus_handle: cx.focus_handle(),
            content: Content::Loading,
            hash: None,
            colors: None,
            changes: None,
            layout: None,
            reveal: None,
            markdown: None,
            selection: None,
            menu: None,
            has_composer: true,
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
            _colors: Task::ready(()),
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
        if self.media.is_some() {
            self.find_thread_media(cx);
            self.reload_picture(cx);
            return;
        }
        self.is_loading = true;
        let known = self.hash.clone();
        let read = self.read_file(known.clone(), cx);
        let mut changes = self.read_changes(cx);
        let path = self.path.clone();
        let before = self.content.clone();
        let has_colors = self.colors.is_some();
        let wait = if matches!(before, Content::Text(_)) {
            COLORS_WAIT_AGAIN
        } else {
            COLORS_WAIT
        };
        self._load = cx.spawn(async move |this, cx| {
            let executor = cx.background_executor().clone();
            let decoded = match read.await {
                Ok(Some(data)) => {
                    executor
                        .spawn(async move {
                            let (content, hash) = decode(&data)?;
                            Ok(Loaded {
                                content,
                                hash: Some(hash),
                                is_unchanged: false,
                            })
                        })
                        .await
                }
                Ok(None) => Ok(Loaded {
                    content: before,
                    hash: known,
                    is_unchanged: true,
                }),
                Err(error) => Err(error),
            };
            let loaded = decoded.unwrap_or_else(|error: anyhow::Error| {
                log::error!("couldn't read {}: {error:#}", path.display());
                Loaded {
                    content: Content::Error(format!("Couldn't read the file: {error:#}").into()),
                    hash: None,
                    is_unchanged: false,
                }
            });
            let mut colors = match &loaded.content {
                Content::Text(text) if !loaded.is_unchanged || !has_colors => {
                    let text = text.clone();
                    Some(executor.spawn(async move { Colors::of(path, text) }))
                }
                _ => None,
            };
            let deadline = executor.now() + wait;
            let early_changes = within(&mut changes, deadline, &executor).await;
            let early_colors = match &mut colors {
                Some(colors) => within(colors, deadline, &executor).await,
                None => None,
            };
            let (has_changes, has_colors) = (early_changes.is_some(), early_colors.is_some());
            this.update(cx, |this, cx| {
                if let Some(changes) = early_changes {
                    this.changes = changes;
                }
                if !loaded.is_unchanged {
                    this.colors = None;
                }
                if let Some(colors) = early_colors {
                    this.colors = Some(colors);
                }
                this.set_loaded(loaded, cx);
            })
            .log_err();
            if !has_changes {
                let changes = changes.await;
                this.update(cx, |this, cx| {
                    this.changes = changes;
                    cx.notify();
                })
                .log_err();
            }
            if let Some(colors) = colors.filter(|_| !has_colors) {
                let colors = colors.await;
                this.update(cx, |this, cx| {
                    this.colors = Some(colors);
                    cx.notify();
                })
                .log_err();
            }
        });
    }

    /// The file as its machine's server sends it; `None` when it's still the one of the hash
    /// `known`.
    fn read_file(&self, known: Option<String>, cx: &App) -> Task<Result<Option<String>>> {
        let read =
            self.client
                .read(cx)
                .request(Request::BrowserFiles(BrowserFilesRequest::ReadFile {
                    path: self.path.clone(),
                    known,
                }));
        cx.background_spawn(async move {
            match read.await? {
                Response::BrowserFiles(BrowserFilesResponse::File { data, .. }) => Ok(Some(data)),
                Response::BrowserFiles(BrowserFilesResponse::Unchanged) => Ok(None),
                response => Err(anyhow!("unexpected answer to reading a file: {response:?}")),
            }
        })
    }

    /// What the thread added and changed in the file, when it's in what the thread changes.
    fn read_changes(&self, cx: &App) -> Task<Option<FileChanges>> {
        let Some(thread_id) = self.thread_id else {
            return Task::ready(None);
        };
        let read = self.client.read(cx).request(Request::FileChanges {
            thread_id,
            path: self.path.clone(),
        });
        cx.background_spawn(async move {
            match read.await {
                Ok(Response::FileChanges(changes)) => changes,
                Ok(response) => {
                    log::error!("unexpected answer to a file's changes: {response:?}");
                    None
                }
                // The file shows without them.
                Err(error) => {
                    log::warn!("couldn't read what a thread changed in a file: {error:#}");
                    None
                }
            }
        })
    }

    #[cfg(test)]
    fn set_content(&mut self, content: Content, cx: &mut Context<Self>) {
        self.set_loaded(
            Loaded {
                content,
                hash: None,
                is_unchanged: false,
            },
            cx,
        );
    }

    fn set_loaded(&mut self, loaded: Loaded, cx: &mut Context<Self>) {
        self.is_loading = false;
        self.hash = loaded.hash;
        if !loaded.is_unchanged {
            if let Content::Text(text) = &loaded.content {
                if is_markdown(&self.path) {
                    let source = SharedString::from(text.text().clone());
                    match &self.markdown {
                        Some(markdown) => {
                            markdown.update(cx, |markdown, cx| markdown.replace(source, cx))
                        }
                        None => {
                            self.markdown = Some(cx.new(|cx| Markdown::new(source, None, None, cx)))
                        }
                    }
                }
                let last = text.line_count() - 1;
                if let Some(selection) = &mut self.selection {
                    selection.anchor = selection.anchor.min(last);
                    selection.head = selection.head.min(last);
                }
            } else {
                self.selection = None;
            }
            self.content = loaded.content;
            self.refresh_matches(cx);
        }
        if let Some(line) = self.pending_line.take() {
            self.go_to_line(line, cx);
        }
        cx.notify();
    }

    pub(super) fn text(&self) -> Option<&FileText> {
        match &self.content {
            Content::Text(text) => Some(text),
            _ => None,
        }
    }

    fn line_count(&self) -> usize {
        self.text().map_or(0, FileText::line_count)
    }

    /// Shows a line, counted from 1, selected: a link to `pay.ts:12` lands there.
    pub fn go_to_line(&mut self, line: usize, cx: &mut Context<Self>) {
        // Read again, the file may have grown to a line it doesn't have yet.
        if self.is_loading {
            self.pending_line = Some(line);
        }
        let count = self.line_count();
        if count == 0 {
            return;
        }
        let index = line.saturating_sub(1).min(count - 1);
        self.is_preview = false;
        self.selection = Some(LineSelection {
            anchor: index,
            head: index,
        });
        self.reveal = Some((index, 0));
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn selection(&self) -> Option<LineSelection> {
        self.selection
    }

    /// The selected lines' text, joined as they are in the file.
    fn selected_text(&self) -> Option<(RangeInclusive<usize>, String)> {
        let range = self.selection?.range();
        let file = self.text().filter(|_| !self.is_preview())?;
        let lines: Vec<&str> = range.clone().map(|line| file.line(line)).collect();
        Some((range, lines.join("\n")))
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

    /// The lines selected, or the picture shown, as an image.
    fn copy_lines(&mut self, _: &CopyLines, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(image) = self.media.as_ref().and_then(Media::drawn_picture) {
            copy_image(image, |viewer| &mut viewer.copy_note, cx);
            return;
        }
        if let Some((_, text)) = self.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn select_all_lines(&mut self, _: &SelectAllLines, _: &mut Window, cx: &mut Context<Self>) {
        let count = self.line_count();
        if count > 0 && !self.is_preview() {
            self.selection = Some(LineSelection {
                anchor: 0,
                head: count - 1,
            });
            cx.notify();
        }
    }

    fn toggle_preview(&mut self, _: &TogglePreview, _: &mut Window, cx: &mut Context<Self>) {
        if self.has_preview() {
            self.is_preview = !self.is_preview;
            cx.notify();
        }
    }

    /// The first line in view, counted from 1, for Open in.
    fn line_in_view(&self) -> u32 {
        if let Some(selection) = self.selection {
            return *selection.range().start() as u32 + 1;
        }
        self.top_row().map_or(1, |(line, _, _)| line as u32 + 1)
    }

    fn open_in_editor(&self, cx: &mut App) {
        let machine = self.client.read(cx).machine();
        let choices = crate::open_in_editor::Choices::of(machine, cx);
        let Some(editor) = choices.preferred() else {
            return;
        };
        let line = (!self.is_preview).then(|| self.line_in_view());
        crate::open_in_editor::open_and_log(machine, &self.path, editor, line, cx);
    }

    pub(crate) fn is_preview(&self) -> bool {
        self.is_preview && self.has_preview()
    }

    /// Whether it shows as more than its lines: Markdown laid out, or an SVG's picture.
    fn has_preview(&self) -> bool {
        self.markdown.is_some() || (self.media.is_some() && self.text().is_some())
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

/// What a task gives, if it does before `deadline`; it goes on otherwise.
async fn within<T: Unpin + 'static>(
    task: &mut Task<T>,
    deadline: web_time::Instant,
    executor: &BackgroundExecutor,
) -> Option<T> {
    let timer = executor.timer(deadline.saturating_duration_since(executor.now()));
    match select(task, timer).await {
        Either::Left((given, _)) => Some(given),
        Either::Right(_) => None,
    }
}

/// The file's text, or that it isn't text, with its [`content_hash`].
fn decode(data: &str) -> Result<(Content, String)> {
    let bytes = file_bytes(data)?;
    let hash = content_hash(&bytes);
    let content = match text_of(bytes) {
        Some(text) => Content::Text(FileText::new(text)),
        None => Content::Binary,
    };
    Ok((content, hash))
}

/// A file's text as the server sent it, or `None` when it isn't text.
pub(crate) fn file_text(data: &str) -> Result<Option<String>> {
    Ok(text_of(file_bytes(data)?))
}

fn file_bytes(data: &str) -> Result<Vec<u8>> {
    base64::engine::general_purpose::STANDARD
        .decode(data)
        .context("decoding the file")
}

/// `None` for what isn't text: a NUL early on, or bytes that aren't UTF-8.
fn text_of(bytes: Vec<u8>) -> Option<String> {
    if bytes[..bytes.len().min(8000)].contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}
