//! Making an input and setting its text, chips and selection; replacing text, with undo and
//! redo; what copying takes; and the words and lines around an offset.

use std::ops::Range;
use std::rc::Rc;
use web_time::Instant;

use gpui::{App, ClipboardItem, Context, SharedString, Window, px};

use crate::{
    CHIP_END, CHIP_ICON_ROOM, CHIP_LABEL_MAX_CHARS, CharKind, Chip, ChipId, ChipPreview,
    CopiedChip, MASK, Redo, SelectMode, Snapshot, TextInput, TextInputEvent, UNDO_BYTES_LIMIT,
    UNDO_GROUP_INTERVAL, UNDO_LIMIT, Undo,
};

impl TextInput {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: SharedString::default(),
            placeholder: placeholder.into(),
            placeholder_hint: None,
            hint_hovered: false,
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            dimmed_range: None,
            layout: None,
            is_selecting: false,
            select_mode: SelectMode::Character,
            cursor_visible: false,
            is_blinking: false,
            blink_epoch: 0,
            focus_subscriptions: Vec::new(),
            masked: false,
            max_lines: None,
            min_lines: 1,
            line_breaks: false,
            keeps_line_breaks: false,
            chips: Vec::new(),
            next_chip_id: 0,
            scroll_top: px(0.),
            scroll_left: px(0.),
            autoscroll: false,
            goal_x: None,
            menu_open: false,
            handles_paste: false,
            locked: false,
            edit_menu: None,
            input_action: gpui::TextInputAction::default(),
            hovered_chip: None,
            pressed_chip: None,
            scroll_area: Rc::default(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_edit_at: None,
            last_edit_was_guess: false,
        }
    }

    /// For secrets such as API keys: shows a bullet for each character and doesn't copy them.
    pub fn masked(mut self) -> Self {
        self.masked = true;
        self
    }

    /// Wraps its text, and grows with it up to `max_lines` before scrolling. Shift-Enter makes a
    /// new line, and pasted text keeps its line breaks.
    pub fn multi_line(mut self, max_lines: usize) -> Self {
        self.max_lines = Some(max_lines.max(1));
        self.line_breaks = true;
        self
    }

    /// A several-line input rests `min_lines` tall when its text takes fewer rows.
    pub fn min_lines(mut self, min_lines: usize) -> Self {
        self.min_lines = min_lines.max(1);
        self
    }

    /// Wraps its text and grows with it up to `max_lines` before scrolling, as
    /// [`Self::multi_line`] does, but makes no line breaks: Shift-Enter does nothing, and pasted
    /// lines are joined with spaces.
    pub fn wrapping(mut self, max_lines: usize) -> Self {
        self.max_lines = Some(max_lines.max(1));
        self.line_breaks = false;
        self
    }

    /// One line that keeps the line breaks of what's pasted, each drawn as a space: for a
    /// secret, where one of several lines (a private key, a JSON key) is broken without them.
    /// Typing makes none.
    pub fn keeps_line_breaks(mut self) -> Self {
        self.keeps_line_breaks = true;
        self
    }

    /// Makes it a stop of the window's Tab order ([`gpui::Window::focus_next`]), as Zed's
    /// fields in a form are.
    pub fn tab_stop(mut self) -> Self {
        self.focus_handle = self.focus_handle.tab_stop(true);
        self
    }

    /// Whether it wraps its text over several rows.
    pub fn wraps(&self) -> bool {
        self.is_multi_line()
    }

    /// Leaves pasting to the owner, as [`TextInputEvent::Paste`].
    pub fn handles_paste(mut self) -> Self {
        self.handles_paste = true;
        self
    }

    /// What a software keyboard's confirm key advertises, as the composer's Send.
    pub fn input_action(mut self, action: gpui::TextInputAction) -> Self {
        self.input_action = action;
        self
    }

    pub fn is_masked(&self) -> bool {
        self.masked
    }

    /// Shows or hides a masked input's text, as a password field's eye button does.
    pub fn set_masked(&mut self, masked: bool, cx: &mut Context<Self>) {
        self.masked = masked;
        cx.notify();
    }

    /// Whether the owner shows a menu for it, whose keys then come first ([`MENU_CONTEXT`]).
    pub fn set_menu_open(&mut self, menu_open: bool, cx: &mut Context<Self>) {
        if self.menu_open != menu_open {
            self.menu_open = menu_open;
            cx.notify();
        }
    }

    pub(super) fn is_multi_line(&self) -> bool {
        self.max_lines.is_some()
    }

    /// Where a byte offset into the content falls in the text shown.
    pub(super) fn display_offset(&self, offset: usize) -> usize {
        if !self.masked {
            return offset;
        }
        self.content[..offset.min(self.content.len())]
            .chars()
            .count()
            * MASK.len_utf8()
    }

    /// The byte offset into the content for one into the text shown.
    pub(super) fn content_offset(&self, display_offset: usize) -> usize {
        if !self.masked {
            return display_offset;
        }
        self.content
            .char_indices()
            .nth(display_offset / MASK.len_utf8())
            .map_or(self.content.len(), |(offset, _)| offset)
    }

    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    pub fn placeholder(&self) -> &SharedString {
        &self.placeholder
    }

    /// Draws `hint` as a key after the placeholder's last word, wrapping with it, and makes a
    /// click on the placeholder's words or the hint emit [`TextInputEvent::PlaceholderClicked`].
    pub fn set_placeholder_hint(&mut self, hint: Option<SharedString>, cx: &mut Context<Self>) {
        if self.placeholder_hint == hint {
            return;
        }
        self.placeholder_hint = hint;
        self.hint_hovered = false;
        cx.notify();
    }

    pub fn placeholder_hint(&self) -> Option<&SharedString> {
        self.placeholder_hint.as_ref()
    }

    /// Dims a range the owner is still replacing, as dictation's volatile guess; `None` is the
    /// text's color. Ordinary edits move it with the text after them and clear it when they
    /// touch it.
    pub fn set_dimmed_range(&mut self, range: Option<Range<usize>>, cx: &mut Context<Self>) {
        if self.dimmed_range != range {
            self.dimmed_range = range;
            cx.notify();
        }
    }

    /// The range dimmed, as [`Self::set_dimmed_range`] last put it or an edit moved it.
    pub fn dimmed_range(&self) -> Option<Range<usize>> {
        self.dimmed_range.clone()
    }

    /// The text, chips included as their text.
    pub fn text(&self) -> &SharedString {
        &self.content
    }

    /// The text with each chip as what copying it gives.
    pub fn plain_text(&self) -> String {
        self.text_for_copy(0..self.content.len())
    }

    pub fn chips(&self) -> &[Chip] {
        &self.chips
    }

    /// Where the cursor is, as a byte offset.
    pub fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    /// Replaces the whole text, as one edit that undo brings the text back from.
    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        if text != self.content || !self.chips.is_empty() {
            self.record_undo(None);
        }
        self.content = text;
        self.chips.clear();
        self.selected_range = self.content.len()..self.content.len();
        self.selection_reversed = false;
        self.marked_range = None;
        self.dimmed_range = None;
        self.autoscroll = true;
        cx.emit(TextInputEvent::Changed);
        self.pause_blinking(cx);
    }

    pub fn select_all_text(&mut self, cx: &mut Context<Self>) {
        self.move_to(0, cx);
        self.select_to(self.content.len(), cx)
    }

    /// Types `text` in place of the selection.
    pub fn insert(&mut self, text: &str, cx: &mut Context<Self>) {
        let text = if self.line_breaks || self.keeps_line_breaks {
            text.replace("\r\n", "\n")
        } else {
            text.replace(['\r', '\n'], " ")
        };
        self.marked_range = None;
        let range = self.replace_range(self.selected_range.clone(), &text, cx);
        let cursor = range.start + text.len();
        self.selected_range = cursor..cursor;
        self.selection_reversed = false;
        cx.emit(TextInputEvent::Changed);
        self.pause_blinking(cx);
    }

    /// The selection, as byte offsets.
    pub fn selection(&self) -> Range<usize> {
        self.selected_range.clone()
    }

    /// Puts `text` in place of `range`, as an edit undo takes back, as dictation does with each
    /// transcript. The cursor goes after it if it was in the range or at its end; one elsewhere,
    /// a selection or text being composed there stays with the text it's at. Returns where the
    /// text went: a chip the range touched is replaced whole.
    pub fn replace_text(
        &mut self,
        range: Range<usize>,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Range<usize> {
        let range = range.start.min(self.content.len())..range.end.min(self.content.len());
        let range = self.replace_range(range, text, cx);
        let text_end = range.start + text.len();
        let moved = |offset: usize| offset - range.end + text_end;
        self.marked_range = self.marked_range.take().and_then(|marked| {
            if marked.start >= range.end {
                Some(moved(marked.start)..moved(marked.end))
            } else {
                (marked.end <= range.start).then_some(marked)
            }
        });
        let selected = self.selected_range.clone();
        // At an empty range the cursor goes after the text, and before words already there it
        // stays before them.
        let start = if selected.start >= range.end {
            Some(moved(selected.start))
        } else {
            (selected.start <= range.start).then_some(selected.start)
        };
        let end = if selected.is_empty() {
            start
        } else if selected.end <= range.start {
            Some(selected.end)
        } else {
            (selected.end >= range.end).then(|| moved(selected.end))
        };
        match (start, end) {
            (Some(start), Some(end)) if selected.is_empty() || selected != range => {
                self.selected_range = start..end;
            }
            _ => {
                self.selected_range = text_end..text_end;
                self.selection_reversed = false;
            }
        }
        cx.emit(TextInputEvent::Changed);
        self.pause_blinking(cx);
        range.start..text_end
    }

    /// As [`Self::replace_text`], for a guess that keeps changing, as dictation's words while
    /// they're heard: with `continues`, it's one undo step with the guess it replaces, unless
    /// something else was edited since.
    pub fn replace_guess(
        &mut self,
        range: Range<usize>,
        text: &str,
        continues: bool,
        cx: &mut Context<Self>,
    ) -> Range<usize> {
        // An edit joins the last one when that was just now, however long ago the guess came.
        self.last_edit_at =
            (continues && self.last_edit_was_guess).then(|| cx.background_executor().now());
        let range = self.replace_text(range, text, cx);
        self.last_edit_at = None;
        self.last_edit_was_guess = true;
        range
    }

    /// As [`Self::replace_text`], as an undo step of its own, whatever came just before or
    /// comes just after: dictation's clean-up, which one undo takes back to the words as heard.
    pub fn replace_text_as_own_edit(
        &mut self,
        range: Range<usize>,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Range<usize> {
        self.last_edit_at = None;
        let range = self.replace_text(range, text, cx);
        self.last_edit_at = None;
        range
    }

    pub fn has_selection(&self) -> bool {
        !self.selected_range.is_empty()
    }

    /// Whether the cursor, with nothing selected, is on the text's first row as drawn, so Up
    /// leaves it there for the start.
    pub fn cursor_on_first_row(&self) -> bool {
        self.cursor_on_edge_row(true)
    }

    /// Whether the cursor, with nothing selected, is on the text's last row as drawn, so Down
    /// leaves it there for the end.
    pub fn cursor_on_last_row(&self) -> bool {
        self.cursor_on_edge_row(false)
    }

    fn cursor_on_edge_row(&self, first: bool) -> bool {
        if self.has_selection() {
            return false;
        }
        let cursor = self.cursor_offset();
        let (before, after) = self.content.split_at(cursor.min(self.content.len()));
        if (first && before.contains('\n')) || (!first && after.contains('\n')) {
            return false;
        }
        // Wrapped rows are known only once drawn: a layout of other text says nothing of them.
        let shown_len = self.display_offset(self.content.len());
        match &self.layout {
            Some(layout) if layout.rows.last().is_some_and(|row| row.end == shown_len) => {
                let row = layout.row_for_index(self.display_offset(cursor));
                if first {
                    row == 0
                } else {
                    row + 1 == layout.rows.len()
                }
            }
            _ => true,
        }
    }

    /// Puts a chip, then a space, in place of `range` (or the selection), and the cursor after
    /// them.
    pub fn insert_chip(
        &mut self,
        range: Option<Range<usize>>,
        label: &str,
        icon: SharedString,
        preview: ChipPreview,
        copy_text: SharedString,
        cx: &mut Context<Self>,
    ) -> ChipId {
        let mut label: String = label
            .chars()
            .map(|character| {
                if character.is_whitespace() {
                    '\u{a0}'
                } else {
                    character
                }
            })
            .collect();
        if label.chars().count() > CHIP_LABEL_MAX_CHARS {
            label = label.chars().take(CHIP_LABEL_MAX_CHARS - 1).collect();
            label.push('…');
        }
        let chip_text = format!("{CHIP_ICON_ROOM}{label}{CHIP_END}");
        let range = range.unwrap_or(self.selected_range.clone());
        self.marked_range = None;
        self.replace_range(range.clone(), &format!("{chip_text} "), cx);
        let id = self.next_chip_id;
        self.next_chip_id += 1;
        let chip_range = range.start..range.start + chip_text.len();
        let index = self
            .chips
            .iter()
            .position(|chip| chip.range.start > chip_range.start)
            .unwrap_or(self.chips.len());
        self.chips.insert(
            index,
            Chip {
                id,
                range: chip_range,
                icon,
                preview,
                copy_text,
                payload: None,
            },
        );
        let cursor = range.start + chip_text.len() + 1;
        self.selected_range = cursor..cursor;
        self.selection_reversed = false;
        self.autoscroll = true;
        cx.emit(TextInputEvent::Changed);
        self.pause_blinking(cx);
        id
    }

    /// Gives a chip what copying it brings along ([`CopiedChip`]).
    pub fn set_chip_payload(&mut self, id: ChipId, payload: impl Into<SharedString>) {
        if let Some(chip) = self.chips.iter_mut().find(|chip| chip.id == id) {
            chip.payload = Some(payload.into());
        }
    }

    /// Gives a chip another icon and preview, as when what it mentions changes.
    pub fn set_chip_look(
        &mut self,
        id: ChipId,
        icon: SharedString,
        preview: ChipPreview,
        cx: &mut Context<Self>,
    ) {
        if let Some(chip) = self.chips.iter_mut().find(|chip| chip.id == id) {
            chip.icon = icon;
            chip.preview = preview;
            cx.notify();
        }
    }

    /// Takes a chip out of the text, with the space after it.
    pub fn remove_chip(&mut self, id: ChipId, cx: &mut Context<Self>) {
        let Some(mut range) = self
            .chips
            .iter()
            .find(|chip| chip.id == id)
            .map(|chip| chip.range.clone())
        else {
            return;
        };
        if self.content[range.end..].starts_with(' ') {
            range.end += 1;
        }
        let cursor = self.cursor_offset();
        self.marked_range = None;
        let removed = self.replace_range(range, "", cx);
        let cursor = if cursor >= removed.end {
            cursor - removed.len()
        } else {
            cursor.min(removed.start)
        };
        self.selected_range = cursor..cursor;
        self.selection_reversed = false;
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    /// Replaces `range` with `new_text`, taking whole any chip it touches, and moves the chips
    /// after it. Leaves the selection to the caller.
    pub(super) fn replace_range(
        &mut self,
        range: Range<usize>,
        new_text: &str,
        cx: &App,
    ) -> Range<usize> {
        let mut range = range;
        let mut removed = Vec::new();
        for chip in &self.chips {
            let overlaps = chip.range.start < range.end && range.start < chip.range.end;
            let inside =
                range.is_empty() && range.start > chip.range.start && range.start < chip.range.end;
            if overlaps || inside {
                range.start = range.start.min(chip.range.start);
                range.end = range.end.max(chip.range.end);
                removed.push(chip.id);
            }
        }
        if range.is_empty() && new_text.is_empty() {
            return range;
        }
        self.record_undo(Some(cx.background_executor().now()));
        self.chips.retain(|chip| !removed.contains(&chip.id));
        self.content =
            (self.content[..range.start].to_owned() + new_text + &self.content[range.end..]).into();
        let removed_len = range.end - range.start;
        for chip in &mut self.chips {
            if chip.range.start >= range.end {
                chip.range.start = chip.range.start - removed_len + new_text.len();
                chip.range.end = chip.range.end - removed_len + new_text.len();
            }
        }
        if let Some(dimmed) = self.dimmed_range.clone() {
            let shift = new_text.len() as isize - removed_len as isize;
            if range.end <= dimmed.start {
                self.dimmed_range = Some(
                    dimmed.start.saturating_add_signed(shift)
                        ..dimmed.end.saturating_add_signed(shift),
                );
            } else if range.start < dimmed.end {
                self.dimmed_range = None;
            }
        }
        self.goal_x = None;
        self.autoscroll = true;
        range
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            content: self.content.clone(),
            chips: self.chips.clone(),
            selected_range: self.selected_range.clone(),
            selection_reversed: self.selection_reversed,
        }
    }

    /// Keeps the text as it is before an edit, unless the edit made at `now` goes with the
    /// last one; with no `now`, the edit is a group of its own.
    pub(super) fn record_undo(&mut self, now: Option<Instant>) {
        let joins_last = match (now, self.last_edit_at) {
            (Some(now), Some(last)) => {
                !self.undo_stack.is_empty() && now.duration_since(last) < UNDO_GROUP_INTERVAL
            }
            _ => false,
        };
        if !joins_last {
            self.undo_stack.push(self.snapshot());
            // Each snapshot keeps the whole text, so a long history of a long text (a pasted
            // log) would grow without end: keep the latest edits, within a size.
            let mut kept_bytes = 0;
            let kept = self
                .undo_stack
                .iter()
                .rev()
                .take(UNDO_LIMIT)
                .take_while(|snapshot| {
                    kept_bytes += snapshot.content.len();
                    kept_bytes <= UNDO_BYTES_LIMIT
                })
                .count()
                .max(1);
            let dropped = self.undo_stack.len() - kept;
            self.undo_stack.drain(..dropped);
        }
        self.redo_stack.clear();
        self.last_edit_at = now;
        self.last_edit_was_guess = false;
    }

    fn restore(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        self.content = snapshot.content;
        self.chips = snapshot.chips;
        self.selected_range = snapshot.selected_range;
        self.selection_reversed = snapshot.selection_reversed;
        self.marked_range = None;
        self.dimmed_range = None;
        self.goal_x = None;
        self.autoscroll = true;
        self.last_edit_at = None;
        self.last_edit_was_guess = false;
        cx.emit(TextInputEvent::Changed);
        self.pause_blinking(cx);
    }

    /// While locked, typing, deleting, pasting, undo and redo change nothing, as while what the
    /// text says is being sent. The owner still changes it.
    pub fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
    }

    pub(super) fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if self.locked {
            return;
        }
        if let Some(before) = self.undo_stack.pop() {
            self.redo_stack.push(self.snapshot());
            self.restore(before, cx);
        }
    }

    pub(super) fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if self.locked {
            return;
        }
        if let Some(after) = self.redo_stack.pop() {
            self.undo_stack.push(self.snapshot());
            self.restore(after, cx);
        }
    }

    /// The text of `range`, with each chip as what copying it gives.
    pub(super) fn text_for_copy(&self, range: Range<usize>) -> String {
        self.copy_range(range).0
    }

    /// What copying `range` puts on the clipboard.
    pub(super) fn clipboard_item_for(&self, range: Range<usize>) -> ClipboardItem {
        let (text, chips) = self.copy_range(range);
        CopiedChip::clipboard_item(text, chips)
    }

    /// The text of `range`, with each chip as what copying it gives, and where the chips with
    /// a payload are in that text.
    fn copy_range(&self, range: Range<usize>) -> (String, Vec<CopiedChip>) {
        let mut text = String::new();
        let mut copied = Vec::new();
        let mut index = range.start;
        for chip in &self.chips {
            if chip.range.end <= range.start || chip.range.start >= range.end {
                continue;
            }
            text.push_str(&self.content[index..chip.range.start.max(index)]);
            let start = text.len();
            text.push_str(&chip.copy_text);
            if let Some(payload) = &chip.payload {
                copied.push(CopiedChip {
                    range: start..text.len(),
                    payload: payload.to_string(),
                });
            }
            index = chip.range.end.min(range.end).max(index);
        }
        if index < range.end {
            text.push_str(&self.content[index..range.end]);
        }
        (text, copied)
    }

    /// The chip an offset is strictly inside of.
    fn chip_around(&self, offset: usize) -> Option<&Chip> {
        self.chips
            .iter()
            .find(|chip| offset > chip.range.start && offset < chip.range.end)
    }

    /// An offset moved out of any chip, to its nearer end.
    pub(super) fn snap(&self, offset: usize) -> usize {
        match self.chip_around(offset) {
            Some(chip) if offset - chip.range.start < chip.range.end - offset => chip.range.start,
            Some(chip) => chip.range.end,
            None => offset,
        }
    }

    /// The word, run of punctuation or run of spaces around an offset, which a double-click
    /// selects (Zed's `surrounding_word`). A chip is a word of its own.
    pub(super) fn surrounding_word(&self, offset: usize) -> Range<usize> {
        if let Some(chip) = self.chip_around(offset) {
            return chip.range.clone();
        }
        let chip_starts_at =
            |offset: usize| self.chips.iter().any(|chip| chip.range.start == offset);
        let chip_ends_at = |offset: usize| self.chips.iter().any(|chip| chip.range.end == offset);
        let before = self.content[..offset]
            .chars()
            .next_back()
            .filter(|_| !chip_ends_at(offset))
            .map(CharKind::of);
        let after = self.content[offset..]
            .chars()
            .next()
            .filter(|_| !chip_starts_at(offset))
            .map(CharKind::of);
        let kind = before.max(after);
        let mut start = offset;
        for character in self.content[..offset].chars().rev() {
            if chip_ends_at(start) || character == '\n' || Some(CharKind::of(character)) != kind {
                break;
            }
            start -= character.len_utf8();
        }
        let mut end = offset;
        for character in self.content[offset..].chars() {
            if chip_starts_at(end) || character == '\n' || Some(CharKind::of(character)) != kind {
                break;
            }
            end += character.len_utf8();
        }
        start..end
    }

    pub(super) fn is_inside_word(&self, offset: usize) -> bool {
        let before = self.content[..offset].chars().next_back();
        let after = self.content[offset..].chars().next();
        self.chip_around(offset).is_some()
            || before
                .zip(after)
                .map(|(before, after)| (CharKind::of(before), CharKind::of(after)))
                == Some((CharKind::Word, CharKind::Word))
    }

    /// The line around an offset with its line break, which a triple-click selects.
    pub(super) fn line_range(&self, offset: usize) -> Range<usize> {
        let start = self.content[..offset]
            .rfind('\n')
            .map_or(0, |index| index + 1);
        let end = self.content[offset..]
            .find('\n')
            .map_or(self.content.len(), |index| offset + index + 1);
        start..end
    }

    /// Previous word boundary for Option-Left / Ctrl-Left and Option-Backspace / Ctrl-Backspace.
    /// Chips jump as a single word; masked inputs jump straight to the start so word lengths
    /// aren't revealed.
    pub(super) fn previous_word_boundary(&self, offset: usize) -> usize {
        if self.masked || offset == 0 {
            return 0;
        }
        let mut cursor = offset;
        // Skip spaces/tabs first, stopping at a newline if we already skipped any whitespace.
        while cursor > 0 {
            if let Some(chip) = self.chips.iter().find(|chip| chip.range.end == cursor) {
                return chip.range.start;
            }
            let Some(ch) = self.content[..cursor].chars().next_back() else {
                break;
            };
            if ch == '\n' {
                return if cursor == offset {
                    cursor - ch.len_utf8()
                } else {
                    cursor
                };
            }
            if CharKind::of(ch) != CharKind::Whitespace {
                break;
            }
            cursor -= ch.len_utf8();
        }
        if cursor == 0 {
            return 0;
        }
        if let Some(chip) = self.chips.iter().find(|chip| chip.range.end == cursor) {
            return chip.range.start;
        }
        let Some(first) = self.content[..cursor].chars().next_back() else {
            return cursor;
        };
        let kind = CharKind::of(first);
        while cursor > 0 {
            if self.chips.iter().any(|chip| chip.range.end == cursor) {
                break;
            }
            let Some(ch) = self.content[..cursor].chars().next_back() else {
                break;
            };
            if ch == '\n' || CharKind::of(ch) != kind {
                break;
            }
            cursor -= ch.len_utf8();
        }
        cursor
    }

    /// Next word boundary for Option-Right / Ctrl-Right and Option-Delete / Ctrl-Delete.
    pub(super) fn next_word_boundary(&self, offset: usize) -> usize {
        let len = self.content.len();
        if self.masked || offset >= len {
            return len;
        }
        let mut cursor = offset;
        while cursor < len {
            if let Some(chip) = self.chips.iter().find(|chip| chip.range.start == cursor) {
                return chip.range.end;
            }
            let Some(ch) = self.content[cursor..].chars().next() else {
                break;
            };
            if ch == '\n' {
                return if cursor == offset {
                    cursor + ch.len_utf8()
                } else {
                    cursor
                };
            }
            if CharKind::of(ch) != CharKind::Whitespace {
                break;
            }
            cursor += ch.len_utf8();
        }
        if cursor >= len {
            return len;
        }
        if let Some(chip) = self.chips.iter().find(|chip| chip.range.start == cursor) {
            return chip.range.end;
        }
        let Some(first) = self.content[cursor..].chars().next() else {
            return cursor;
        };
        let kind = CharKind::of(first);
        while cursor < len {
            if self.chips.iter().any(|chip| chip.range.start == cursor) {
                break;
            }
            let Some(ch) = self.content[cursor..].chars().next() else {
                break;
            };
            if ch == '\n' || CharKind::of(ch) != kind {
                break;
            }
            cursor += ch.len_utf8();
        }
        cursor
    }
}
