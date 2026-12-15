//! What the panel does to its files: revealing one a tool call's Open asked for, collapsing and
//! marking them viewed, opening them in the viewer or an editor, and reverting the changes.

use std::path::{Path, PathBuf};

use agentz_protocol::diff::{DiffScope, ThreadDiff};
use agentz_protocol::editors::Editor;
use agentz_protocol::{Request, Response};
use gpui::{App, Context, PromptLevel, Window};
use ui::prelude::*;

use super::DiffPanel;
use super::rows::{Row, content_hash};
use crate::open_in_editor;

impl DiffPanel {
    /// Scrolls to a file's changes, opening it if it was collapsed: in the scope shown, else
    /// in the working tree, where a turn still running has its changes, else in every turn's.
    pub fn reveal_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.pending_reveal = Some(PendingReveal {
            path,
            tried: Vec::new(),
        });
        if !self.loading {
            self.reveal_pending(cx);
        }
    }

    pub(super) fn reveal_pending(&mut self, cx: &mut Context<Self>) {
        let Some(diff) = self.diff.clone() else {
            return;
        };
        let Some(pending) = self.pending_reveal.as_mut() else {
            return;
        };
        if let Some(file_index) = file_for_path(&diff, &pending.path) {
            self.pending_reveal = None;
            if self.collapsed.remove(&diff.files[file_index].path) {
                self.update_rows(false);
            }
            if let Some(item_ix) = self
                .rows
                .iter()
                .position(|row| *row == Row::File(file_index))
            {
                self.list_state.scroll_to(gpui::ListOffset {
                    item_ix,
                    offset_in_item: px(0.),
                });
            }
            cx.notify();
            return;
        }
        pending.tried.push(self.scope);
        let next = [DiffScope::WorkingTree, DiffScope::All]
            .into_iter()
            .find(|scope| !pending.tried.contains(scope));
        match next {
            // Not while the load that brought this diff is still the one running.
            Some(scope) => {
                let panel = cx.weak_entity();
                cx.defer(move |cx| {
                    panel
                        .update(cx, |panel, cx| panel.set_scope(scope, cx))
                        .ok();
                });
            }
            None => self.pending_reveal = None,
        }
    }

    pub(super) fn toggle_collapsed(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.collapsed.remove(path) {
            self.collapsed.insert(path.to_string());
        }
        self.update_rows(false);
        cx.notify();
    }

    pub(super) fn set_viewed(&mut self, file: usize, viewed: bool, cx: &mut Context<Self>) {
        let Some(file) = self.diff.as_ref().and_then(|diff| diff.files.get(file)) else {
            return;
        };
        let path = file.path.clone();
        if viewed {
            self.viewed.insert(path.clone(), content_hash(file));
            self.collapsed.insert(path);
        } else {
            self.viewed.remove(&path);
            self.collapsed.remove(&path);
        }
        self.update_rows(false);
        cx.notify();
    }

    /// A file of the diff on its machine, and its first change.
    fn file_place(&self, file: usize, cx: &App) -> Option<(std::path::PathBuf, Option<u32>)> {
        let file = self.diff.as_ref()?.files.get(file)?;
        // The diff names files from the repository's root, which is the thread's folder.
        let path = self
            .client
            .read(cx)
            .projects()
            .read(cx)
            .thread_folder(self.thread_id)?
            .join(&file.path);
        Some((path, file.first_changed_line()))
    }

    /// Opens the file in the editor, at its first change.
    pub(super) fn open_in_editor(
        &mut self,
        file: usize,
        editor: &'static Editor,
        cx: &mut Context<Self>,
    ) {
        let Some((path, line)) = self.file_place(file, cx) else {
            return;
        };
        let machine = self.client.read(cx).machine();
        open_in_editor::open_and_log(machine, &path, editor, line, cx);
    }

    /// Shows the file as a tab beside Changes, at its first change.
    pub(super) fn view_file(&mut self, file: usize, cx: &mut Context<Self>) {
        if let Some((path, line)) = self.file_place(file, cx) {
            cx.emit(super::DiffPanelEvent::OpenFile { path, line });
        }
    }

    pub(super) fn toggle_all_collapsed(&mut self, cx: &mut Context<Self>) {
        let Some(diff) = &self.diff else {
            return;
        };
        let all_collapsed = diff
            .files
            .iter()
            .all(|file| self.collapsed.contains(&file.path));
        if all_collapsed {
            self.collapsed.clear();
        } else {
            self.collapsed
                .extend(diff.files.iter().map(|file| file.path.clone()));
        }
        self.update_rows(false);
        cx.notify();
    }

    /// Puts the files back as they were before the shown changes at once, then offers Undo in
    /// the timed toast while the server keeps the pre-revert checkpoint.
    pub(super) fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(diff) = self.diff.clone() else {
            return;
        };
        let scope = self.scope;
        let files = diff.files.len();
        let files_label = if files == 1 { "file" } else { "files" };
        let undo_label: SharedString = match scope {
            DiffScope::All => format!("Reverted all changes · {files} {files_label}").into(),
            DiffScope::LatestTurn
            | DiffScope::Turn(_)
            | DiffScope::WorkingTree
            | DiffScope::Branch
            | DiffScope::AgainstBase => {
                format!("Reverted the latest turn · {files} {files_label}").into()
            }
        };
        let thread_id = self.thread_id;
        let client = self.client.clone();
        let request = client
            .read(cx)
            .request(Request::RestoreCheckpoint { thread_id, scope });
        self.loading = true;
        cx.notify();
        self._load = cx.spawn_in(window, async move |this, cx| {
            let response = request.await;
            let failure = this
                .update(cx, |this, cx| {
                    this.loading = false;
                    cx.notify();
                    match response {
                        Ok(Response::ThreadDiff(diff)) => {
                            let undo_available = diff.undo_revert;
                            this.set_diff(diff);
                            if undo_available {
                                // The server just wrote the undo refs, even when a turn was
                                // already running: they last until the next one starts.
                                this.undo_revert_dropped = false;
                                this.offer_revert_undo(undo_label.clone(), cx);
                            }
                            None
                        }
                        Ok(response) => Some(format!("Unexpected response: {response:?}")),
                        Err(error) => Some(format!("{error:#}")),
                    }
                })
                .ok()
                .flatten();
            if let Some(failure) = failure {
                let answer = cx.update(|window, cx| {
                    window.prompt(
                        PromptLevel::Critical,
                        "Couldn't revert",
                        Some(&failure),
                        &["OK"],
                        cx,
                    )
                });
                if let Ok(answer) = answer {
                    answer.await.ok();
                }
            }
        });
    }
}

/// A file a tool call's Open asked for, and the scopes already looked in.
pub(super) struct PendingReveal {
    path: PathBuf,
    tried: Vec<DiffScope>,
}

/// The diff's file at `path`: the diff names files from the repository's root, and tool calls
/// by their whole path, so the file whose path ends `path` most closely.
fn file_for_path(diff: &ThreadDiff, path: &Path) -> Option<usize> {
    diff.files
        .iter()
        .enumerate()
        .filter(|(_, file)| path.ends_with(&file.path))
        .max_by_key(|(_, file)| Path::new(&file.path).components().count())
        .map(|(index, _)| index)
}
