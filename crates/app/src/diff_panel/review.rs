//! Keyboard review of the diff's files, as Zed's git panel moves through entries: mark one
//! viewed, or only move through them, with the current file's header kept in view.

use gpui::{Context, ListOffset, ScrollStrategy, Window, px};

use super::rows::{Row, content_hash};
use super::{DiffPanel, MarkViewedAndNext, ReviewNextFile, ReviewPreviousFile};

impl DiffPanel {
    /// The file the review keys act on: the remembered one while it exists, else the first
    /// unviewed file, or the first when all are viewed.
    pub(super) fn review_file_index(&self) -> Option<usize> {
        let diff = self.diff.as_ref()?;
        if diff.files.is_empty() {
            return None;
        }
        self.current_file
            .as_deref()
            .and_then(|current| diff.files.iter().position(|file| file.path == current))
            .or_else(|| {
                diff.files
                    .iter()
                    .position(|file| self.viewed.get(&file.path) != Some(&content_hash(file)))
            })
            .or(Some(0))
    }

    pub(super) fn set_review_file(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(diff) = &self.diff else {
            return;
        };
        let Some(file) = diff.files.get(index) else {
            return;
        };
        self.current_file = Some(file.path.clone());
        self.file_list_scroll
            .scroll_to_item(index, ScrollStrategy::Nearest);
        if let Some(item_ix) = self
            .rows
            .iter()
            .position(|row| matches!(row, Row::File(file) if *file == index))
        {
            self.list_state.scroll_to(ListOffset {
                item_ix,
                offset_in_item: px(0.),
            });
        }
        cx.notify();
    }

    /// Marks the current file viewed (which collapses it), then moves to the next unviewed file,
    /// wrapping to earlier skipped files.
    pub(super) fn mark_viewed_and_next(
        &mut self,
        _: &MarkViewedAndNext,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(diff) = self.diff.clone() else {
            return;
        };
        let Some(index) = self.review_file_index() else {
            return;
        };
        self.set_viewed(index, true, cx);
        let next = (index + 1..diff.files.len())
            .chain(0..index)
            .find(|file_index| {
                diff.files
                    .get(*file_index)
                    .is_some_and(|file| self.viewed.get(&file.path) != Some(&content_hash(file)))
            });
        if let Some(next) = next {
            self.set_review_file(next, cx);
        } else {
            cx.notify();
        }
    }

    /// Moves to the next file without marking this one viewed.
    pub(super) fn review_next_file(
        &mut self,
        _: &ReviewNextFile,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_review_file(1, cx);
    }

    /// Moves back to the file before this one.
    pub(super) fn review_previous_file(
        &mut self,
        _: &ReviewPreviousFile,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_review_file(-1, cx);
    }

    fn move_review_file(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(diff) = &self.diff else {
            return;
        };
        let Some(index) = self.review_file_index() else {
            return;
        };
        let next = if step < 0 {
            index.checked_sub(step.unsigned_abs())
        } else {
            index.checked_add(step as usize)
        };
        let Some(next) = next.filter(|next| *next < diff.files.len()) else {
            return;
        };
        self.set_review_file(next, cx);
    }
}
