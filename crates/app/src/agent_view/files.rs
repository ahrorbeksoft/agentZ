//! The thread's files (`design/panels`, topics 12 to 15; `design/december-26`, topic 12 A): the
//! panel's Files row, which gives the whole panel to the explorer, whose ‹ before its search
//! goes back, a file picked there opening as a tab of the tabbed panel, and lines a viewer sends
//! to this thread's composer as a mention (pay.ts:12–16).

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use agentz_protocol::FilesOf;
use gpui::{AnyElement, AppContext as _, Context, Entity, Focusable as _, Subscription, Window};
use text_input::ChipPreview;
use ui::prelude::*;

use super::phone_sheet::PhoneSheet;
use super::thread_panel::blocks::BlockInputs;
use super::{AgentView, AgentViewEvent};
use crate::file_explorer::{FileExplorer, FileExplorerEvent};
use crate::mention_menu::Mention;
use crate::thread_inspector::{ThreadInspector, rows};

#[derive(Default)]
pub(super) struct FilesState {
    explorer: Option<Entity<FileExplorer>>,
    /// The explorer has the panel, in place of its blocks.
    is_shown: bool,
    /// It stands beside a file open in the thread's place, in the shell's column.
    is_beside_file: bool,
    _events: Option<Subscription>,
}

impl AgentView {
    /// The Files row, which opens the explorer in the panel. A chat has no folder.
    pub(super) fn render_files_block(
        &self,
        _: &BlockInputs,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.is_chat(cx) {
            return None;
        }
        Some(
            ThreadInspector::render_row("inspector-files", cx)
                .cursor_pointer()
                .on_click(cx.listener(|this, _, window, cx| this.show_files(window, cx)))
                .child(rows::row_icon(IconName::Folder))
                .child(div().flex_1().min_w_0().child(rows::row_label("Files", cx)))
                .child(rows::fold_chevron(false))
                .into_any_element(),
        )
    }

    /// Whether it has files to show.
    pub(crate) fn has_files(&self, cx: &App) -> bool {
        self.has_own_panel() && !self.is_chat(cx)
    }

