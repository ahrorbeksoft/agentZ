//! What the input's actions and the mouse do: moving and selecting, editing keys, pasting and
//! copying, scrolling and the cursor's blinking, and converting offsets to and from UTF-16.

use std::ops::Range;

use gpui::{
    Axis, Bounds, Context, EntityInputHandler as _, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, ScrollEvent, ScrollReach, Window, point, px,
};
use unicode_segmentation::GraphemeCursor;

use crate::{
    Backspace, CURSOR_BLINK_INTERVAL, ChipId, Copy, Cut, Delete, DeleteToBeginningOfLine,
    DeleteToEndOfLine, DeleteToNextWordEnd, DeleteToPreviousWordStart, Down, End, Home, Left,
    MoveToBeginning, MoveToEnd, Newline, Paste, PasteRaw, Right, SelectAll, SelectDown, SelectLeft,
    SelectMode, SelectRight, SelectToBeginning, SelectToBeginningOfLine, SelectToEnd,
    SelectToEndOfLine, SelectUp, SelectWordLeft, SelectWordRight, ShowCharacterPalette, TextInput,
    TextInputEvent, Up, WordLeft, WordRight,
};

impl TextInput {
    pub(super) fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.start, cx)
        }
    }

    pub(super) fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), cx);
        } else {
            self.move_to(self.selected_range.end, cx)
        }
    }

    pub(super) fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let target = if self.selected_range.is_empty() {
            self.previous_word_boundary(self.cursor_offset())
        } else {
            self.previous_word_boundary(self.selected_range.start)
        };
        self.move_to(target, cx);
    }

    pub(super) fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        let target = if self.selected_range.is_empty() {
            self.next_word_boundary(self.cursor_offset())
        } else {
            self.next_word_boundary(self.selected_range.end)
        };
        self.move_to(target, cx);
    }

    pub(super) fn select_word_left(
        &mut self,
        _: &SelectWordLeft,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(self.previous_word_boundary(self.cursor_offset()), cx);
    }

    pub(super) fn select_word_right(
        &mut self,
        _: &SelectWordRight,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(self.next_word_boundary(self.cursor_offset()), cx);
    }

    pub(super) fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(offset) = self.vertical_target(-1) {
            self.move_vertically(offset, false, cx);
        }
    }

    pub(super) fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(offset) = self.vertical_target(1) {
            self.move_vertically(offset, false, cx);
        }
    }

    pub(super) fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(offset) = self.vertical_target(-1) {
            self.move_vertically(offset, true, cx);
        }
    }

    pub(super) fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(offset) = self.vertical_target(1) {
            self.move_vertically(offset, true, cx);
        }
    }

    /// Where the cursor goes a row up (`-1`) or down (`1`): the start from the first row, the
    /// end from the last.
    fn vertical_target(&mut self, step: isize) -> Option<usize> {
        let layout = self.layout.as_ref()?;
        let cursor = self.display_offset(self.cursor_offset());
        let row = layout.row_for_index(cursor);
        let goal_x = *self
            .goal_x
            .get_or_insert_with(|| layout.position_for_index(cursor).x);
        let target_row = row as isize + step;
        if target_row < 0 {
            return Some(0);
        }
        let Some(target) = layout.rows.get(target_row as usize) else {
            return Some(self.content.len());
        };
        let index = layout.index_for_position(point(goal_x, target.top));
        Some(self.snap(self.content_offset(index)))
    }

    fn move_vertically(&mut self, offset: usize, select: bool, cx: &mut Context<Self>) {
        let goal_x = self.goal_x;
        if select {
            self.select_to(offset, cx);
        } else {
            self.move_to(offset, cx);
        }
        self.goal_x = goal_x;
    }

    pub(super) fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), cx);
    }

    pub(super) fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), cx);
    }

    pub(super) fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_all_text(cx);
    }

    /// The start of the cursor's row, or of the text in one line.
    pub(super) fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        let offset = self.row_bounds().map_or(0, |row| row.start);
        self.move_to(offset, cx);
    }

    pub(super) fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        let offset = self.row_bounds().map_or(self.content.len(), |row| row.end);
        self.move_to(offset, cx);
    }

    pub(super) fn select_to_beginning_of_line(
        &mut self,
        _: &SelectToBeginningOfLine,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let offset = self.row_bounds().map_or(0, |row| row.start);
        self.select_to(offset, cx);
    }

    pub(super) fn select_to_end_of_line(
        &mut self,
        _: &SelectToEndOfLine,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let offset = self.row_bounds().map_or(self.content.len(), |row| row.end);
        self.select_to(offset, cx);
    }

    pub(super) fn move_to_beginning(
        &mut self,
        _: &MoveToBeginning,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_to(0, cx);
    }

    pub(super) fn move_to_end(&mut self, _: &MoveToEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), cx);
    }

    pub(super) fn select_to_beginning(
        &mut self,
        _: &SelectToBeginning,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(0, cx);
    }

    pub(super) fn select_to_end(
        &mut self,
        _: &SelectToEnd,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_to(self.content.len(), cx);
    }

    /// The cursor's row as content offsets, with several lines. A wrapped row ends before the
    /// space it wrapped at.
    fn row_bounds(&self) -> Option<Range<usize>> {
        if !self.is_multi_line() {
            return None;
        }
        let layout = self.layout.as_ref()?;
        let row = layout
            .rows
            .get(layout.row_for_index(self.cursor_offset()))?;
        let text = &self.content[row.start..row.end];
        let end = row.start + text.trim_end_matches(['\n', ' ']).len();
        Some(row.start..end.max(row.start))
    }

    pub(super) fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        if self.line_breaks {
            self.replace_text_in_range(None, "\n", window, cx);
        }
    }

    pub(super) fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        let target = |this: &Self| this.previous_boundary(this.cursor_offset());
        self.delete_to(target, true, window, cx);
    }

    pub(super) fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        let target = |this: &Self| this.next_boundary(this.cursor_offset());
        self.delete_to(target, true, window, cx);
    }

    pub(super) fn delete_to_previous_word_start(
        &mut self,
        _: &DeleteToPreviousWordStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = |this: &Self| this.previous_word_boundary(this.cursor_offset());
        self.delete_to(target, false, window, cx);
    }

    pub(super) fn delete_to_next_word_end(
        &mut self,
        _: &DeleteToNextWordEnd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = |this: &Self| this.next_word_boundary(this.cursor_offset());
        self.delete_to(target, false, window, cx);
    }

    pub(super) fn delete_to_beginning_of_line(
        &mut self,
        _: &DeleteToBeginningOfLine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = |this: &Self| this.row_bounds().map_or(0, |row| row.start);
        self.delete_to(target, false, window, cx);
    }

    pub(super) fn delete_to_end_of_line(
        &mut self,
        _: &DeleteToEndOfLine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let target = |this: &Self| this.row_bounds().map_or(this.content.len(), |row| row.end);
        self.delete_to(target, false, window, cx);
    }

    /// Deletes the selection, or with none from the cursor to `target`. `joins_run` has undo
    /// take it back with the edits just before it, as a run of Backspaces; otherwise it's a
    /// step of its own.
    fn delete_to(
        &mut self,
        target: impl FnOnce(&Self) -> usize,
        joins_run: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_range.is_empty() {
            let target = target(self);
            if self.cursor_offset() == target {
                window.play_system_bell();
                return;
            }
            if !joins_run {
                self.last_edit_at = None;
            }
            // Undo puts the cursor back, without what's deleted selected: the deletion itself
            // joins this step.
            self.record_undo(Some(cx.background_executor().now()));
            self.select_to(target, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    pub(super) fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button == MouseButton::Left {
            // The platform's keyboard-on-tap heuristics can't tell a tap meant typing once
            // the focus-taking click is default-prevented (the web's, always, is); asking
            // is the control's job, a no-op where there is no software keyboard.
            window.request_virtual_keyboard();
        }
        if event.button == MouseButton::Left && self.offers_placeholder_at(event.position) {
            window.focus(&self.focus_handle, cx);
            cx.emit(TextInputEvent::PlaceholderClicked);
            return;
        }
        let offset = self.index_for_mouse_position(event.position);
        if event.button == MouseButton::Right {
            // Zed's editor: a right-click outside the selection moves the cursor there first.
            if !(self.selected_range.start..=self.selected_range.end).contains(&offset)
                || self.selected_range.is_empty()
            {
                self.move_to(offset, cx);
            }
            window.focus(&self.focus_handle, cx);
            self.open_edit_menu(event.position, false, window, cx);
            return;
        }
        self.is_selecting = true;
        self.pressed_chip = None;
        match event.click_count {
            0 | 1 => {
                self.select_mode = SelectMode::Character;
                if event.modifiers.shift {
                    self.select_to(offset, cx);
                } else {
                    self.move_to(offset, cx);
                    self.pressed_chip = self.chip_at_position(event.position).map(|(id, _)| id);
                }
            }
            2 => {
                // A chip's edges sit between characters, so a click on its half nearer the
                // text beside it would find that text's word.
                let range = match self.chip_at_position(event.position) {
                    Some((id, _)) => self
                        .chips
                        .iter()
                        .find(|chip| chip.id == id)
                        .map_or_else(|| self.surrounding_word(offset), |chip| chip.range.clone()),
                    None => self.surrounding_word(offset),
                };
                self.select_between(range.start, range.end, cx);
                self.select_mode = SelectMode::Word(range);
            }
            3 => {
                let range = self.line_range(offset);
                self.select_between(range.start, range.end, cx);
                self.select_mode = SelectMode::Line(range);
            }
            _ => {
                self.select_all_text(cx);
                self.select_mode = SelectMode::All;
            }
        }
    }

    pub(super) fn on_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Linux's selection clipboard, as Zed's editor does; never a secret's text.
        #[cfg(any(target_os = "linux", target_os = "freebsd"))]
        if self.is_selecting && self.has_selection() && !self.masked {
            let text = self.text_for_copy(self.selected_range.clone());
            cx.write_to_primary(gpui::ClipboardItem::new_string(text));
        }
        self.is_selecting = false;
        if let Some(pressed) = self.pressed_chip.take()
            && !self.has_selection()
            && self.chip_at_position(event.position).map(|(id, _)| id) == Some(pressed)
        {
            cx.emit(TextInputEvent::ChipClicked(pressed));
        }
    }

    /// Pastes Linux's selection clipboard where the middle button was clicked, as Zed's
    /// editor does.
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    pub(super) fn on_middle_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        let Some(text) = cx.read_from_primary().and_then(|item| item.text()) else {
            return;
        };
        window.focus(&self.focus_handle, cx);
        self.move_to(self.index_for_mouse_position(event.position), cx);
        if self.handles_paste {
            cx.emit(TextInputEvent::Paste {
                item: gpui::ClipboardItem::new_string(text),
                plain: false,
            });
        } else {
            self.insert(&text, cx);
        }
    }

    /// Follows a drag that began in the input, wherever the pointer is now.
    pub(super) fn drag_selection(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.is_selecting {
            return;
        }
        // The button came up where the window wasn't told of it.
        if event.pressed_button.is_none() {
            self.is_selecting = false;
            return;
        }
        self.extend_selection(self.index_for_mouse_position(event.position), cx);
    }

    /// Hovering a chip or the placeholder's hint.
    pub(super) fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hovered = self.chip_at_position(event.position);
        if hovered.map(|(id, _)| id) != self.hovered_chip.map(|(id, _)| id) {
            self.hovered_chip = hovered;
            cx.notify();
        }
        let hint_hovered = self
            .layout
            .as_ref()
            .and_then(|layout| layout.hint_bounds)
            .is_some_and(|bounds| bounds.contains(&event.position));
        if hint_hovered != self.hint_hovered {
            self.hint_hovered = hint_hovered;
            cx.notify();
        }
    }

    /// Whether a point is on the placeholder's words or its hint, while it has a hint.
    fn offers_placeholder_at(&self, position: Point<Pixels>) -> bool {
        self.content.is_empty()
            && self.placeholder_hint.is_some()
            && self.layout.as_ref().is_some_and(|layout| {
                layout
                    .offer_bounds
                    .iter()
                    .any(|bounds| bounds.contains(&position))
            })
    }

    pub(super) fn on_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(layout) = &self.layout else {
            return;
        };
        let delta = event.delta.pixel_delta(layout.line_height);
        let multi_line = self.is_multi_line();
        // One line scrolls only sideways, so a list the input sits in still scrolls under it.
        let (axis, overflow, offset, change) = if multi_line {
            let overflow = layout.content_height() - layout.bounds.size.height;
            (Axis::Vertical, overflow, self.scroll_top, -delta.y)
        } else {
            let overflow = layout.horizontal_overflow();
            (Axis::Horizontal, overflow, self.scroll_left, -delta.x)
        };
        if overflow <= px(0.) {
            return;
        }
        let scrolled = (offset + change).clamp(px(0.), overflow);
        // Nothing inside the input scrolls, so it can offer itself as the scroll bubbles up,
        // before the areas around it.
        if window.unlatched_scroll_axis() == Some(axis) {
            let reach = if scrolled != offset {
                ScrollReach::Along
            } else {
                ScrollReach::AtEnd
            };
            window.offer_scroll(&self.scroll_area, reach);
        }
        if !window.takes_scroll(&self.scroll_area) || scrolled == offset {
            return;
        }
        if multi_line {
            self.scroll_top = scrolled;
        } else {
            self.scroll_left = scrolled;
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    pub(super) fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_clipboard(false, window, cx);
    }

    pub(super) fn paste_raw(&mut self, _: &PasteRaw, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_clipboard(true, window, cx);
    }

    fn paste_clipboard(&mut self, plain: bool, _: &mut Window, cx: &mut Context<Self>) {
        if self.locked {
            return;
        }
        if let Some(item) = cx.read_from_clipboard() {
            if self.handles_paste {
                cx.emit(TextInputEvent::Paste { item, plain });
            } else if let Some(text) = item.text() {
                self.insert(&text, cx);
            }
            return;
        }
        #[cfg(target_family = "wasm")]
        {
            // Invoked from a menu action on the web (keyboard Cmd/Ctrl-V goes through the
            // browser's DOM `paste` event into `EntityInputHandler::paste`).
            let read = cx.read_from_clipboard_async();
            cx.spawn(async move |this, cx| {
                let Ok(Some(item)) = read.await else {
                    return;
                };
                if let Err(error) = this.update(cx, |this, cx| {
                    if this.handles_paste {
                        cx.emit(TextInputEvent::Paste { item, plain });
                    } else if let Some(text) = item.text() {
                        this.insert(&text, cx);
                    }
                }) {
                    log::debug!("clipboard read returned after input closed: {error:#}");
                }
            })
            .detach();
        }
    }

    pub(super) fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
            cx.write_to_clipboard(self.clipboard_item_for(self.selected_range.clone()));
        }
    }

    pub(super) fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
            cx.write_to_clipboard(self.clipboard_item_for(self.selected_range.clone()));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    pub(super) fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = self.snap(offset);
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.goal_x = None;
        self.autoscroll = true;
        self.pause_blinking(cx);
    }

    pub(super) fn is_actively_focused(&self, window: &Window) -> bool {
        self.focus_handle.is_focused(window) && window.is_window_active()
    }

    pub(super) fn stop_blinking(&mut self, cx: &mut Context<Self>) {
        if !self.is_blinking && !self.cursor_visible {
            return;
        }
        self.cursor_visible = false;
        self.is_blinking = false;
        self.blink_epoch += 1;
        cx.notify();
    }

    /// Like Zed's editor: the cursor stays solid while it's being moved or typed with, and
    /// blinking resumes a blink interval later.
    pub(super) fn pause_blinking(&mut self, cx: &mut Context<Self>) {
        self.cursor_visible = true;
        self.is_blinking = false;
        self.blink_epoch += 1;
        cx.notify();
    }

    pub(super) fn schedule_blink(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_blinking = true;
        self.blink_epoch += 1;
        let epoch = self.blink_epoch;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(CURSOR_BLINK_INTERVAL).await;
            this.update_in(cx, |this, window, cx| this.blink(epoch, window, cx))
                .ok();
        })
        .detach();
    }

    fn blink(&mut self, epoch: usize, window: &mut Window, cx: &mut Context<Self>) {
        if epoch != self.blink_epoch {
            return;
        }
        if !self.is_actively_focused(window) {
            self.stop_blinking(cx);
            return;
        }
        self.cursor_visible = !self.cursor_visible;
        cx.notify();
        self.schedule_blink(window, cx);
    }

    /// The content offset closest to a point, which may be inside a chip or outside the
    /// input: one line goes by the point's x alone.
    pub(super) fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let Some(layout) = self.layout.as_ref() else {
            return 0;
        };
        let local = position - layout.text_origin();
        self.content_offset(layout.index_for_position(local))
    }

    pub(super) fn chip_at_position(
        &self,
        position: Point<Pixels>,
    ) -> Option<(ChipId, Bounds<Pixels>)> {
        self.layout.as_ref().and_then(|layout| {
            layout
                .chip_bounds
                .iter()
                .find(|(_, bounds)| bounds.contains(&position))
                .copied()
        })
    }

    /// Drags the selection's head to `offset`, by what the click that started it selected, as
    /// Zed's editor's `update_selection` does.
    pub(super) fn extend_selection(&mut self, offset: usize, cx: &mut Context<Self>) {
        let (head, original) = match &self.select_mode {
            SelectMode::Character => {
                self.select_to(offset, cx);
                return;
            }
            SelectMode::Word(original) => {
                let head = if self.is_inside_word(offset) || original.contains(&offset) {
                    let word = self.surrounding_word(offset);
                    if word.start < original.start {
                        word.start
                    } else {
                        word.end
                    }
                } else {
                    self.snap(offset)
                };
                (head, original.clone())
            }
            SelectMode::Line(original) => {
                let line = self.line_range(offset);
                let head = if line.start < original.start {
                    line.start
                } else {
                    line.end
                };
                (head, original.clone())
            }
            SelectMode::All => return,
        };
        let tail = if head <= original.start {
            original.end
        } else {
            original.start
        };
        self.select_between(tail, head, cx);
    }

    /// Selects from `tail` to `head`, where the cursor ends up.
    pub(super) fn select_between(&mut self, tail: usize, head: usize, cx: &mut Context<Self>) {
        if head < tail {
            self.selected_range = head..tail;
            self.selection_reversed = true;
        } else {
            self.selected_range = tail..head;
            self.selection_reversed = false;
        }
        self.goal_x = None;
        self.autoscroll = true;
        self.pause_blinking(cx);
    }

    pub(super) fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = self.snap(offset);
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        self.goal_x = None;
        self.autoscroll = true;
        self.pause_blinking(cx);
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;

        for character in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += character.len_utf16();
            utf8_offset += character.len_utf8();
        }

        utf8_offset
    }

    pub(super) fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;

        for character in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += character.len_utf8();
            utf16_offset += character.len_utf16();
        }

        utf16_offset
    }

    pub(super) fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    pub(super) fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    /// The boundary before an offset: a chip's start from its end.
    pub(super) fn previous_boundary(&self, offset: usize) -> usize {
        if let Some(chip) = self
            .chips
            .iter()
            .find(|chip| offset > chip.range.start && offset <= chip.range.end)
        {
            return chip.range.start;
        }
        // From the offset, rather than through the whole text, as each arrow and backspace
        // does it.
        let content = self.content.as_str();
        let mut offset = offset.min(content.len());
        while !content.is_char_boundary(offset) {
            offset += 1;
        }
        GraphemeCursor::new(offset, content.len(), true)
            .prev_boundary(content, 0)
            .ok()
            .flatten()
            .unwrap_or(0)
    }

    /// The boundary after an offset: a chip's end from its start.
    pub(super) fn next_boundary(&self, offset: usize) -> usize {
        if let Some(chip) = self
            .chips
            .iter()
            .find(|chip| offset >= chip.range.start && offset < chip.range.end)
        {
            return chip.range.end;
        }
        let content = self.content.as_str();
        let mut offset = offset.min(content.len());
        while !content.is_char_boundary(offset) {
            offset -= 1;
        }
        GraphemeCursor::new(offset, content.len(), true)
            .next_boundary(content, 0)
            .ok()
            .flatten()
            .unwrap_or(content.len())
    }
}