    /// Shows the panel, beside the conversation or over it, as the files. A chat has no folder,
    /// and a thread in a tab no panel.
    pub(crate) fn browse_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_files(cx) {
            return;
        }
        if !self.shows_inspector() {
            // What was searched for last is out of sight: this is a new search.
            self.file_explorer.is_shown = false;
        }
        if self.is_inspector_inline() {
            self.is_inspector_open = true;
        } else {
            self.is_inspector_floating = true;
        }
        self.show_files(window, cx);
    }

    /// Gives the panel back from the explorer.
    pub(super) fn leave_files(&mut self) {
        self.file_explorer.is_shown = false;
    }

    /// The panel is the explorer's again, as it was left.
    pub(super) fn take_files_back(&mut self, cx: &mut Context<Self>) {
        self.file_explorer.is_shown = true;
        self.tell_explorer_if_shown(cx);
    }

    /// Gives the panel to the explorer, listing the folder again, with its field focused. A
    /// search in sight stays, selected for the next to replace.
    pub(super) fn show_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let keeps_search = self.file_explorer.is_shown;
        let explorer = self.fresh_file_explorer(window, cx);
        explorer.update(cx, |explorer, cx| explorer.begin_search(keeps_search, cx));
        self.file_explorer.is_shown = true;
        let has_way_back = !self.file_explorer.is_beside_file;
        let search_waits = self.is_phone() && crate::responsive::is_touch_device();
        explorer.update(cx, |explorer, cx| {
            explorer.set_way_back(has_way_back, cx);
            explorer.set_search_waits(search_waits);
        });
        self.tell_explorer_if_shown(cx);
        window.focus(&explorer.focus_handle(cx), cx);
        cx.notify();
    }

    /// The thread's explorer, made the first time it's asked for and listing the folder again
    /// after that: for the panel here, or the shell's column beside a file in the thread's place.
    pub(crate) fn fresh_file_explorer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<FileExplorer> {
        if let Some(explorer) = &self.file_explorer.explorer {
            explorer.update(cx, |explorer, cx| explorer.reload(cx));
            return explorer.clone();
        }
        let client = self.client.clone();
        let thread_id = self.thread_id;
        let has_way_back = !self.file_explorer.is_beside_file;
        let explorer = cx.new(|cx| {
            let mut explorer = FileExplorer::new(client, FilesOf::Thread(thread_id), cx);
            explorer.set_way_back(has_way_back, cx);
            explorer
        });
        self.file_explorer._events = Some(cx.subscribe_in(
            &explorer,
            window,
            |this, _, event: &FileExplorerEvent, window, cx| match event {
                FileExplorerEvent::Open { path, line } => {
                    // Over the conversation, the panel would cover it, or be there still once
                    // the file is left.
                    if this.is_inspector_floating && !this.is_inspector_inline() {
                        this.close_floating_panel(cx);
                    }
                    cx.emit(AgentViewEvent::OpenFile {
                        path: path.clone(),
                        line: *line,
                    })
                }
                // Beside a file in the thread's place, the way back is to the thread.
                FileExplorerEvent::Back if this.file_explorer.is_beside_file => {
                    cx.emit(AgentViewEvent::BackToThread)
                }
                FileExplorerEvent::Back => this.hide_files(window, cx),
            },
        ));
        self.file_explorer.explorer = Some(explorer.clone());
        explorer
    }

    pub(crate) fn file_explorer(&self) -> Option<Entity<FileExplorer>> {
        self.file_explorer.explorer.clone()
    }

    /// In the shell's column the way back to the thread is over the explorer, so it has none of
    /// its own.
    pub(crate) fn set_explorer_beside_file(
        &mut self,
        is_beside_file: bool,
        cx: &mut Context<Self>,
    ) {
        self.file_explorer.is_beside_file = is_beside_file;
        if let Some(explorer) = &self.file_explorer.explorer {
            explorer.update(cx, |explorer, cx| {
                explorer.set_way_back(!is_beside_file, cx)
            });
        }
        self.tell_explorer_if_shown(cx);
    }

    /// Whether the thread's panel is in sight: beside the thread or over it, or a phone's sheet.
    fn shows_details(&self) -> bool {
        self.shows_inspector() || matches!(self.phone_sheet, Some(PhoneSheet::Details))
    }

    /// The explorer lists the folder again as the agent changes it only while it's shown, in the
    /// panel or beside a file.
    pub(super) fn tell_explorer_if_shown(&self, cx: &mut Context<Self>) {
        let is_in_panel = self.file_explorer.is_shown && self.shows_details();
        let is_shown = !self.is_kept && (is_in_panel || self.file_explorer.is_beside_file);
        if let Some(explorer) = &self.file_explorer.explorer
            && explorer.read(cx).is_shown() != is_shown
        {
            explorer.update(cx, |explorer, cx| explorer.set_shown(is_shown, cx));
        }
    }

    pub(super) fn hide_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.file_explorer.is_shown = false;
        self.tell_explorer_if_shown(cx);
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    /// Closes the panel over the conversation, which opens on the details next time.
    pub(super) fn close_floating_panel(&mut self, cx: &mut Context<Self>) {
        self.is_inspector_floating = false;
        self.file_explorer.is_shown = false;
        self.clear_panel_hover(cx);
        cx.notify();
    }

    /// Whether Escape is the files' search's to clear: it has the keys and something typed.
    pub(super) fn is_searching_files(&self, window: &Window, cx: &App) -> bool {
        self.shown_file_explorer().is_some_and(|explorer| {
            let explorer = explorer.read(cx);
            explorer.has_search(cx) && explorer.focus_handle(cx).is_focused(window)
        })
    }

    /// Gives the composer the focus of the explorer's field, gone with the panel as the side
    /// panel took its room: no key would reach the app from there.
    pub(super) fn refocus_after_files(&self, window: &mut Window, cx: &mut Context<Self>) {
        let is_out_of_sight = !self.shows_details() && !self.file_explorer.is_beside_file;
        if is_out_of_sight
            && let Some(explorer) = &self.file_explorer.explorer
            && explorer.focus_handle(cx).is_focused(window)
        {
            window.focus(&self.focus_handle(cx), cx);
        }
    }

    /// The explorer, while it has the panel.
    pub(super) fn shown_file_explorer(&self) -> Option<Entity<FileExplorer>> {
        self.file_explorer
            .explorer
            .clone()
            .filter(|_| self.file_explorer.is_shown)
    }

    /// Whether there's a composer to mention lines in: an agent's own subagent has none.
    pub(crate) fn has_composer(&self, cx: &App) -> bool {
        self.takes_messages(cx)
    }

    /// Mentions a file's lines in the composer, its chip named as the file and lines
    /// (pay.ts:12–16), the lines going to the agent as text with where they're from.
    pub(crate) fn mention_lines(
        &mut self,
        path: &Path,
        lines: RangeInclusive<usize>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = path
            .file_name()
            .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy());
        let span = if lines.start() == lines.end() {
            lines.start().to_string()
        } else {
            format!("{}–{}", lines.start(), lines.end())
        };
        let label = format!("{name}:{span}");
        let shown = self.relative_path(path, cx);
        let mention = Mention::Text(format!(
            "\n{shown}:{span}\n```\n{text}\n```\n",
            shown = shown.display(),
        ));
        self.insert_mention(
            None,
            &label,
            IconName::FileCode,
            ChipPreview::Text(text.to_string().into()),
            mention,
            cx,
        );
        window.focus(&self.composer.focus_handle(cx), cx);
    }

    /// A path inside the thread's folder from there, as the agent sees it.
    fn relative_path(&self, path: &Path, cx: &App) -> PathBuf {
        self.client
            .read(cx)
            .projects()
            .read(cx)
            .thread_folder(self.thread_id)
            .and_then(|folder| path.strip_prefix(folder).ok().map(Path::to_path_buf))
            .unwrap_or_else(|| path.to_path_buf())
    }
}
